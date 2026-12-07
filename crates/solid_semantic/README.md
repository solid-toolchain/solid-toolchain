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
  `Dynamic`, `Extents`), `lazy`, `refresh` (`RefreshFacts`), `server` (`ServerFacts`; `server::plan`: where
  the server-function pass's bubbling puts each function declaration of a statement list, and
  `server::cases`, whether a `switch`'s cases are kept or bubbled as a block's; one decision for
  the pass, the site order and client dead-code removal),
  `source_names`, `dce`, `names` (`TakenNames`), `shadowing` (`BuiltinShadowing`, and
  `shadowing_at`: the same rule asked in a scope where no tag is written yet), `show`
  (`ShowFacts`; `ShowFacts::as_if_lowered`: the same analysis with a given runtime module,
  whatever the options, for a check asking `lowered_without` of an edit; `RUNTIME_NAMES`, the
  imports whose module changes a verdict), `static_value`: one module each under `src/`.
- `in_place` (`InPlace::find`, `Tags`; #118, #134): which props a component inserts in place,
  the shape the compiler inserts as `insert(el, () => props.key)`: one plain parameter used
  only as static `props.key` reads (no `arguments`), each key read at most once, as the whole
  JSX child of a native element (or of a proven component's slot, through in-place built-ins)
  in JSX the function returns, at most `MAX_HOPS` (8) components deep. `unproven` lists the
  component prop regions no proof covers (the check's `CheckCx::in_props_not_in_place`);
  `exported` lists, for given functions, the keys proven read in place (the summaries'
  `inplace` lines). The caller binds tags (`Tags::local`: the call graph's functions in a
  check, the top-level ones in a summary; `Tags::imported`: a host's module summaries) and
  gates the depth (the walk recurses: `depth::within`). A summary walks only some functions
  (`InPlace::empty`, then `walk`, which stops past a depth limit in the same walk, and the
  `callees` their proofs name).
- `defaults`: Solid 2.0.4's defaults that a value can restate, per primitive (its options
  argument: `SolidPrimitive::defaults`) and component prop (`SolidComponent::default_of`), each
  verified to be read in every build of 2.0.4 so that the value and its absence are one
  (truthiness, `?? false`, `=== false`/`!== false`), with `Restates::UnlessLowered` for
  `<Show keyed>`, whose presence `lowerShow` reads; and `defaults::literal`, the boolean forms
  TypeScript 7.0.2 types as that literal and that run nothing. Held to the runtime by
  `solid_equiv/tests/no_restated_default_options.rs` (production and development builds).
- Facts for the lint rules and the project host, computed on demand from a tree and its scopes
  (no `Needs` flag: the JSX transform does not read them, so a compile never computes them):
  `imports` (`Imports::find`: the value imports by local symbol, each with its declaration's
  `ImportKind` (`Value`, `Stylesheet`, `Asset`, classified once per declaration, whose
  specifier is copied once and shared), `is_solid`, `from_solid`, `imports_solid`,
  `is_solid_module`; `Declarations::find`: the declarations in source order with their named
  specifiers' names, tokens and spans, and the first of each module, one pass) and `origins` (`Origins::find`: what each binding never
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
  render props, callbacks of a non-PascalCase call, IIFEs, methods or class fields; a lowercase-named one a
  proven Solid render site renders is one too (`Calls::function_use`, `Shape::decide`;
  `Finder::leave_shape` for a consumer that asks lazily, the rules' walk and `Placements`, whose
  `Component::is_component` `Timing` asks; `Finder::leave_used`, `ComponentShapes::find_used`);
  its
  `Finder` decides on the events of a caller's walk, `Finder::reads` naming the nodes it needs,
  so the rules' shared walk and the facts API's table walk find them without walking again;
  the facts API exposes them as `component_shapes`) and `server::ServerOnly` (`find`: the code
  that runs only on the server: functions and modules with the directive, by the
  server-function pass's own test `server::has_directive`, and to a fixed point the module's
  unexported functions referenced only from server code, found in one walk and one worklist,
  each function and reference entered once; `holds(span)`). The component shapes
  are not the refresh pass's registrations (`refresh`: top-level, capitalized, at most one
  parameter, JSX or not): neither set holds the other, and each stays its consumer's.
  And `calls` (`Calls::find`, FACTS.md G, P and U: one walk and one linear pass (nested class bodies
  included), plus a sort
  of the functions by position; every answer sound in the conservative direction). Its
  confident answers are a small core, stated in the module documentation; everything else is
  unknown. An ES module only (a classic script, `eval` or `with` make it opaque). A primitive
  call (`SolidPrimitive`) is `proven` only when its callee is the import binding itself (or a
  namespace member written directly) from `solid-js`, `@solidjs/signals` or `@solidjs/web`
  and the host attests them (`Host::SOLID`, the checker's premise: Solid 1.x is out of scope;
  `Host::UNKNOWN` attests nothing; `Host::of_bundler` reads a bundler's alias list once: a
  string alias that is a Solid specifier, a path under one or a path one is under, or that
  starts with `.` or `/` (Vite applies it to the relative imports inside Solid's own packages,
  `./core/core.js`), a regular expression that may match one (`Alias::prefixes`: the literal
  text after its `^`; unbounded otherwise) or an entry the host cannot describe
  (`Alias::Opaque`: a custom resolver) unproves every identity, with the reason in
  `Host::unproven` (not `Alias::OpaqueSolidAsk`, the Vite plugin's entry for another plugin's
  `resolveId` hook, which it asks its own resolver about only when a report rests on it,
  `RenderConfig::solid_unasked` giving what holds if it says no: it only leaves the bundler
  undescribed); `solid_check` builds its call graph with it); `Calls::component(element)`: the Solid component a JSX element's tag
  renders, proven the same way (a value import of it from `solid-js` or `@solidjs/web` under
  any local name, or a member of a namespace import, attested by the host; never an unbound
  built-in, which the compiler imports from the configured runtime); `PrimitiveCall::package` the package the callee's import names (`SolidPackage`: `solid-js`, whose server entry differs, `@solidjs/signals`, `@solidjs/web`); `PrimitiveCall::value_first` says its first argument is missing or
  provably not a function (`createSignal(v)` a plain signal, not a derived one). Callback roles (`Role`) only for a function literal written in place at
  a position verified against Solid 2.0.4's sources (`createMemo`, `createEffect`,
  `createRenderEffect`, `createRoot`, `runWithOwner`, the setter of a standard
  `const [a, set] = createSignal(v) | createStore(…)`); every other function given to anything
  escapes, and so do the compute and effect functions (`Escape::Exposed`: an external source's
  bridge and `getOwner()` reach them), as does a function expression returned or stored
  whatever its own name. `Calls::region` (`Reach::{Yes, No, Unknown}`): `Yes` only for the contexts and a
  `runWithOwner(null, fn)` literal (simple parameters, not a generator or `async`) whose call
  runs whenever its function runs up to it (not inside a branch, loop, label, `try` block,
  `catch`, short-circuit's right operand or conditional's branch, no earlier jump or loop, no
  earlier direct read in its own code (or a class body it defines) that may throw a TDZ error,
  a parameter read from an earlier or its own parameter's initializer (or a closure created
  there) included, "earlier" in evaluation order: a destructuring's right-hand side runs
  before its pattern, a class's computed keys and member decorators before its static
  initializers; no earlier decorator of a class it defines (`emitDecoratorMetadata` reads type annotations
  there); never inside a derived class's constructor, where `this` before `super()` throws;
  an exception raised by a call before the site, a TDZ error inside the callee included,
  e.g. `(() => late)()`, is within the premise "runs up to it" and keeps `Yes`); `No` when every way the function runs is a known
  site and none is reached (a function used with `new`, a class, a generator or an `async`
  function escapes: never `No`). `Calls::rendered` (`Rendered::{Written, No, Unused, Unknown}`):
  `Written` only for a tag naming the function's own binding (a function declaration or a
  `const`) under Solid's JSX. `Calls::function_use` (`FunctionUse { rendered, called, escapes }`,
  `calls/function_use.rs`, classified on the same walk and pass): rendered by a proven Solid
  render site (that tag; `<o.k />` of a `const` object literal every use of which is followed;
  `component={…}` of a proven `Dynamic`; a proven `createComponent`), called directly with
  primitive arguments (literals, or object literals of them), or escaping. Rendered adds a
  lowercase-named function to the component list; nothing removes one (a `<For>` row and a call
  in setup code run untracked, as a component does). `primitive_calls_only` is
  `no-destructure`'s alone. `Site::props`: a site written in the props or children of a
  component element other than Solid's `Show`/`Switch` and a `Match` element written directly among a
  trusted `Switch`'s children (not inside `{…}`) (the prop table `SolidComponent::reads`, `ReadIn::{Setup, OwnMemo, Eager, Lazy, PassedOn}` per component and prop, each cell held to Solid 2.0.4's development build by the phase of the read and whether a computation observes it; proven imports; `For` reads its props lazily but `keyed`, `Show` reads `keyed` once in its setup), and those only where a native element holds them
  (directly among its JSX children: the flow is a memo whose accessor could otherwise reach a
  foreign cleanup); a fragment's `{…}` outside a native element counts as such a site too: a getter the component reads where it likes, so never `No` through it. `Calls::uses`
  classifies every value use (a member chain once, by where its value ends). `Calls::sole_use`
  (F3; no rule reads it yet): the one reference that reads a plain `const` arrow or function
  expression, or a function declaration, counted from the scoping against `Calls::uses`, when
  it is a callee (not `new`), an argument, a JSX attribute or tag, or `typeof`; `None` on any
  second reference (a named expression's inner name included), in an opaque module or one that
  reads `arguments`, for a `let`, `var` or `using`, and for an alias, an export, a stored value or a member of it. `Calls::data`
  (FACTS2 D: `Data::{Closed, Open, Unknown(Undecided)}`): `Closed` for a `const` of plain data
  written in place (through `as`, `as const`, `satisfies`, `<T>`, `!` and `Object.freeze`;
  static keys, functions and methods allowed; never a store or anything else a Solid
  primitive created: development's `DEV.hooks.onGraph` receives it) whose every use is a
  member read, a chain passed on deeper than any object it holds (never from a literal that
  holds a function: a function is an object at any depth, and whoever receives it or its
  `prototype` can define a getter there), or a member written with a primitive
  (`Closed::written`); a stylesheet import too when the host knows its bundler
  (`Host::bundled`); `Open` for a reactive source (`Calls::tracked`: a proven accessor, memo
  or store, a rendered component's props parameter). `Calls::runs` (FACTS2 S): `When::{Now,
  Scheduled(Scheduled), Unknown(Unrun)}` relative to the function a function is written in, its
  holder. `Now`: only while the holder runs: every site synchronous and in the holder's own
  code, or one step away (`createRoot(() => f())`); a synchronous site in any other function
  has that function's timing (`onCleanup(() => f())` runs `f` at disposal:
  `Unrun::Caller`). `Scheduled`: the role Solid or the host runs it in (`Computation`,
  `Effect`, `RenderEffect`, `Cleanup`, `Timer`, `Microtask` (`queueMicrotask`), `Observer`
  (`new ResizeObserver(fn)` and the other global observers), `Handler` (written in place, or a
  plain binding used only as native elements' handlers), `Inserted` (a native element's function
  child), `Render`), not a promise that it
  runs after the holder returned (an eager memo and a render effect run when created; only a
  timer never runs while the code that registered it does). And `Runs::outside` (code
  outside the module may run it). `solid_check`
  exposes it as `CheckCx::calls`; an exported function rendered in another module is `Unknown`
  (no reverse query over importers).
  And `intrinsics` (`Intrinsics::find`, F4; no rule reads it yet): whether the module may
  replace or observe a group of built-ins (`Builtin::{Timer, Listener, ArrayProto,
  FunctionProto, ObjectStatics, Dom, Symbol}`). `intact(group)` holds unless the module visibly writes
  or shadows one of the group's globals, writes one of its names as a member on any receiver
  (or a subclass defines it), writes a computed member or calls `Object.assign` and its kin on
  anything but a fresh literal (`Object.assign` whose sources are object literals of plain,
  spelled keys writes those names, A1), holds one of those writers other than as a direct callee
  (`const d = Object.defineProperty`, `.call`, `.bind`), holds `Object`, `Reflect` or a
  built-in prototype as a value, or (timers) names a canceller or writes or holds `Promise`, or
  (the DOM) names an observer or a custom element, or (`Symbol`) writes a member of the global
  `Symbol` or holds it (a member named `Promise` or `Symbol` on any receiver too, #341); a
  computed key that is a `const` string, or folds to one, counts as the name it spells; a
  patch's computed key it cannot tell (`{ [k]: f }`, a fresh `o[k] = f`) may name a timer or a
  listener (#333). An ambient `declare` binding is the global (#341).
  `opaque()` (nothing intact): the module reads a key it cannot tell (#328: a computed member
  read or destructuring key that folds to no string it spells and to no value naming nothing,
  such as a number, a loop's counter or a built-in symbol; `Reflect.get`; `Object.values`,
  `entries`, `getOwnPropertyDescriptor(s)` but of a literal), reaches an `Attr`
  (`attributes`, `getAttributeNode`, `toggleAttribute` of an `on…` name, `nodeValue` written),
  calls a member `open` with a URL it does not tell, or
  reaches the global object (`globalThis`, `window`, `defaultView`, `Function`, `eval`,
  `event`, `.constructor`, sloppy `this`, a timer callback's `this`, `with`, ...; a
  destructuring key counts as a member; but a spelled member read on `window`, `self`,
  `globalThis` or `global` is the bare global it names, W1: `window.setTimeout(f)`, unless
  written, a route, a listener or `valueOf`), or runs
  code from a string (markup sinks, a string handler, an `on…` attribute value the compiler
  folds into the markup or `setAttribute` writes, `setTimeout` held other than as a direct
  callee or given anything but a function it proves (a `new Promise` resolver included), a
  `javascript:` URL, folded or not, an unspelled navigation, an `import()` it does not spell).
  `CheckCx::intrinsics` caches it. A replacement in another module, or by fake timers, is the
  unseen caller's premise. Two walks (the declarators, then the routes) and one pass over the
  symbols.
  And `delivery` (`Delivery::find`, fact M2; no rule reads it yet): the handler attributes on
  native elements (`onClick`, `onclick`) whose event no user interaction can deliver, as
  `Candidate`s the render facts confirm (`solid_check`'s `CheckCx::never_delivered`): a
  `click` on a `button`, `input`, `select` or `textarea` with its own `disabled` or inside a
  `disabled` `fieldset` outside its `legend` child (no element children, no `id`, no `label`
  around it in place); a pointer, mouse, touch, wheel, key or focus event (`USER_EVENTS`) under
  an `inert` (its own or an ancestor's in place, no `dialog` or `popover` between, nothing in a
  `map`; the subtree known, no `children` or `innerHTML` attribute, with no `area`, `dialog` or
  `popover`, and for `click` no labelable element, `button`, `input` or `accesskey`: a label,
  implicit submission or an access key clicks it) or in JSX nothing mounts (an unread
  `const`/`let`, not exported, or an expression statement); each only where the element's JSX
  root is placed (returned, a JSX child in place, or a binding read only so: never an
  argument, an attribute's value such as a portal's `mount`, an alias or a member's object).
  `reached()` withholds them all where the module's code may reach an element (a `ref`, a
  spread on a native element, `this`, `for … in`, a name of `REACH`: `document`, `target`,
  `parentNode`, `click`, `dispatchEvent`, `removeAttribute`, `append`, `requestFullscreen`,
  `Portal`, `insert`, `render`, ..., or `$$…`; a member `disabled` or `inert` written, or one
  under a computed key not resolved; a native element's handler other than a function written in place or a
  binding declared once holding one, whose parameters are read only as `p.name`, its target's
  data `e.currentTarget.value` allowed). One walk, one pass over the handlers' parameters'
  references.
  And `starvation` (`Starvation::find`, #274; `solid/no-store-mutation-outside-setter`
  reads it): whether the module's code may never end, so no task it queues (a timer's
  callback) runs. Silencing only: `may_starve()` holds unless the module provably ends (a
  loop it does not prove ends, a `Set`/`Map` live iteration where it may add, a cycle in its
  function graph, a cycle with an asynchronous hop through the escaped node (a function stored
  where the graph does not follow it, read back where it cannot resolve), a setter Solid's
  flush may re-run, an implicit call, a host loop). Module-wide and position-blind.
  `CheckCx::starvation` caches it. One walk over the call graph's functions, then linear
  graph tests.
  And `values` (`Values::find`, FACTS.md C: constants, folded once): what JavaScript computes
  for an expression at compile time, `Value::{Known, OneOf, Dynamic(Source), Unknown}`. One walk
  translates every `const` initializer into a small owned form (the foldable shapes only), and
  one iterative fold (explicit stack: no recursion on expression depth or alias chains) answers
  each `const` once by symbol, failures included. The walk recurses on other nesting, at most
  `values::MAX_DEPTH` (1,024) levels: a deeper module is opaque (every answer `Unknown`), so the
  walk cannot overflow a small thread's stack where the parser did not (`depth`: the same stop,
  `depth::within`, measures whether a module is at most so deep; `Calls::unknown` and
  `Values::unknown` are the facts of a module a host does not walk); `Values::of` folds a rule's expression over
  them, each node's answer kept by node (asking about the parts afterwards, or first, folds
  nothing twice). Exact JavaScript semantics on primitives (coercions, `Number::toString`,
  UTF-16 string comparison and `length`, `StringToNumber`; `**` only when exact), objects known
  only as objects, `OneOf` of at most four values (beyond: `Dynamic(Source::Choice)`), strings
  (literal or computed) at most 8 KiB; a computed string shares the strings it is made of (a
  rope; small pieces that meet are copied into one, so a string is about 130 pieces at most
  however it was built), so memory stays linear in the module whatever is asked, in any order,
  and each operation costs at most a string's length. A `const` (one
  declaration, never written, a plain identifier, not in
  a TypeScript namespace) answers its initializer's value; a read before its declaration in its
  own function (or of a `const` declared in a `switch` case) is `Unknown`. `let`, `var`,
  parameters, members, calls, imports (unless an `Outside` hook answers: a project host
  answers an exported constant from the module summaries, D8's `const` lines, read as a local
  `const` of it; the mode facts bind `isServer` per build through it) and globals (unless the hook says what the build fixes: absent, or an object;
  the mode facts bind `window` and `document` in the client build) are `Dynamic` with their
  source. FACTS2 P:
  an array literal of known primitives written in place (at most `MAX_ITEMS`) is
  `Const::Array` (read through a binding it is any object: its items may have changed), with
  `.join`, `.filter(Boolean)`, `.length` and its conversion (`join(",")`); `String(x)` of the
  unshadowed global and `.trim()` of a string fold; any other call is `Dynamic(Source::Call)`,
  never "a string". `Values::leaves` lists the operands of `&&`, `||`, `??`, `?:` and `,` that
  can be the result, each with the kinds of values it can be it as (`Admits`), a leaf the
  operators select away dropped; `Values::each_leaf` hands each one out with its expression.
  `Values::prefix` is the known start of every string an expression produces (a template's
  quasis and known substitutions up to the first unknown one, a `+` after a string, a
  candidate `const`'s, through each): `` `javascript:${code}` `` starts with `javascript:`;
  kept by node, linear, the order of questions changes no answer (`tests/prefix.rs`). `values::keys(object, value)` lists an object literal's
  definitions in source order, each key named as JavaScript names it (a computed key's through
  `value`, the constants' answer, asked only for a computed key; `KeyName::Unknown` with its
  reason, `Unkeyed`), with its kind, where the text of a value written as a literal is, and
  whether a spread or `__proto__: value` may add keys it does not list. It is the definition
  list, duplicates kept, not `Object.keys`' enumeration (`tests/keys.rs`: the names against
  Node's `for…in` as a set, the order and the duplicates apart).
  `Values::of_attribute` is a JSX attribute's value: a JSX string's text with its character
  references decoded by the transform's own decoder (`entities`, which `solid_plan` reads too).
  An opaque
  module (`eval`, a classic script) answers `Unknown`. Not the compiler's folding:
  `static_value`, `StaticValues` and `solid_plan::confident` reproduce Babel's
  `path.evaluate()` for the emitted code and stay as they are. `solid_check` exposes it as
  `CheckCx::values` and `CheckCx::value`.
  And `evaluation` (`Evaluation::of`, FACTS2 E): whether an expression in a tracked position can
  make it run again (`Reruns::{Yes(Evidence), No(Settled), Unknown(Why)}`), from `Calls`
  (tracked bindings, closed data, `untrack`), `Values` (decided branches, known primitives),
  `Origins::constant` and the imports; each node visited once per position (passed through or
  converted), kept by node, one explicit stack, stopping at functions; every part (a member
  chain's link, a call) has its own answer, whichever expression around it is asked first.
  `Yes` only for a read that always runs: an accessor's or memo's call, a store's own or
  absent key; never after a `?.`, on an undecided branch, nor for a props member
  (`Undecided::Props`: a prop given a literal is a plain value). `No` never for a spread of
  anything but an accessor-free literal, a converted object that may hold, copy or inherit a
  conversion method, a converted `untrack` result that may be an object, or `typeof` of a
  global no host defines. `static_chain` is the
  plain static member chain walk the rules share. `solid_check` exposes it as
  `CheckCx::reruns`.
  And `snapshots` (FACTS2 E + S applied to a component's body: the base of the
  `solid/reactivity` stack): `Captures::find` (one component's props objects with their hidden
  keys, the props premise, and its top-level `const`s holding a value read once, `Snapshot`:
  the read, the key a destructured local holds, the first source, `Source::{Signal, Memo,
  Store, Props, Accessor}`, whether the read can be written at a use, `Inline::{Exact,
  Unproven}`, the names it refers to, the candidates the type layer decides, whether it is
  spelled as a snapshot on purpose, the computed source it waits on; and for a `const` that
  reads a source without proof that the value at that path changes, the reason,
  `Unproven::{Field, Hidden, Store, Iterated}`); `placements::Placements::find` (one walk of
  the module: where each reference is read, `Read::{Whole, Shorthand, Through, Tag}`, in a
  tracked JSX position or not, inside an expression marked static or not; the module's
  component-shaped functions with their props objects; what each function literal given first
  to a call returns); `stores::Stores::find` (which paths of each store the module writes: a
  write at a path replaces the value there, a write under it leaves the object its identity);
  `Settled::find` (the module's premise-free answers: which functions' own code is a tracked
  position; which re-run on a source the call graph proves changes, to a fixed point through
  memos whose result is computed from the read); `Timing::find` (the module's re-runs under
  the props premise and `After { role, anchor }`: whether a function can run after an
  enclosing function's code returned, inherited along nesting, `untrack` callbacks and
  synchronous calls; `strict`, whether it may run where a read is not a plain read, a
  component's setup, an effect's callback; `detached`, whether its owner may be disposed at
  once, a `createRoot` callback and every helper it calls). Reads its inputs through
  `snapshots::Sources`, so the call graph, the origins, the constants and the evaluation fact
  are built only when an answer needs them; nothing in a module that may be opaque
  (`may_be_opaque`). `solid_check` exposes them as `CheckCx::captures`,
  `CheckCx::placements`, `CheckCx::stores`, `CheckCx::settled` and `CheckCx::timing`.
  A props object says what it is derived from (`PropsObject::from`: `Derived::{Parameter,
  Omit, Merge(Merged)}`, an alias as its object; a `merge`'s props arguments deduplicated and
  its literals' keys indexed once), and a snapshot made of prop reads only lists them
  (`Snapshot::props`), for `Captures::props_constant` to follow a key down to the parameter:
  constant time per answer, each (object, key) answered once and kept.
  And `prop_constancy` (facts-gaps F12, L7, #145): `PropConstancy::find(program, scoping,
  calls, jsx, constant)`, for each component this module alone renders
  (`PropConstancy::qualifies`: its sites all tags or direct calls, escaping nowhere but
  through a `<For>` child or an argument; then every use of its binding one of its tags (a
  closing tag is no use), a direct call whose argument is an object literal of constants, or a row
  callback `ROWS.map(Row)` over a `const` array of such literals that nothing else uses; or a
  function literal of a `const` object rendered only by member tags, `Calls::function_use`,
  every use of the object one of them; an exported component is `Unknown`), each key's answer over its tags, `Constancy::{Constant,
  Unknown(Unproven::{Sites, Spread, Namespaced, Changing})}`: constant when every tag passes
  there a value the compiler writes as a plain data property (`JsxFacts`, the render plan's
  `isDynamic` with tags, the static marker not honored: a keyed `<For>` item, a `<Show keyed>`
  parameter, a forwarded identifier), a constant (the caller's `constant`, the evaluation
  fact's `Reruns::never_changes`; a string; no value; text children, or one plain expression
  child) or nothing, with no spread (but of a literal of plain data at static keys: all its
  values when the compiler passes the literal plain, its constant ones otherwise; or of a
  `const` object of constants only this component's tags spread) and no
  namespaced attribute. `HandedOn::find(program, scoping)` (opus-pr151 B1), one walk on first
  use: the bindings with a reference that may hand the object on (anything but a member read
  that is no method's receiver, an object pattern's initializer, a JSX spread at a component
  tag that also passes an attribute or a child the transform keeps: else the component may get
  the object itself) and the bindings
  a declarator's initializer hands one on to, for `solid_check`'s `CheckCx::props_unwritten`. One walk of the module, skipped when no
  function qualifies; answers are lookups. `solid_check` exposes it as
  `CheckCx::prop_constancy`.
  And `written` (`written::written`, FACTS C and D together): whether every string an
  expression can produce is one the program writes, from `Values::each_leaf` (the result
  leaves with their expressions) and `Calls::data`: `Written::Constant` when every leaf is
  known to the constants, is the result only as no string but `""` (`Admits` without `TEXT`
  and `OTHER`: `c() && "<b/>"`), is a chain of member reads rooted at closed data no code
  writes or one read of an array of literals written in place, or is a text written in place
  that the constants do not hold (a literal longer than `MAX_TEXT`,
  `Values::long_text` for a `const` bound to one), or a `+` or template of such; else
  `Dynamic { span, source }` with the first other leaf (the operands of a `+` or template the
  constants do not fold are read too, so a text too long to hold hides no dynamic operand), or
  `Unknown(Unwritten)` with the reason (`Opaque`: the module; `Unfolded { span }`: the first
  leaf not folded). Read through parentheses and TypeScript wrappers, so an assertion changes
  no answer. Linear in the expression. `solid_check` exposes it as `CheckCx::written` (kept by
  node).
  `events` (for `solid/event-handlers`): `binding` (the compiler's and the runtime's event rule,
  `jsx::is_event_name`, moved here from the plan and the SSR spread), `attribute_path` (a spread
  makes every attribute a runtime prop), `Value` (a function, a bound handler, a truthy
  constant, unknown: from the tree and `Origins`), `HANDLERS`/`declared_handler`/`handler_name`
  (Solid 2.0.4's declared handler names) and `react_spelling` (`onDoubleClick`, `on<Event>Capture`).
  `modes` (FACTS.md M, `Modes::find`): whether a node runs in the client build and in the
  server build, `Reach { client, server }`, each `Run::{Runs, Never, Unknown(Why)}`. One walk
  with a stack of break and continue targets: conditions (`if`, `?:`, `&&`, `||`, `??`, loops,
  `switch` cases by strict equality, an optional chain's object) folded by the constants, in a
  module that reads its environment once per build (`isServer` from `@solidjs/web` bound through
  `values::Outside`, `window`/`document` objects in the client build), literal tests where the
  constants are opaque; abrupt completions per build, hoisted declarations (a `switch` case's
  with the `switch`), a case's test with the reach of no earlier match, a jump out of a `try`
  through its finalizers, unreferenced function declarations `Never` (no direct `eval` sees
  them, found once; none in a file that may be a classic script); a fold through a built-in a
  program may replace (`Values::relies_on_builtins`: `String(x)`, `.trim()`, `.join()`,
  `.filter(Boolean)`, an array converted) is `Unknown(Builtins)`, no proof; a function's body
  takes the reach of its creation; a
  component's props and children, a `catch`, a `for … of` body and a default are data. An
  undecided condition is `Unknown` with its reason: `Data`, `Environment` (a first walk follows
  the environment's reads through operators and `const`s to the tests they reach), `Entangled`
  (it reaches anything else, or code only one build runs writes), `Builtins`, `TooDeep`. Operator chains
  are walked along their left operands; both walks stop past `MAX_DEPTH`. Kept as sorted
  ranges, queried by binary search (`Modes::of`, `Modes::at`). The server-function pass's
  capture check reads it (a reference `Never` in the server build is no capture), as do
  `solid_check`'s rules (`CheckCx::modes`): `tests/modes.rs`, and `solid_equiv`'s runtime
  agreement.
  `jsx::is_component_tag`: the compiler's component test (Babel's `isComponent`), shared by
  the render plans and the mode facts.
  <!-- no-invalid-server-capture:begin -->
  `server::invalid_captures` (module, scoping, server options, where the caller keeps the mode
  facts, asked when a capture first needs them; they must be the pass's own, `Modes::find` with
  no `Outside`, or the check and the pass disagree on what is dead): the server-function pass's capture check walking on past its first error (the
  pass's own `ServerFacts::error` is the first), with the pass's gate (the directive's text;
  never a module-level file): `solid/no-invalid-server-capture` reads it
  (`tests/server_captures.rs`).
  <!-- no-invalid-server-capture:end -->
  <!-- no-unused-signal:begin -->
  `signal_tuples` (`SignalTuples::find`, for `solid/no-unused-signal`), on the call-graph
  facts (`calls`): each proven `createSignal` call destructured in the standard `const` shape,
  with no argument or a primitive literal one and no options; whether it is exported or visible
  to the dev tools (`DEV` or `getOwner` imported, a Solid module bound as a whole, an owner's
  `sourceMap` read); and every value use of each half as `Calls::uses` classifies it: each
  getter use is a read (no code is provably untracked, the module body included), a setter's
  contained calls (result dropped, arguments that cannot let the value out; a logical
  assignment may be a function) against any other use. An updater's parameter reads the value
  inertly only while every value written is a non-bigint primitive. An opaque module (`Calls::opaque`) has none.
  `SignalTuples::may_report`: a light walk and the scopes' references, a necessary condition of
  a report, so the rule builds the call graph only where it may report.
  <!-- no-unused-signal:end -->

## Markers

A rule's lines here sit between `<!-- <rule-id>:begin -->` and `<!-- <rule-id>:end -->`, as in
`solid_check`'s README ("Markers"). A new fact follows `solid_check`'s "Adding a fact".

## Invariants

- Read-only: `analyze` takes `&Module`; facts own their data and refer to the tree by `NodeId`
  and `SymbolId`, never by reference, so no fact can observe a tree a pass has changed.
- Facts read only `AnalysisOptions` (static marker, refresh, server, built-ins, lower show,
  conditional memoization, universal planning), never printing options (dev, hydratable,
  source maps, wrappers, delegation): those live in the emitters' option types, which this
  crate cannot name. What a mode changes about meaning is an explicit field, never read from
  the mode; the DOM and SSR compiles of one module share a key. `host` (`src/host.rs`:
  the TypeScript coverage and the render configuration, with the build that runs the module:
  `RenderConfig::build`, `Build::of_resolution` from `solid-js` 2.0.4's `exports`, a platform
  and the conditions listed, `RenderConfig::resolved_with` for a project with no server render,
  `module_build` with its `Unbuilt` reason; `Host::redirects`, what the host's own resolver says
  of the module's Solid specifiers, and `Host::test_module`) is read by no fact or plan, only by the checks, and is not part of the
  analysis's key (`AnalysisOptions::facts_key`).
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
`tests/calls.rs` (primitive identity, the #9, #10 and #18 reviews' reproducers and the
#36 review rounds': indirect calls, escapes, factories, class methods, registries, `.call` and
member calls, hoisting, type-only references, component-shaped non-components, preflights,
bridges, aliases, getters; deep chains, many functions and aliases, deep nesting, long member
chains), `tests/origins.rs` (primitives by
symbol and shadowing, arrays and what is not one, accessors known yes, no and unknown, the
import table, `arguments` reads), `tests/signal_tuples.rs` (the tuples and what is not one,
initial values, the dev tools, getter reads, contained and escaping setter uses, opaque written values; the pre-check against every body),
`tests/values.rs` (folds against Node on generated
expressions (arrays, joins, `filter(Boolean)`, `String`, `trim` among them), result leaves, opaque modules, shadowing, reads before the declaration, sources, the import hook;
wide concatenations, long alias chains, deep nesting, many bindings; the scaling kit's catalog),
`tests/calls.rs` (with the scaling kit's catalog, `solid_check/tests/support/scaling.rs`),
`tests/snapshots.rs` (sources, what is no snapshot and why, store write paths, placements,
detached and strict functions, candidates, re-runs, `After`, opaque
modules, linear on many captures, closures, components, deep nesting and long derived and memo
chains; runtime agreement under Solid 2.0.4 is `solid_equiv/tests/stale_captures.rs`),
`tests/evaluation.rs` (the evaluation fact's core and reasons, closed data with the #33 review
rounds' const objects, the reproducers of PR #68's review (functions passed on from a literal,
spreads and conversions, optional chains, answers independent of the order of questions), the
bundler premise, and every expression asked on the scaling kit, outer first and inner first:
many candidates, long `&&`/`??` chains, big joined arrays, deep member chains, chained
`.filter(Boolean)`, keyed, optional and call chains, spread literals, converted `untrack`
results, many const objects; its runtime agreement, an evaluation counter under Solid 2.0.4, is
`solid_equiv/tests/evaluation.rs`),
`tests/depth.rs` (the depth measure and the constants' walk, run with little stack left on
modules 20,000 levels deep through every node oxc's walk can nest on: neither overflows) and a unit test in `src/static_value.rs`: `cargo test -p
solid_semantic`. Golden facts over the probes:
`crates/solid_diff/tests/facts.rs` against `crates/solid_diff/facts.golden`.
