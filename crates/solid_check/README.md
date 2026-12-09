# solid_check

## Purpose

Checks: the read-only sibling of `solid_passes::Pass` (ARCHITECTURE.md D6). A check reads the
tree, the facts the JSX transform computed on it and, when the caller has them, the render
plans, and reports `solid_kernel::Diagnostic`s, with fix suggestions where an edit is known to
be safe. It never changes the tree and never emits code. Lint rules are checks; each one's
diagnostic code is its rule id (`solid/no-destructure`).

## Layer

Analysis: beside `solid_plan`, below the emitters, the passes and the pipeline. It depends on
nothing that can change a tree or print one, and only ever holds `&Module`: the layering is
what guarantees a check is read-only.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_semantic`, `solid_plan` (the `Plans`
  type), oxc's AST, visitor and scoping.
- **Used by:** `solid_compile` (`check`, `transform_with_checks`, `Session::run_checks`), and
  through it the host (`solidjs_compiler::check`, the napi `check` and `transform`'s `checks`);
  `solid_project` (`primitive`, `is_solid_module`: `solid/no-accessor-as-prop`'s signals declared in
  the file).

## Key types and entry points

- `trait Check { rule, description, needs, run, visits, component, jsx_element, jsx_child }`:
  a rule. `run` is a whole-module check with a walk of its own; the hooks are called by the
  runner's **one shared walk** (`Visits` says which): each component found
  (`ComponentFn`), each JSX opening element, each JSX child with its scope. Every rule
  shipped uses the hooks, so all of them together cost one walk of the tree, but
  `no-unused-signal`, whose facts walk a module importing `createSignal` once more (a light
  pre-check), and where a report stays possible build the call-graph facts
  (`solid_semantic::calls`) and walk it again (`solid_semantic::signal_tuples`), and
  `no-write-in-pure-computation`, which walks a module importing `createSignal` or
  `createStore` once (a necessary condition) and builds the call-graph facts only where a
  setter-shaped call sits directly in a function that may be a scope.
- `Check::jsx_whole_element` (`Visits::jsx_whole_elements`): a JSX element with its attributes
  and children, on the shared walk, before they are walked. `Check::call` (`Visits::calls`):
  a call expression, on the shared walk, before its callee and arguments are walked.
- `CheckCx`: what a check reads (`module`, `facts`, `plans`, `options`, `imports()`,
  `server_code()`, `text()`) and `report(span, message, suggestions)`. Nothing is reported in
  server-only code (`server_code()`: the facts layer's `solid_semantic::server::ServerOnly`,
  re-exported).
- `src/cx/`: the fact accessors of `CheckCx`, one file per fact (`render`, `imports`,
  `origins`, `calls`, `values`, `evaluation`, `modes`, `types`, `host`, `server`, `components`,
  `depth`, `styles`, `show`, `grants`), each with its `Cells`; `Shared` (public) holds one field per file
  (see "Adding a fact"). One `Shared` per module and generation: `run_typed` takes it, and
  `solid_compile::Session` keeps it with the tree, so two check runs on one session and the
  project's cross-module rule (`Shared::{imports, origins, server_code, file_type_scope}`, the
  slots the `CheckCx` accessors read) read the same slots (#63).
- `CheckCx::retained()` and `CheckCx::import_use(symbol)` (`src/cx/retained.rs`): whether the
  module keeps a value use of an import that may run in the host's build, `Ok(())` or
  `Unused::{Dropped(Unreferenced | Unkept | Opaque(reason)), Build(mode, run)}`. Import
  retention (`solid_semantic::retained`: one walk, then one propagation over the references;
  what a tree-shaker keeps, every rule erring towards "dropped") with `CheckCx::reach` and
  `CheckCx::module_build` (both builds when the host does not know which loads the module).
  For a rule whose report is "this import fails when the module is loaded": `solid/imports`
  and `solid/removed-api` (sol-pr32 1).
- `CheckCx::modes()` and `CheckCx::reach(span)` (FACTS.md M, `src/cx/modes.rs`): whether a
  node runs in the client build and in the server build, `Reach { client, server }`, each
  `Run::{Runs, Never, Unknown(Why)}` (`solid_semantic::modes`): conditions folded by the
  constants with `isServer` (from `@solidjs/web`, by name, through its namespace, or
  re-exported as the host proves) bound per build, `import.meta.env.SSR`/`DEV`/`PROD` only as
  the host attests Vite (`RenderConfig::vite_env`, `CheckCx::meta_env`), and `window`/`document`
  objects in the client build, abrupt completions per build, unreferenced function declarations;
  `Unknown` with its reason (`Data`, `Environment`, `Entangled`, `Builtins`, `TooDeep`). Ranges,
  binary search; above the depth gate `TooDeep`. `Never` too in a build where every site of a
  function that does not escape never runs (`CheckCx::called`, `solid_semantic::called`: a
  worklist over the call graph, built only where a mode answer is `Never`; recursion, cycles
  and directives that cross builds claim nothing). Built for the first consumer that needs an
  answer, never before: `no-write-in-pure-computation` asks last, of a write it would report
  (a write the client build never runs). `no-invalid-server-capture` hands the pass's check
  `CheckCx::pass_modes` (`cx/server.rs`) instead, which it asks at its first capture (the
  pass's dead-code proof): the mode facts from the module alone, as a compile finds them, since
  a project's exported constants (#115, #125) never reach the pass. Without module summaries, or
  where they prove no import of the module a constant (`Values::answered_outside`), it is this
  slot; debug builds assert the two equal there.
- `CheckCx::dead(span, build)` (`src/cx/dead.rs`, research D0–D4, ruling M): `true` only where
  a fact proves the node never runs in that build, development and production, hydratable or
  not; `false` is "not proven dead". The one place dead-code knowledge is gathered: the mode
  facts' `Never`; literal control flow (`Modes::find_with_control`: the children of a proven
  `<Show when={falsy literal}>` and of a `<Match when={falsy literal}>` written directly among a
  proven `<Switch>`'s children, the `fallback` of `<Show when={truthy literal}>`, the
  parameters and body of a function literal written as a `<For each={[]}>`'s child), in a
  module Solid's transform compiles, and only where the transform puts the part behind a
  getter (the compiler's own dynamic test, `JsxFacts`; a value passed as it is runs where the
  element is created, a function literal so passed has only its parameters and body dead; a
  value a comment reading `@…` precedes, anywhere in the run of comments before it, is taken
  as passed as it is, whatever the compiler's marker); certain throws (`Modes::find_dead`, D2: what follows, straight-line in its own
  function and outside a `try` whose `catch` completes, a member read of the literal `null` or
  `undefined` (not a TDZ read, which Vite's default build deletes), a call of a closed local function or IIFE
  whose own code never returns (one level), or a component tag naming one, and the later
  component elements of its JSX list; a top-level binding named like a component is not read,
  since solid-refresh may wrap it; a module whose body never completes makes the functions it
  only exports never run, the converse of ruling L, where nothing can read its bindings once
  its body fails, `CheckCx::sealed`: Vite attested with Solid's own renderer, and no import
  cycle, `solid_semantic::imports::acyclic`); the props and children a local component
  never reads (D3, `CheckCx::prop_unread` in `src/cx/unread.rs`: at a render site of a
  component whose code names every key it may read, with no parameter, an object pattern of
  static keys or C1's member-reads-only parameter, and no `arguments`; under the same getter
  condition; each site's props object is its own, so an escaping component counts too); the
  function literal given to an empty array literal's `map`, `forEach` and the other per-element
  methods (`reduce` with an initial value), with `Array.prototype` intact (D4, F4); and the call
  graph on those answers in every module (`Called::find_every`: a function with no site needs
  no `Never` elsewhere), in the closed world on function values (M10, `solid_semantic::closed`:
  a `let` function value overwritten before any read, an own method replaced by an arrow that
  ignores its parameters, a generator call whose result is dropped, `async` functions and
  generators escaping by nothing but their sites).
  Apart from `CheckCx::reach`, whose answers stay; nothing until asked, then two more walks.
  `solid_equiv`'s `dead` holds each shape and a twin that runs to Solid 2.0.4 in every build.
  Read by fact M1 (`CheckCx::changes`) and by the rules that adopt ruling M.
- `CheckCx::changes(symbol)` and `CheckCx::unchanging(getter)` (`src/cx/changes.rs`, fact M1,
  effective change): `Calls::changes` narrowed to `NotShown(Unshown::Ineffective)` for a plain
  signal no use of whose setter can change it (`Calls::ineffective`: a use that may not run,
  dead in both builds by `CheckCx::dead`, or writing the value held: the initial literal,
  `set(s())`, an identity updater); a setter passed on, exported or aliased stays a change (the
  premise). Silent tier: read only where the source is the subject (`Slots::never` through
  `Unchanging::holds_by`, `reactivity`'s after-await read); the evaluation fact, the memos and
  `Settled` keep `Calls::changes` (a first-witness summary would hide another read, #166). A
  store setter's call dead in both builds writes no path (`Stores::find`). `solid_equiv`'s
  `signal_writes` (`m1-*`) holds each shape and its twin against Solid 2.0.4.
- `CheckCx::effects()` (`cx/effects.rs`, research C5): the effects oracle
  (`solid_semantic::effects`). Of a function body, a range of statements or an expression, in
  one build or every build: `Effect::Pure` (runs no user code and completes normally) or
  `Effect::Runs { span, kind }`, the first evaluation that may run code (a call, a getter, a
  conversion, an iterator, a thenable, a setter, `delete`, JSX, a global lookup, ...), throw or
  leave. Anything it does not list stops the walk. One walk per asked range on first ask, kept;
  `Effects::allowing` takes the steps a caller accepts (never kept): a call, `new`, tagged
  template, member read or key conversion, and an identifier read it does not prove pure (a
  global's lookup, a binding not proven initialized).
- `CheckCx::never_read_by_receiver(span)` (`cx/once_reads.rs`, #385 R2): whether the identifier
  at `span`, the whole value of an attribute of a component tag naming a function of this module,
  is never read where that function's code runs: rendered only by this module's tags and direct
  calls, every render site seen (`CheckCx::renders_alone`, `CheckCx::prop_values`), its plain
  first parameter used only as static member reads (no alias, pattern, spread, argument, computed
  key, write or `delete`; no `arguments` read), the key read only inside the callback of `onMount`
  from `solid-js` (not a Solid 2.0.4 export: the call throws under a host that resolves
  `solid-js`), which never runs; a method called on the parameter where it runs inert at every
  site (`PropConstancy::inert_method`). A read once per instance (in setup, in `onSettled`) is
  not enough: a component created after an update reads the snapshot's old value
  (`pairs/audit-r2-show-reader`). One walk of the module on first use.
- `CheckCx::in_props_not_in_place(span)` (`cx/component_props.rs`): whether a span lies in JSX a
  user component is handed (its children or an attribute's value, at any depth; the runtime's
  in-place control flow, `<Show>`, `<Switch>`, `<Match>`, `<For>`, `<Repeat>`, does not count),
  unless the component is proven to insert that prop in place (#118: one plain parameter used
  only as `props.key` reads, the key read at most once, as a native element's JSX child in the
  JSX the function returns, through native elements, fragments, built-ins' children and other
  proven props, at most 8 components deep; no spread on the tag; `solid_semantic::in_place`).
  A component of this module, or (#134) an imported one the host's module summaries prove
  (`Host::imported_component`, D8's `inplace` lines: resolved as an exported constant is; a
  namespace import or a member tag such as `<Dialog.Root>` never). One walk and the call graph
  on first use, a memoized proof per prop, outermost ranges, binary search. For
  `solid/prefer-for`'s fix (#61, #118, #134).
- `CheckCx::show_lowering()` (`cx/show.rs`): the module's `<Show>` lowering as if `lowerShow`
  were on (its production default; `ShowFacts::as_if_lowered`, one walk per module on first
  use, or the analysis's own facts when the host lowers), so a rule asks
  `ShowFacts::lowered_without` of an edit; `Err(Unlowered::UnknownRuntime)` when the options
  carry no runtime module and the module imports a name the lowering reads from a module that
  may be the configured one. `CheckCx::solid_host()` (`cx/host.rs`, a cell): what the host
  attests of Solid's packages, `Host::of_bundler` over the aliases the host forwarded, read
  once per run (a string alias that is, holds or is under a Solid specifier, a regular
  expression that may match one, or an entry the host cannot describe leaves no Solid identity
  proven, with the reason in `Host::unproven`; Vite's own `@vite/env`/`@vite/client` ones
  keep the premise). `CheckCx::calls` is built with it: the one view of the host, so no rule
  asks it beside the call graph. `CheckCx::intrinsics()`
  (`cx/intrinsics.rs`, a cell): F4, `solid_semantic::intrinsics`, which
  built-in groups the module may replace or observe and whether it is opaque; a module too
  deep to walk is `Intrinsics::unknown()` (nothing intact). `Intrinsics::dom_global_intact(name)`
  (gaps-server-rules E): whether the module visibly installs or replaces `document`, `window`
  or another DOM global (a write of the global or of a member named so on any receiver, an
  object's or class field's key, a computed one the module does not spell, a string naming it,
  `Object.assign`/`defineProperty` on anything not fresh (but `Object.assign` with literal
  sources of spelled keys: those keys, A1), `Object`/`Reflect` reached as a member,
  a destructuring key or a string the module spells, a prototype reached by reflection (#290),
  code from a string); reaching the global object alone does not count.
  `CheckCx::starvation()` (`cx/starvation.rs`, a cell): `solid_semantic::starvation`, whether
  the module's code may never end (`may_starve()`, silencing only), built on `CheckCx::calls`;
  a module too deep to walk is `Starvation::unknown()` (it may starve).
- `CheckCx::server_dom()`, `CheckCx::modes_without_document()` and
  `CheckCx::reach_without_document(span)` (`cx/server_dom.rs`, gaps-server-rules D, ruling U):
  `ServerDom::Absent` only where the host attests no DOM on the server
  (`RenderConfig::server_installs_dom` known `false`), the module is not a test runner's, and
  `dom_global_intact("document")`; the mode facts under it fold `typeof document` to
  `"undefined"` in the server build (`Modes::find_with`'s `ServerDom`), with the call graph on
  those answers. Elsewhere, or in a module that reads no global `document`, they are
  `CheckCx::modes`' slot and `CheckCx::reach`. A second walk only where the premise holds and
  something asks; `CheckCx::modes` and `CheckCx::reach` never take the premise.
  `solid_equiv`'s `server_dom` runs each shape and its twin on Node. No rule reads it yet.
- `CheckCx::inserted_into_text(span, mode)` (`cx/raw_text.rs`, opus-355 review): whether a
  native element of a template written as a container's whole expression below an element in
  an HTML raw text element's content (`<title><b>{<a …/>}</b></title>`) is never an element of
  the document in the mode: the client's `insert` throws on the text node its walk reaches
  (the template static and handing out no node), the server's markup holds it as text (nothing
  before it in the raw text element may end the text). Also (#367) wrapped in an array, a
  logical or a conditional, inserted where the walk to the insert's marker throws, and after a
  `<plaintext>` in its template. One walk of the module on first use. Read by
  `jsx-no-script-url`.
- `CheckCx::rendered_into_text(site, function, element, mode)` (`cx/raw_text.rs`, #367): the
  same for a component's render site where such a template would be, whose function returns
  the element's static template as all it does (`CheckCx::returned_alone`). Read by
  `jsx-no-script-url` for a forwarded prop.
- `CheckCx::returned_root(function)` (`cx/returned.rs`, #246): the JSX element or fragment a
  function returns as its last word (an arrow's expression body, or its body's last top-level
  `return`), by the function's start; whether that `return` runs is the caller's. One walk on
  first use. Read by `reactivity`'s after-`await` kind.
- `CheckCx::returned_alone(function)` (`cx/returned.rs`, #367): `returned_root` where that
  `return` is all the function's body does (an arrow's expression body, or a body of that one
  statement), in a function neither `async` nor a generator.
- `CheckCx::may_reach_elements()` (`cx/delivery.rs`, #246): whether the module's code may reach
  an element (`Delivery::reached`, M2's walk) or F4 leaves the listeners or the DOM replaced:
  where not, nothing of the module's own can stop or redirect a native element's event. Read
  by `reactivity`'s after-`await` kind.
- `CheckCx::caught(span)` (`cx/caught.rs`, gaps-server-rules F, ruling T): whether a throw at
  the node is handled by a `try` of its own function (a `catch` that may complete without
  throwing, or a `finally` that may jump), with no function boundary between (a function's
  body and parameters, a class's instance fields); taken wide, and `Some(false)` is "not caught
  by its own function", not "escapes" (a nested function's caller may catch it); `None` above
  the depth gate. One walk on
  first use, ranges, binary search (`solid_semantic::caught`). No rule reads it yet.
- `CheckCx::never_delivered(attribute)` (`cx/delivery.rs`, fact M2): whether the user agent
  can never deliver the event of a handler attribute on a native element, in every client
  build the host makes: `solid_semantic::delivery`'s candidates (a `click` on a disabled
  control, its own `disabled` or a `fieldset`'s; a user-interaction event under an `inert`, the
  handler's subtree known with no `area`, `dialog` or `popover` and, for `click`, nothing a
  label, implicit submission or an access key clicks; or in JSX nothing mounts; the element's
  JSX root placed, never handed to code that may append to it, mount a portal into it or
  fullscreen a descendant) where the render facts hold the `disabled` or `inert` final in the
  template markup, on HTML-namespace elements, and (for an ancestor's attribute or a discarded
  root) the element in its root's tree, on the fresh DOM client (a hydrating client's adopted
  markup answers no tree; a template the lent layout refuses withholds them); F4 intact for
  listeners and the DOM; no code of the module reaching an element (`Delivery::reached`);
  other modules' code does not touch this module's elements (ruling U-dom, a
  `requestFullscreen` from there included). Never `hidden`, a dynamic `disabled`, a spread
  element, or a universal renderer. One walk on first use, two binary searches per question.
  `solid_equiv`'s `delivery` runs each basis and its twin under jsdom. No rule reads it yet
  (fact M1 will).
- `fix::remove_property(module, properties, index, plain)`: an object literal's property with
  the comma that separates it (its own comma when it has one, else the one before it unless a
  comment stands between, which then stays as a trailing comma), under the same comment
  guarantees as `remove_attribute`, `remove_argument` and `remove_statement`.
- `CheckCx::depth()` and `depth::MAX_PLANNED_DEPTH` (256 oxc AST levels; FACTS2 Z): whether the
  module is shallow enough for the walks behind the module-wide facts, measured once per module
  on first use by `solid_semantic::depth::within` (a walk that stops descending past the
  limit). Past it `CheckCx::render` is `None` (`try_render`: `Err(Unrendered::TooDeep)`),
  `CheckCx::values` and `CheckCx::calls` are opaque, each with the reason `TooDeep { limit }`,
  so a rule reading them is silent where the planner, the constants' walk or the call graph's
  walk could overflow the stack. Written code stays far below it (57 levels at most in the
  corpus). `CheckCx::render` plans the module on first use when the host passed no plans (no
  rule of the run declares `Needs::PLANS`): a rule may read the render facts after a syntactic
  trigger without declaring them, and a module nothing asks about is never planned.
- `run(module, facts, plans, options, rules) -> Vec<Diagnostic>`: runs a selection
  (`RuleSetting`: a rule and its severity) on one analyzed module, diagnostics in source order.
  A lowered TSRX module is checked like any other (its spans are the `.tsrx` file's); the tools
  filter what lands on generated code, write a fix in TSRX's spelling where the mapping is
  exact (a shorthand attribute, a dynamic tag's closing tag) and drop the fixes that still do
  not reload as TSRX (`solid_frontend`'s `admit`, ARCHITECTURE.md D11; the rules write TSX
  and stay unaware of the language), and the compile's own entries (`solid_compile::check`,
  `transform` with checks) do not run the rules on TSRX.
- `CheckCx::imports()` and `CheckCx::origins()`: the facts layer's import table and value
  origins (`solid_semantic::imports`, `solid_semantic::origins`), computed once per run on first
  use; re-exported as `Imports`, `Import`, `Origins`, `Primitive`, `primitive(name)` and
  `is_solid_module`. `solid_project`'s `no-accessor-as-prop` reads the same facts.
  `CheckCx::import_declarations()` (`solid_semantic::imports::Declarations`, once per run on
  first use): the declarations themselves in source order, each named specifier's imported
  name, token and span, and the first declaration of each module (`first`, `first_named`).
- `CheckCx::solid_host()`: what the host attests of Solid's packages (`Host::SOLID` with the
  bundler's forwarded aliases applied; unknown aliases keep the premise).
<!-- removed-api:begin -->
- `CheckCx::host_modes()` (`cx/render.rs`): the render facts' modes the host's build compiles
  the module in, from its render configuration (`generate`, `hydratable`: both of a web
  output's modes when hydration is unknown; dynamic output only over plans built for its element
  list), or why not (`Unbuilt`). `CheckCx::host_compiles()` (`cx/host.rs`): the host compiles the
  module after the checks (`Host::compiles`, a transform with checks), so the backend reports
  its own refusals: a rule that renames a compiler verdict (`Render::verdicts`) is silent there.
<!-- removed-api:end -->
<!-- writers:begin -->
- `Render::writers(node, mode)` and `Render::component_props(node)` (`cx/render.rs`): the
  render facts' writers per sink, with the winner and the `Reasons` it is not known to remain
  (`solid_plan::effective::Writers`, `ComponentProps`): what a rule reads instead of scanning
  an element's attributes for a spread, a ref or another spelling.
<!-- writers:end -->
- `CheckCx::values()` and `CheckCx::value(expression)`: the module's constants, folded once
  (`solid_semantic::values`, FACTS.md C), built for the first rule that asks: `Known`, `OneOf`,
  `Dynamic` with its source, or `Unknown`, exact JavaScript semantics in the confident core the
  module documents. The render facts' `WriteValue::Dynamic { source }` names the expression to
  ask about. `CheckCx::keys(object)` (an object literal's definitions, `values::keys`: the
  constants built only for a computed key) and `CheckCx::attribute_value(value)` (a JSX
  attribute's value, a string's references decoded). `CheckCx::style_object(object)`
  (`cx/styles.rs`, kept by the object's node): what an object literal writes as a `style`, its
  definitions with, for each, the CSS property the key names for `setProperty` and the CSS
  parser alike (`print::style_name`; unknown for a key that is no plain identifier), whether it
  is the key's only definition, and whether its value is a plain literal. `style-prop` reads
  the last two.
- `CheckCx::written(expression)` (`cx/written.rs`, kept by node): whether every string an
  expression can produce is one the program writes (`solid_semantic::written`): `Constant`
  when every result leaf of the constants is known, is the result only as no string but `""`
  (`c() && "<b/>"`), or reads closed data no code writes (`ICONS.home`, `Calls::data`);
  or an array of literals written in place, or is a text too long for the constants to hold
  (and a `+` or template of such); `Dynamic { span, source }` with the first other leaf (an
  operand beside a text too long to fold included); `Unknown(Unwritten)` with the reason when
  the constants do not answer (`Opaque`: the module; `Unfolded { span }`: a leaf). Through
  parentheses and TypeScript wrappers: a type changes no answer. `no-innerhtml` reads it, and
  reports all but `Constant`.
- `CheckCx::guards()` (`cx/guards.rs`, one walk of the module on first use, within the depth
  gate): where each reference sits, by reference id (`Place`: in a test, a comparison, the
  operand of `!`/`typeof` or an assertion statement's argument; in a variable's initializer;
  the innermost component element whose prop or child holds it; its function), each binding's
  first reference in a test, and the argument spans of each setter's calls (`in_write_of`).
  Every question after the walk is a lookup or one closure-free binary search, so an answer
  never costs the depth or the other references (#146). `reactivity` reads it to withhold the
  fixes another reference may guard or narrow, and the write-backs.
- `CheckCx::update_reach()` (`cx/update_reach.rs`, one walk of the module on first use, within
  the depth gate, #241): a whitelist of the JSX positions where a live update changes only a
  native element's text. `closed()`: the module can neither reach an element nor run code
  because of an update nor replace a built-in (no unbound name but a few pure globals, read;
  no `toString`, `valueOf`, `prototype`, `constructor`, `createElement`, `children`, `this`,
  `import()`, `delete`, computed key that is no literal, `Observer`; no `ref`, directive,
  spread, custom element or `<style>`; each handler a function whose parameters only read the
  event's key or value, listening to what a person does; no style naming a transition or an
  animation). `inert(reference, function)`: in a closed module, the reference is the whole
  expression of an allowed attribute (`ATTRIBUTES`, `aria-*`, `data-*`, `attribute_allowed`)
  or text child (`TEXT_TAGS`) of a calm native element in a calm template, in the JSX
  `function` returns as it is; `Some(primitive)`: a child or `class` needs a primitive source.
  `calm_source(scoping, function, symbol, primitive)`: the binding holds the component's own
  props parameter's member (the component rendered only by tags passing a literal, a name or
  a `createSignal` accessor's call) or such a call (primitive: literals written to the
  signal). `reactivity` keeps a fix only there.
- `CheckCx::reruns(expression)` (FACTS2 E, `src/cx/evaluation.rs`): whether an expression in a
  tracked position can make it run again, `Reruns::{Yes(evidence), No(settled), Unknown(why)}`
  (`solid_semantic::evaluation`), kept by node (a part's answer never depends on the order
  of questions): `Yes` only from a proven accessor's or memo's call or a proven store's own
  or absent key, evaluated whenever the expression is (never after a `?.` or on an undecided
  branch; a props member is `Unknown` with `Undecided::Props`); `No(settled)` says how long
  the value stays the same, over time (never a value known when compiling: `typeof window` is
  invariant): `Settled::Invariant` (`Reruns::invariant`) when neither it nor anything it was
  computed from ever changes, `Settled::Fixed` when it never changes but a leaf is a `const`
  the constants know only as a choice its initializer made (`const ok = !props.user`, #149;
  the fact does not follow the initializer), `Settled::Snapshot` otherwise;
  `Reruns::never_changes` is either of the first two. Closed data (FACTS2
  D) is `CheckCx::calls().data(symbol)` (`Data::{Closed, Open, Unknown}`), a stylesheet import
  closed only when the host forwarded its bundler's configuration. Read by `prefer-for` (the
  subscription half of "re-evaluated") and `components-return-once` (conditions that never
  change).
- `CheckCx::prop_constancy()`, `CheckCx::prop_constant(id, key)`,
  `CheckCx::props_member_constant(component, captures, object, key)`,
  `CheckCx::parameter_member_constant(parameter, key)` (a read of the props parameter itself,
  from a reader that holds no component: the parameter the only props object, nothing takes
  it in a declarator) and
  `CheckCx::snapshot_constant(component, captures, snapshot)` (facts-gaps F12, `src/cx/props.rs`):
  whether a prop of a component never changes, `Constancy::{Constant, Unknown(Unproven)}`
  (`solid_semantic::prop_constancy`). `Constant` needs every render site visible (a component
  rendered only by this module's tags: its binding's tags, direct calls with an object literal
  of constants, row callbacks over a `const` array of such literals, every use of its binding
  one of those (a closing tag is part of its element, no use); or member tags `<o.k />` of a `const` object every use of
  which is one of them; an exported component stays `Unknown`) and, at every tag, a value the compiler writes as a plain data property at the key
  (the JSX facts' static classification, the render plan's own getter-or-plain decision: a
  keyed `<For>` item, a `<Show keyed>` parameter, a forwarded `ctx={ctx}`; #145), a constant
  (`CheckCx::reruns` never changes: `Reruns::never_changes`, `Settled::Fixed` or
  `Invariant`; a string, an attribute without value, text children) or nothing, with no spread (but of an object literal of plain data at static keys,
  or of a `const` object of constants only this component's tags spread)
  and no namespaced attribute; and the component's props objects never written nor handed on
  (`CheckCx::props_unwritten`: member reads, object patterns, JSX spreads beside an attribute
  or a kept child (a component may get a spread object itself otherwise), `merge`/`omit` and
  aliases only; no `arguments`). `merge`/`omit` of the props are followed (`Captures::props_constant`: a merged key
  is constant when the literal default and every site's value are). Built once per module,
  never before a rule is about to report on the props premise (`CheckCx::renders_alone`, a
  call-graph test kept by function, comes first; no walk when no function qualifies). The
  props premise of `reactivity`, `no-destructure` and `components-return-once` asks it;
  `no-module-scope-reactive-primitive` does not (a constant written into module-scope state
  still leaks between requests).
- `CheckCx::prop_values(id, key)` and `CheckCx::props_aliased(id, a, b)` (research C1,
  `src/cx/props.rs`): under per-prop constancy, what each render site passes at a key, one
  `SiteValue::{Constant, Plain, Getter { fresh }, Unknown(Unproven)}` per site (the key's
  last writer in source order; a spread of a binding, a namespaced or `__proto__` attribute
  there: `Unknown`; any site not seen: `Err(Unproven::Sites)`), and whether one site passes
  the same binding at two keys (`Aliasing::{Disjoint, Shared, Unknown}`; an absent inherited
  key such as `toString` never disjoint). A method called on the props parameter
  (`props.f()`) is no hand-off when every site's value there is inert
  (`PropConstancy::inert_method`: an arrow, a function literal or a frozen `const` literal's
  method of no parameter returning a constant, naming neither `this`, `super` nor
  `arguments`; #207), and a frozen literal's member (`f={o.m}`) is constant.
- `CheckCx::comments()` and `CheckCx::comment_meaning(span)` (FACTS2 K): the module's comment
  table (`solid_syntax::comments::CommentTable`, the module's own slot, shared with the
  compile's `requireImportSource` and refresh readers) and what the comments starting inside a
  span mean (`None`, `Plain`, `Some(kinds)`), O(log n): `src/cx/comments.rs`.
- `fix` (FACTS2 K): `remove_attribute`, `remove_argument`, `remove_specifier` (a named import
  from its braces, with its own comma, the comma before kept when a comment stands between),
  `remove_statement` →
  `Removal::{Edits, Refused(Refusal)}`. The deleted text is the node and whitespace on one side
  (its whole line when it is alone on it), never a line break ending a `//` comment; a space
  stays where two tokens would meet; a meaningful comment inside refuses
  (`Refusal::Meaningful(kinds)`), a plain one goes with the node unless the caller passes
  `PlainComments::Refuse`; a statement before that relied on ASI gets its `;` when the next one
  would continue it, and removing the statement that keeps a string out of a prologue is
  refused (`Refusal::Directive`). Local scans and O(log n) lookups per removal: `src/fix.rs`.
  `solid/imports` uses `remove_specifier`.
- `types` (ARCHITECTURE.md D12): `Ask` (`Accessor`: one of Solid's accessor types, by the
  alias declaration's module; `ArrayMap`: the standard library's `Array`/`ReadonlyArray`
  `map`), `Question` (an ask at an identifier's span), `Answer` (`Yes`, `No`, `Unknown`) and
  `Pending` (the diagnostic for each outcome; `unknown` is the rule's fast-facts result;
  `Pending::settle` takes the answers the facts or the summaries already know and leaves only
  the open questions; `MissingExport`, a gate, and `ExportedBy(SolidModule)`: the project host
  answers them from its resolver's runtime link fact for `solid/imports`), `ImportedToken` (a question's token that names an import, for the
  project host's summaries). A rule declaring `Needs::TYPES` reports such a case with
  `CheckCx::ask` (and `CheckCx::imported_token`); `run` resolves every case as unknown (the
  compile's checks: no type layer), `run_typed` keeps them (`Checked { diagnostics, pending,
  imported }`) for a host that answers them (`solid_project`, `solid_types`). Fix gates
  (research 2.3, T1 and T4): a case's suggestion may hang on questions of its own
  (`Pending::gate`, `Pending::fixes`: offered only when each answers yes, withheld with no
  type layer; the diagnostic keeps its own outcome; `Pending::questions` lists the case's own,
  `Pending::own`, then the fixes'). A rule marks a fix `Suggestion::verified` and the runner
  gates it on `Ask::Verify` (the edited file type-checks as the original: its syntactic and
  semantic diagnostics a sub-multiset of the original's by code, message and anchor, none
  starting inside an edit, its declarations and its programs' files unchanged), offered
  unasked in a file TypeScript does not check, withheld where TypeScript versions may read its
  pragmas apart; it decides only that the fix type-checks. `Ask::Reported` (T2): TypeScript
  reports a semantic diagnostic (syntactic ones are not read) starting in a span, the gate
  `CheckCx::report_where_unreported` (silence tier). T3 (#188): the type layer reads a
  canonical `// @ts-check` as an effective `checkJs` for `Ask::Checked`.
  `asks_types(rules)`. `Ask::Any` (a gate): the type at a token is `any`. `TypeScope::of(program,
  programs)` and `CheckCx::type_scope()`: whether TypeScript checks the file, three-valued
  (`Checked`, `Unchecked`, `Unknown`; `solid_semantic::host`): its pragmas, its dialect, then
  the host's knowledge of the programs that hold it (`AnalysisOptions::host`); a rule reads
  `Unknown` as checked (`may_be_checked`). `CheckCx::render_config()`: the host render configuration
  (`RenderConfig`, each field known or not).
- `REGISTRY` (each rule's `RuleMeta`: its check, its levels in eslint-plugin-solid's presets,
  the options it reads; collected by `build.rs` from each rule module's `pub(crate) const RULE`,
  so a new rule is a new file, `docs/rules/README.md`), `registered(id)`.
- `RULES`, `rule(id)`, `recommended()` (every rule as a warning), `NEEDS` (what checks read:
  within the JSX transform's own facts, so a host checks on the transform's analysis for free).
- `ComponentFn`: a component handed to the `component` hook: a function the facts layer finds
  component-shaped (`solid_semantic::components`, `ComponentShapes` re-exported:
  eslint-plugin-solid's rule, narrowed: they hold JSX of their own; not lowercase-named, an
  object literal property's value under any key (PascalCase included, #109: a `<For>` row in
  `dynamic-tag.bench.tsx`; not a key naming a component, nor a literal passed directly to a
  call), render props, callbacks of a non-PascalCase call, IIFEs, methods or class fields; a
  lowercase-named one or a property's value that a proven Solid render site renders is one too,
  `Calls::function_use`: `<rows.item />`, `<Dynamic component>`, `createComponent`), found by
  its `Finder::leave_shape` on the shared walk: each function that may be a component goes to
  the `component` hooks with its shape (`components::Shape`); a lowercase-named or keyed one
  keeps what they reported only when its uses show a
  render (`Shape::decide`, asked only then, so the call graph is built for a report); uses never
  remove a candidate (a row or a call says nothing of when it runs). `no-destructure` alone
  skips a parameter destructured directly when every use is a call with primitive arguments
  (`FunctionUse::primitive_calls_only`). A lowercase binding is handed over only where the
  module imports `Dynamic` or `createComponent` from Solid (`components::renderers`) (the nodes `Finder::reads`, nothing walked twice); not one the
  facts layer finds re-rendered (`components::ReRendered`: never a tag, never exported, only
  ever called directly at the top of a JSX child the compiler re-evaluates, where its body runs
  again with every change it reads).
- `built_in_in_scope`: whether `<Show>` written in a scope renders the runtime's built-in (the
  compiler imports it there, by its own shadowing rule, `solid_semantic::shadowing::
  shadowing_at`, or it is Solid's own import): the condition of every fix that writes a
  built-in.

## The rules

Named after eslint-plugin-solid's (MIT), whose semantics they follow, narrowed to what the
compiler's facts decide.

<!-- rule-list:check-rules begin: generated from docs/rules/listing/ by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists` -->
| Rule | Reports | Fix |
| --- | --- | --- |
| `solid/components-return-once` | an early `return` in a component, or a final `return` of a ternary or logical expression (TypeScript's wrappers aside), decided by a condition that changes, proven or under the props premise (an `if`'s test, a `switch`'s discriminant against a `case`, a loop's test or iterated value but a `do … while`'s or a literal's; a ternary's first test, a logical's left): it reads, whenever it is evaluated, a source that changes (`CheckCx::reruns` `Yes`, an `untrack`ed read too), or a derived accessor's call or a signal's that fact F2 proves flips and moves the run to another `return` or another branch of the final one (`CheckCx::flips_choice`, the two rendering different output), a member of the props not constant at every render site (the props premise; `CheckCx::props_member_constant`), a snapshot of such a read (`Captures::snapshot`, or a `const` the component initializes from such a condition, `const ok = u !== undefined` over `const u = props.user`, #149), or a local the props pattern binds; not an unknown condition (`matchMedia`, `localStorage`, a module `let`, an imported context: they may never change), a truthiness settled whatever the rest holds (`x && false`, `x \|\| FORCE`, `[s()]`, `typeof`), a branch the constants never take or an `if`'s test never takes (a signal proven never to change holding a literal, or every value it can take of one truthiness, #237), a return a finalizer overrides, a function only ever called with primitives, or used only as the rows of a `const` list of constants (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`: per-prop constancy, #159), or code after a statement that always returns (an `if` whose test is proven to take a branch that does, too, #326). A changing choice returned in a branch an `if`'s test is proven to take is reported (#327). Reported unless the facts prove the return never runs in either build (`CheckCx::dead`) | `<Show>` (`!(test)` for an empty consequent; for `a && b` only where `a` renders nothing whenever falsy: a boolean, or a source none of whose literals is `0` or `""`, `Range::blank`, since `{0 && x}` renders `0`; or, with the type layer, a type grant, `CheckCx::never_blank_renders`: `props.open` typed `boolean` in a component the module never renders, a `createSignal<boolean>` every write of which is honest; the residual: a caller passing `any`, a `0`/`1` database boolean, or unchecked JavaScript), `<Switch>`/`<Match>` for a chain, when they can be the built-ins there (imported in the same fix when the file does not import them, so TypeScript resolves them; under the file's own alias when it has one) and no branch, nor a later `<Match>` test, reads what the condition narrows (TypeScript types a child outside the condition, #124: through a `const` alias of the condition too, a `this is` method's object, a destructured union's other locals; the props object itself unless its type is proven not a union); always a fragment around the condition; no fix at all where the condition reads a binding holding a snapshot (`const ok = !props.user`, `({ on }) => …`: moved into JSX it reads the same snapshot, #149). A guard (`if (c) return a;` directly before the final `return b;`, the only early return) becomes `<Show when={c} fallback={b}>a</Show>` or `<>{c ? a : b}</>` |
| `solid/event-handlers` | on a native element the DOM or SSR output lays out, by the compiler's event rule (`on` and an upper-case letter is a listener for the rest lowercased; anything else an attribute): a function or Solid's bound `[fn, data]` written as `onclick={...}` (an attribute: its source text, never run), any lower-case `on…` name (a declared event or a React spelling fixed to its handler; `once`, `only`, `onfoobar` with no fix, not on a custom element); React's `onDoubleClick` and `on<Event>Capture` (events no browser fires; not on a custom element); a constant (`"code"`, a number, `true`) bound as a listener because the element has a spread (throws). Only where TypeScript accepts it (`TypeScope`): a file it does not check, an object literal spread's props it does not check, or, asked (`Ask::Any`, a gate), an element whose one spread is `any` | `onClick` (Solid's declared spelling, else the event capitalized), `onDblClick`, `onclick` for the constant; none for a capture spelling, onto a name the element has, next to a spread that is no object literal (it may carry the handler), for a name that is no declared event, or for SVG `onbegin`/`onend`/`onrepeat` |
| `solid/imports` | `import { X }` from `solid-js`/`@solidjs/web` that provably does not link when the file runs (`Ask::MissingExport`, a gate the project host answers from its resolver's runtime link fact: no file the module can load, from any installed copy and under any `exports` condition set, exports the name), where eslint-plugin-solid's `v2` table (`preferred_source`) places `X` in the other module; only where the file is known unchecked (`TypeScope::Unchecked`); not a name the module re-exports (the same binding), not with a forwarded alias that may redirect a Solid specifier (`CheckCx::solid_host`); gates, so nothing without a project host; not type-only specifiers, default or namespace imports | the specifier moved as written, when the file has a value import of the preferred module and the import links there (`Ask::ExportedBy`): the declaration's module rewritten when it is alone, else `fix::remove_specifier` and the preferred module's first named import, or a new declaration before this one; never when a comment stands inside either declaration or before a new one |
| `solid/jsx-no-script-url` | on a native element a web renderer lays out, decided from facts at source level (`docs/rules/jsx-no-script-url.md`, #388: the JSX writes the URL; whether the element is ever built is not asked): in a build the project has, where the mode emits, an attribute that is the URL sink's winner with nothing else on the element that may write it but a `ref` (`Render::writers`), in a namespace that makes it a URL (`Render::namespace`, the catalog `solid_html::url`), whose value is a `javascript:` URL as the WHATWG parser reads it: the compiler's folded text (parsed as markup), or a result leaf the constants know (`print`) or whose known start decides the scheme (`Values::prefix`); not a fold that rests on a replaceable built-in; nothing when another JSX transform may compile the module (`Calls::solid_jsx`). In a checked file only the spellings Solid's JSX types declare, written once, through the TS2322 gate (`report_unless_rejected` for a value TypeScript types `string` by construction, else `report_where_accepted`), and only a value whose every leaf is written in the element or read from a local `const` whose value is written in its declaration (`CheckCx::literal_const`); one read from a `const` with no comment before or inside its declaration, or with a TypeScript wrapper or a comment anywhere in the attribute, only where TypeScript reports nothing from the attribute through the declarators (`report_where_unreported`, #244) | none |
| `solid/no-boolean-enumerated-attribute` | a boolean on `draggable` that Solid 2.0.4 prints as no keyword (`""`, or nothing), where the element's default is the other state: `true` (bare, or `Value::Known(Bool(true))`) on an HTML element (a breakout tag, `solid_plan::breaks_out`) whose `auto` state is not draggable (not `img`, `embed`), `false` on an `<img>`; `false` on `autocorrect` on an element that is not an autocapitalize-and-autocorrect inheriting one (removed: On); `aria-hidden`/`aria-checked`/`aria-expanded`/`aria-pressed`/`aria-selected` where the element's role supports the state (one constant `role` token, a `<button>`'s implicit role; `aria-hidden` everywhere): `true` (`""`, no value), `false` on `aria-expanded`/`aria-pressed`/`aria-selected` (`undefined`); a boolean of unknown value by its operator (`!`, comparisons, `in`, `instanceof`, `&&`/`||` of such) on these and `draggable`; `spellcheck={false}` on a text field (`textarea`, `input` with no type or `text`/`search`/`url`, not always read-only or disabled: a `readonly`/`disabled` whose value may be absent is edited then) or an editing host (one bare, `""`, `"true"` or `"plaintext-only"` `contenteditable` kept in every mode) with no JSX ancestor writing `spellcheck` or spreading keys it cannot close (`CheckCx::spreads_closed`: static keys the module spells, each a plain attribute no check reads), where the host's browser checks spelling (`RenderConfig::spell_checker` not known `false`: a VS Code extension's manifest); only where the element is built (`Render::built_where_placed`, DOM: a component's JSX child or prop from its own template's root; or `Render::placed_unless_refs` where every ancestor `ref` only keeps its element, `CheckCx::refs_around_write_nothing`, and every spread on it and them is closed, its values primitives) and, in every web mode, emitted with this attribute the `draggable` sink's winner and no reason (`Writers::of`, a hydrating client's `ADOPTED` aside; a closed spread's `SPREAD_BEFORE`/`SPREAD_AFTER` aside), `draggable` only where a press starts a drag (`drag_happens`: the root's style picture known, `ProgramScan::styles_known`: plain paint-only CSS, no style tool, no style or interaction construct in any module or page, only quiet packages; the module's other `draggable`s settled; no `width`/`height`; static text for `true`; an `<img>` `src` that loads), printing `""`/absent (`print`), in a build that may run it (`reach`, `Run::possible`), and where the host may hydrate (`hydratable`/`server_render` not known `false`) only where the element's JSX runs whenever its function does in the client's and the server's build (`Run::Runs`) and no module branches on the build (`ProgramScan::builds_agree`: the server prints this element, which the client adopts); nothing with no root read unless the host compiles (`Host::compiles`); `spellcheck` nothing with no root and no configured `spell_checker`; where the host attests the client's build alone, also where that build's runtime data decides (`Why::Data`, `Entangled`, `Component`); every value on `report_where_accepted` (TS2322 and the value diagnostics in the attribute). [`docs/rules/no-boolean-enumerated-attribute.md`](../../docs/rules/no-boolean-enumerated-attribute.md) | none (the keyword is not what Solid prints) |
| `solid/no-browser-globals-in-server-function` | an unbound `document` read in the body of a function the server-function pass extracts under the host's directive (`CheckCx::server_functions`, `server::extracted`; not a generator), where it is the body's first evaluation not proven to complete normally (`solid_semantic::effects`: everything before it, from the body's start, provably completes; a call, a member read, an `await` of anything but a primitive literal, a loop, `try`, an undecided branch or an earlier read stops it) and the mode facts prove it `Runs` in the server build (`CheckCx::reach`); only where the host attests the pass (`RenderConfig::server_directive` set: unknown without `serverDirective`) and no DOM shim (`RenderConfig::server_installs_dom` known `false`: the project's own attestation, `render.serverInstallsDom: false`, #291, unless its manifests name a known DOM installer or preload); not in a module that names `global`/`globalThis`/`require`, imports for side effects or a DOM installer, or calls `import()`, nor in one naming `@solidjs/web` where a redirect of Solid may apply (`CheckCx::solid_host`); in server-only code too, through the gate on TS2304/TS2349/TS2351/TS2552/TS2584 at the token (`report_where_accepted_anywhere`) ([`docs/rules/no-browser-globals-in-server-function.md`](../../docs/rules/no-browser-globals-in-server-function.md)) | none |
| `solid/no-destructure` | a component's props destructured in its parameter, or in its body (`const { a } = props`, the props being the parameter or Solid's `merge`/`mergeProps`/`omit`/`splitProps` of it), unless its locals are read only where Solid binds a value once by design (a native element's handler or `ref`, a component's tag, `/*@static*/`) or not at all, or (the parameter, each key bound directly) every use of the function is a direct call with primitive arguments, or every key it takes is a prop constant at every render site, by per-prop constancy (`CheckCx::prop_constancy`: a component rendered only by this module's tags (the tags of a lookup `const C = o[k]` of a private `const` object holding it included, #385), each passing a constant, a value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a forwarded identifier), text children or nothing at the key, no spread (but of a `<For>` item or a forwarded props object, as for `solid/reactivity`, #385 R3), the props never written); a prop's value destructured in its body (`const { a } = props.inbox`) when a local is read in a tracked JSX position. Reported unless the facts prove the destructuring never runs in either build (`CheckCx::dead`) | parameter form: never (#400: the pattern runs each prop's getter once, before the body, `props.key` at each use, so a getter that runs code (a component child, a call at the site, a memo read) runs at another time and another number of times; a key whose read runs no code is plain or constant, and a pattern of such keys is not reported); a prop's value, when every render site passes the member's prop plain (an object literal of data properties evaluated once at the tag, never a getter the compiler writes): each use reads the member (`props.inbox.a`) and the declaration goes, when the pattern is plain, every use a read and the root the same binding there, and no value at a path strictly above a local's (the member's object, the props themselves) handed to a call, a method's receiver, a member tag, a component's prop or child, a `ref` or event handler, an iterator, `await` or conversion, or bound, returned or stored elsewhere, nor a direct `eval` (#181) |
| `solid/no-innerhtml` | on a native element a web renderer lays out (not a known universal output, not a component's prop), decided from facts (`docs/rules/no-innerhtml.md`): `innerHTML` or `prop:innerHTML` whose value is not proven to be text the program writes (`CheckCx::written` is not `Constant`: a prop, a call, an import, a `let`, a member of data other code may write, or a value the constants do not answer; #316 also reports a global read in an exported function when the module is opaque solely through inert literal evals, `CheckCx::evals_inert`; static: every value is a literal this module writes, through bindings nothing outside the module can reach, a closed signal, store, local function or forwarded prop included, ruling P; no type is asked of the value, a cast or a declaration proves nothing); the `innerHTML` that is the last child property the DOM keeps and that the server plans and drops (`SinkWriters::kept`), with no spread, refused form, custom element, universal or unplanned element, platform content or alias among the content writers' reasons, unless both modes are proven to print the same (`Writers::children_markup`: `null`/`""` beside children that print nothing, or a constant that is exactly the markup the JSX children write, in an element of ordinary content), asked once per element; a constant with no markup (`print::markup_text`); React's `dangerouslySetInnerHTML`. Reported unless the facts prove the element is never built (`CheckCx::dead`: in both builds, in the client for the conflict and `prop:innerHTML`). Every report where TypeScript is known to report no TS2322 in the attribute or does not check the file (`report_where_accepted`); a string written in place on `report_unless_rejected` | `textContent` for a constant with no markup where the DOM's write is final (`Fate::Final`: a value known at compile time, no `ref`, directive, spread or custom element anywhere in the module) and the attribute is the content's only writer in the DOM and on the server (the same output); none for React's form (the migration parses an inert attribute's text as content, which the element's context decides) |
| `solid/no-invalid-server-capture` | a function-level server function (the pass's eligibility: a declaration, expression or arrow whose directive prologue holds the directive; not a method; not nested in another) reading a binding declared between the module and itself, or, an arrow, `this`/`arguments` from around it: the server-function pass's capture check (`server::invalid_captures`), every capture at its reference, in server-only code too; not in a module-level file, not in a `.tsrx` module (the pass runs on its compiled output there), not a type-only reference, not a named function expression's own name | none |
| `solid/no-module-scope-reactive-primitive` | a proven `createSignal(value)` (not a derived signal) in the module's own body, run there by the server build (M), in an SSR compile (the host's `module_build` and `server_render`), or, in a project host, where the build fact proves a server build renders the export holding the tag per request (`CheckCx::loads`, gated on `Ask::Rendered` at that export: from an SSR entry's `render` or default export calling `@solidjs/web`'s renderer, through the tags each run evaluates), whose setter's only use is a call by name with a parameter or member read (props), in a component the module renders by a tag that M proves runs in the server build directly in an export: every render the server runs shares it (`docs/rules/no-module-scope-reactive-primitive.md`) | none (a design change) |
| `solid/no-react-specific-props` | `className`, `htmlFor`, `key` on a native element the DOM or SSR output lays out, where TypeScript reports no TS2322 on it (a file it does not check; elsewhere the type layer's answer) | rename (unless `class`/`for` is there too); remove `key` |
| `solid/no-restated-default-options` | an option or prop passed the value Solid 2.0.4 uses without it (`solid_semantic::defaults`: `ownedWrite: false` on `createSignal`/`createOptimistic`; `lazy`/`sync`/`transparent: false` on `createMemo`; `defer`/`schedule`/`sync`/`transparent: false` on `createEffect`/`createRenderEffect`; `keyed: true` on `mapArray`; `keyed` on `<For>`, `keyed={false}` on `<Show>`), written as a boolean literal, `as const` on one, or `!0`/`!1` (`defaults::literal`: what TypeScript accepts there and runs nothing), on a proven primitive call (`Calls::primitive`) or a proven Solid component (`Calls::component`), no host alias that may apply to Solid (the call graph is built with `CheckCx::solid_host`); the prop the component's only entry of its name with no spread or `__proto__` (`Render::component_props`), the option defined once in the options argument's object literal, of known keys with no spread or `__proto__`, whose other properties can observe no receiver (`defaults::restated` over `CheckCx::keys`: no accessor, no method, each value a literal, a template or an arrow function); in a module that leaves `Object.prototype` intact (F4's `Builtin::ObjectProto`); `<Show>`'s only where `lowerShow`'s verdict is the same without it (`CheckCx::show_lowering`); not where TypeScript reports TS2322/TS2353/TS2769 on the span when asked (`report_unless_rejected`). Not `<Match>` (its props are handed out), not an unbound built-in (the configured runtime's). `docs/rules/no-restated-default-options.md` | the attribute (`fix::remove_attribute`), the property and its comma (`fix::remove_property`), or the whole options argument when it is the only option (`fix::remove_argument`); none over a comment that means something |
| `solid/no-single-arg-create-effect` | Solid's `createEffect`/`createRenderEffect` called with one argument, not a spread (`Calls::primitive`, proven: the import binding or a namespace member, from `solid-js`/`@solidjs/signals`, no alias the host forwarded touching Solid and no redirect of the project's own resolver: `CheckCx::solid_host`), where the build that runs the module throws: `solid-js` only in the client build (`CheckCx::module_build`, the host's: a compile's own `generate`, a project's with `serverRender: false` and its resolver's platform and conditions, or a project host's build fact proving the client build loads the module, `CheckCx::loads` and the `Ask::Loaded` gate; unknown is silent, a test runner's file included) and `@solidjs/signals` in either (`PrimitiveCall::package`), and the mode facts prove the call `Runs` there (`CheckCx::reach`; not in a function nothing runs, `Calls::runs`), and `executes` proves the call happens in the client build (research F1, `Needs::executes`; in the server build too where the report rests on it). Only where the coverage fact proves TypeScript does not check the file (it rejects the call, TS2554/TS2556: `report_unless_checked`); not in server-only code ([`docs/rules/no-single-arg-create-effect.md`](../../docs/rules/no-single-arg-create-effect.md)) | none |
| `solid/no-store-mutation-outside-setter` | a depth-one write (assignment, update, `delete`) to the binding `Calls::tracked` says holds a proven store (`createStore`, `createOptimisticStore` tuple's first element, `createProjection`'s result; identity built with `CheckCx::solid_host`; its root a fresh object or array literal), in the own code of a timer's callback written in place (`Scheduled::Timer`, `Calls::runs`) that no site of the module calls (`Calls::sites`), not `async` nor a generator, in a module that writes no timer global and names no global object; only a project host's proven client build (`Host::ask_redirects`, `CheckCx::module_build`); never a handler (a synchronous dispatch inside a setter runs it). Only where TypeScript accepts the write (`report_where_accepted`, TS2339/2540/2542/2551/2704/2790/7053); not in server-only code ([`docs/rules/no-store-mutation-outside-setter.md`](../../docs/rules/no-store-mutation-outside-setter.md)) | none |
| `solid/no-unassigned-vars` | a `let`/`var` with no initializer and one declaration, read and never written (the scopes), so always `undefined`; a `ref={el}` the compiler assigns counts as a write (`solid_plan::assigned_ref`: through `!`/`as` on an element, `satisfies` too on a component), and a read whose value only becomes a ref or is tested to fall back (`ref={c ? el : f}`, `ref={[el]}`, `ref={el ?? f}`, `ref={el ? el : f}`, `{...{ ref: el }}`) as none; not in a `for`-`in`/`of` head, an ambient declaration, a module with a direct `eval`/`with`, or at the top level of a file with no import or export (a classic script's globals, `solid_semantic::script`; not a file the compiler transforms, JSX, `.jsx`/`.tsx` or `.tsrx`, which is an ES module, nor CommonJS, where a top-level `var require`/`module`/`exports`/`__filename`/`__dirname` keeps the module function's value), nor, in sloppy code (CommonJS included), a `var` an Annex B block function assigns or `var arguments`, nor a namespace's exported `let`/`var` (`N.x`, which `N.x = 5` writes). In a file TypeScript checks (a TypeScript dialect, `.tsrx` included, `// @ts-check`), only what it does not report (TS2454, TS7005, TS7034): a type that takes `undefined` as written (`T \| undefined`, `any`, `unknown`), `let x!: T`, no type read where declared and not exported (`report_unless_rejected` over the declarator and its references), any other type only on the type layer's no (`report_where_accepted`); every case under `// @ts-nocheck`; in JavaScript with no pragma, the coverage fact (`TypeScope`): the checked reading where a checking program may hold the file or the host cannot tell (`solid_project`'s store, the compiler's `checkJs` option the Vite plugin fills from `checksJs`), and where the host knows no checking program holds it all but what `checkJs` would report (a JSDoc `@type` before the statement, its `export` or its binding; an exported `let`/`var`; a script global read in a function, a class property, a method's computed key or a namespace). Pragmas by `solid_semantic::pragmas` | none |
| `solid/no-unused-signal` | a `const` destructuring Solid's `createSignal` (`const [count, setCount] = createSignal(0)`, not exported; `solid_semantic::signal_tuples` on `solid_semantic::calls`) with no argument or a primitive literal one (string, number, bigint, boolean, `null`, a template with no expression) and **no options**, that is **never written** (no setter, or one nothing references, while the getter is read) or **never read** (its setter referenced, every reference of it a call whose result is dropped and whose arguments cannot let the value out: a value that is never a function, or an updater computing a primitive from its parameter; the getter absent or with no value use, every use of it a read; an updater's parameter inert only while every value written is a non-bigint primitive); never a store or an optimistic value, nor in a module importing Solid's `DEV` or `getOwner`, binding a Solid module as a whole or reading an owner's `sourceMap` (the dev tools may read and write any signal of an owner); a binding TypeScript reports unused (TS6133) is left to it wherever it checks the file (the coverage fact, `TypeScope::may_be_checked`: a host that cannot tell counts as checking) | none (report only) |
| `solid/no-write-in-pure-computation` | a signal's or store's setter called by its name directly in a pure owned scope, only as the call-graph facts prove it (`solid_semantic::calls`, `CheckCx::calls`): the scope is a function literal given in place to a proven `createMemo` (its compute), or to a proven `createEffect`/`createRenderEffect` whose effect half is a literal too (the compute half), or a component rendered only by tags naming its own binding and not escaping; the setter is the standard `const` tuple's of a proven `createStore`, or of a proven `createSignal` over a value provably not a function with no options or a plain literal leaving `ownedWrite` off; the write is in the scope's own body (`Reach::Yes`), not in a function it holds (helper, IIFE, `untrack`, `runWithOwner(null, …)`), not in JSX it holds, not in a component's parameter defaults; the scope is created only by the module's own code (no escaping function, which another module or a cleanup may run, reaches a site creating it or a function enclosing it, and no site creating it sits in the props or children of a component other than Solid's `Show`/`For`/`Switch`/`Match` (`Site::props`: getters it may read in its cleanup): Solid's guard stands down during disposal), and nothing in a module referencing `onCleanup`; only for the client build (#105): the host proves it loads the module (`CheckCx::loads`), the write runs there wherever its scope's body runs (`CheckCx::reach` `Run::Runs`, with C3's reach through calls, `isServer` folded, Vite's `import.meta.env` where attested; `Never` and every `Unknown`, runtime data included, silent), and a chain of `Run::Runs` sites creates the scope there, with nothing before the write (or the next site) that may complete abruptly there (#105 review: a call not proven to return, a getter, a conversion, a loop, an undecided `return`, a temporal dead zone; `createSignal`/`createStore`/`createMemo`/`createEffect` and helpers of the module proven to return excepted). Solid 2.0.4's development build throws there in the browser (`REACTIVE_WRITE_IN_OWNED_SCOPE`); its server build and production do not | none (report only) |
| `solid/prefer-for` | decided from facts (`docs/rules/prefer-for.md`): `{items.map(item => <li />)}` as a JSX child the compiler re-evaluates, holding JSX, over a receiver proven an array (the facts, or the type layer), not over a plain list (evaluating it subscribes to nothing, and its mutation re-runs nothing: a literal of constants or a `const` holding one; a fresh array the built-ins make from values that read nothing: `Array.from({ length: 5 })`, `[...Array(3)]`, `Object.keys(CONFIG)`) | `<For each={items}>{item => ...}</For>` when `For` is the built-in there (imported in the same fix when the file does not import it, so TypeScript resolves it; under the file's own alias when it has one), for a callback with no parameter, the item, or the item and an index (each read of the index becomes `i()`, `<For>`'s accessor); only where the rows show after an update what `.map`'s show but for their DOM identity, which `<For>` keeps (the fix's purpose), and, under hydration, where the module reads its environment only in native elements' handlers written in place and neither the row nor the list reads a value the server's build and the client's may hold apart (a prop, an import, a signal written outside such a handler) |
| `solid/prefer-structured-class` | a native element's `class` built as a string (eslint-plugin-solid's trigger: a template or `+` holding a conditional, logical or call part, or `.join`), written by that attribute alone (the writers: `Sole::Yes` on the class in the DOM, no class token apart, not under a static marker) in an effect (`WritePath::Unknown { effect: Some(true) }`: the host attests its effect wrapper is on, never the compiler's default standing in; not a compile for the server), re-run by a proven signal, memo or store read of a source that can change (`Reruns::Yes`, `Calls::changes`), every piece's printed text known (`Values::leaves`; a join's nullish and a filtered join's falsy leaves print nothing in both forms) with the token sequence a class array's item prints the same in the DOM and on the server (`print::class_item`: no inherited name such as `toString`, no array index, no repeat) and an order the array's writes keep (`print::class_array`: one piece changes, the last that prints, its outcomes sharing no class; two outcomes at most unless the host says `hydratable: false`), whole class names, and a list (a class always there before the piece that changes) | none: the array form keeps classes code outside the element adds, the string form wipes them |
| `solid/reactivity` | a top-level `const` (or a `let` nothing writes) of a component holding a value read once (`CheckCx::captures`, `solid_semantic::snapshots`), at a path the module shows can change: a prop (`props.a`, on the props, Solid's `merge`/`omit` of them or an alias of either, `const p = props`: the props premise), a signal's call whose setter is used, a store's member chain at a path the module writes, a memo's call whose function re-runs on a read its result is computed from, a store's member destructured, or a value computed from such reads with operators only (`props.size ?? "md"`, `count() * 2`), unless every read is a prop constant at every render site, by per-prop constancy (`CheckCx::prop_constancy`: a component rendered only by this module's tags (its binding's, member tags `<o.k />` of a `const` object, or the tags of a lookup `const C = o[k]` of a private `const` object holding it, #385), direct calls with an object literal of constants (`Card({ title: "x" })`) and row callbacks over a `const` array of such literals (`ROWS.map(Row)`), each passing a constant, a value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a forwarded identifier), text children or nothing at the key, no spread (but of a literal, of a `const` object of constants only this component's tags spread, of a keyed `<For>` item over a `const` list of data literals (one given to a local identity function included) or over `Object.entries`/`Object.values` of a `const` object literal of them, only this component's tag spreads, or of the props object of a component whose own code only reads it, every key no attribute after the spread writes again that component's prop, #385 R3), the props never written; a read two keys deep, `props.data.type`, when the prop is so and every value it holds is a `<For>` row's nested data literal holding a constant there, which no component reaching it writes into or hands on: `PropConstancy::nested`); also the top-level `const`s of a function the body calls in place at its top level (an IIFE, a `.tsrx` setup code block) and `const x = (() => expression)()`, used as a whole value: in a tracked JSX position; in the own code of a computation or a native element's function child; in code that runs after the body (a native event handler and its helpers, a timer, an observer, `onCleanup`, an effect or a computation that re-runs). Not a member of a value (`props.user.name`, `user().name`), an array pattern, a use marked `/*@static*/`, a cleanup or computation under a `createRoot` callback. Not a value handed whole to a component of this module that never reads that prop where its code runs (#385 R2, `CheckCx::never_read_by_receiver`: `<B key={x} />`, `B` rendered only by this module's tags and direct calls, every render site seen; its plain props parameter used only as `p.k` reads, never written, its `arguments` unread; `p.key` read only in the callback of `onMount` from `solid-js`, which Solid 2.0.4 does not export, so it never runs; a method called on `p` where it runs inert at every site; a read once per instance, in setup or `onSettled`, is still reported: a component created after an update reads the old value). Also a signal read after an `await` in an async computation (the in-place `async` compute function of a proven `createMemo`, `createEffect` or `createRenderEffect` created by a top-level statement of a component's body): in its own code, in a top-level statement after one that awaits whenever it completes, a call of the accessor of a signal a top-level `const [s, setS] = createSignal(literal)` of the same body creates before it (no options), its getter handed to no one (`CheckCx::escaped`, every use a direct call outside a component's props) and its setter only called, in a native element's event handler, with a primitive literal other than the initial one (not a prop's, a store's or a memo's read: a tracker outside the component may recreate it), run in the client build whenever the body runs to it (`CheckCx::reach`: not after an unconditional `return`, `throw` or `break`, nor in a branch the mode facts rule out or do not decide), when the code before the `await` reads nothing tracked (the compute function's parameters plain names): the effects oracle (`CheckCx::effects`, every build) follows it to the `await` and accepts only a read of a binding it does not prove initialized (named, with its plain alias: `Calls::canonical`; a read rooted at either is silent), any other step (an accessor's call, a member read, any call, code the module does not see, a conversion, an `await` of another value) silencing the computation, and main's walk of it too (nested functions included, at most 256 nodes, no code of the module's run, the accessor never named: every report is one `main` makes), and when the module cannot run the computation again by hand (it imports neither Solid's `refresh` nor `Errored` nor a Solid namespace, names no unbound `Errored`, and the memo's binding is plain and does not escape: `CheckCx::escaped`), and only where the stale value shows (#246: an async memo returning the read, shown as `{m()}` in the returned template of a component kept mounted, written by an `onClick` before it on an element nothing makes inert, in a module that reaches no element) (no fix) Also a member of a rendered component's props object (the parameter, `merge`/`omit` of it, an alias: the props premise) assigned or updated (`props.label = …`, `props.n++`, `p[key] ??= …`), not a member of a member, `delete` or a destructuring target, nor a write that never runs in either build (`CheckCx::reach` is `Reach::NEVER`: `if (false)`, a `const` the constants fold, after a `return`), where TypeScript accepts the write (`report_where_accepted`: TS2540 on a `readonly` prop is TypeScript's) (no fix). Every kind: reported unless the facts prove its site never runs in either build (`CheckCx::dead`, ruling M: a component never rendered, code after a certain throw, a function never called, a part of the JSX never read) | read the source there, when the value is one proven source's read (never a computed value), every name means the same at the use, the use is not in an effect's callback or a helper the setup or an effect also calls, and the update the fix makes live changes only a native element's text, by a whitelist (`CheckCx::update_reach`, #241): the use is the whole expression of an allowed attribute (`title`, `class`, `lang`, `dir`, `role`, `aria-*`, `data-*`; `alt` on `<img>`, `placeholder` on `<input>`/`<textarea>`, `colspan`/`rowspan` on `<td>`/`<th>`) or text child of an allowed native element in the JSX the component returns, no component, `?:`, `&&` or child expression on the way, each other attribute and child of the element and each tracked attribute of its template a literal or a read of a name nothing writes, in a closed module (no unbound name but `Math`, `JSON`, `Number`, `String`, `console`, `Array.isArray`, a few functions and constructors, none written; no `toString`, `valueOf`, `toJSON`, `toPrimitive`, `prototype`, `constructor`, `createElement`, `children`, `this`, `import()`, `delete`, computed key that is no literal, `Observer`; no `ref`, directive, spread, custom element or `<style>`; handlers functions whose parameters only read the event's key or `checked` (never `value`: an `<output>`'s is its text), listening to what a person does; no style naming a transition or an animation), of a calm source (the component's own props parameter's member, the component rendered only by tags passing a literal, a name or a `createSignal` accessor's call; or such a call; a child or `class` needs a primitive: literals written to the signal). Never in a function: a handler, a timer, a cleanup or a computation |
| `solid/removed-api` | an import of a Solid 1.x name from `solid-js`/`@solidjs/web` that does not link (`Ask::MissingExport`), or from a 1.x subpath that loads nowhere (`Ask::MissingModule`, one report at the module), only where TypeScript does not check the file and no alias touches Solid; a removed 1.x attribute form the host's web output refuses (`solid_plan::effective::Verdict::RemovedAttribute` in `CheckCx::host_modes`, every one), only in a check-only host (`CheckCx::host_compiles`) and where TypeScript reports no TS2322 there; `<Ctx.Provider>` where `Ctx` is a module-level, unexported `createContext` result of `solid-js` that is only used as a JSX tag or `useContext` argument (no `Provider` in Solid 2: the element throws), not where TypeScript reports TS2339 there | `isEqual as equalFn`, where `isEqual` links (`Ask::Renamed`) |
| `solid/require-async-server-function` | a function the server-function pass extracts under the host's directive (`CheckCx::server_functions`, `server::extracted`), not `async`, not a generator, with a `return <value>`, where every `return` of its own body gives a value that is never a Promise and that the runtime encodes for the client (`solid_semantic::serializable`, #287 P-1: literals but regular expressions, templates, unary/binary/update results, unbound `undefined`/`NaN`/`Infinity`, array literals and object literals of data properties (no method, getter, setter, spread, computed or `__proto__` key; no `then` key at the top) over those, `&&`/`\|\|`/`??`/`? :`/`,` over those, no top-level string, template or `+` chain whose literal text (through substitutions, branches, `,` and array elements; parts an allow-list) holds a lone surrogate or may start the string with U+FEFF (the client reads it as UTF-8), and inside a literal a parameter the module cannot have changed: a strict module with no direct `eval`, plain, no default, no `arguments`, no pattern or rest in the list, every parameter (rich arguments keep identity) never written, every reference returned or an operand of a primitive operator or a test); only where TypeScript has no expected return type to check the `return`s against (a declaration or a variable's direct initializer, no return or variable type, no overloads, no JSDoc type tag in the module); nothing where the module writes a conversion the result's encoding runs (F4 `intrinsics`: a built-in prototype written through, `join`, or a member named `toString`/`valueOf`/`toJSON`, any receiver); nothing where a redirect of Solid's packages may apply (`CheckCx::solid_host`); in server-only code too ([`docs/rules/require-async-server-function.md`](../../docs/rules/require-async-server-function.md)) | none |
| `solid/self-closing-comp` | an element with no children (every child ASCII whitespace the compiler's `trim_jsx_text` reduces to nothing: whitespace across lines) written with a closing tag; with the plugin's options (`SelfClosingComp::with_options`: `component` `"all"`/`"none"`, `html` `"all"`/`"void"`/`"none"`; `RULES` runs the defaults, `solid_project`'s `Config::checks` the configured instance), also a self-closing element that should not be. Beside a spread or a content property (`children`, `innerHTML`, `textContent`, `innerText`) too: whitespace children are none there in every mode (`has_jsx_children`) | ` />`; `></tag>` |
| `solid/style-prop` | in a native element's `style`, decided from facts (`docs/rules/style-prop.md`): the render facts' writers (the DOM or the server writes it, the plan's winner of the style sink, none of `SPREAD_AFTER`/`REPEATED`/`ALIAS`/`REFUSED`/`UNIVERSAL`/`UNPLANNED`), the host's output mode (`RenderConfig::dom_tag`), the style object fact (`CheckCx::style_object`) and the constants' attribute values; a camelCase key whose lowercase spelling no CSS property is (`fontSize`, `unknownStyleProp`; not `COLOR`, not a name the data does not know, not a key that is no plain identifier: `" coLor "` is `color` in the markup), only where TypeScript does not report TS2353/TS2561 on it (`report_where_accepted`); a string written in place (a literal or a template), unless the plugin's `allowString: true` (`StyleProp::with_options`; absent is `false`; `solid_project`'s `Config::checks` picks the configured instance; the camelCase report reads no option, and the plugin's `styleProps` is not supported: a native element's `style` is always checked) | `"font-size"` for a key, where the rename is proven to add that declaration and change no other (every key named, no spread or `__proto__`, the key defined once, every other key a custom property or a camelCase key that is no property, with a plain literal value; not computed; in a file TypeScript may check not into a declared property); a string's object form from its declarations (`print::style_declarations`: plain ones only, and only where the object prints the string's own text in the markup; every name a known or custom property; in a file TypeScript may check, one over a property whose type takes only keywords is `Suggestion::verified`: offered only where the edited file type-checks, #69 item 2), not beside a spread (`SPREAD_BEFORE`), nor where the server's markup may not be as written (`MARKUP`), nor over a comment |
| `solid/valid-use-server` | a server directive the server-function pass ignores or rejects (`docs/rules/valid-use-server.md`): a module-level directive file's export whose value is never a function (the pass's export trace, `ExportedBinding::not_a_function`, without what TypeScript erases; nothing where the pass rejects the file), a directive on a method, getter or setter (the pass's own error and message, `CaptureError::Method`, only in a check-only host: `CheckCx::host_compiles`; not in a `.tsrx` module, whose pass runs on the compiled output), the directive's exact text as a statement past a body's prologue or in a nested block (`server::misplaced_directives`; not in server-only code); only where the host's pass runs (`serverDirective`); a server-function helper imported from `@solidjs/web` that does not link (`Ask::MissingExport`), only where TypeScript does not check the file | none |
| `solid/validate-jsx-nesting` | a template the web output's `validate` refuses (`solid/invalid-markup`: the HTML parser does not keep its markup as written), the compiler's own verdict renamed (`CheckCx::invalid_templates`, the emitters' layout lent by `solid_compile`), only in a check-only host (`CheckCx::host_compiles`), where every web mode the host may build refuses it (`render.generate`, `render.hydratable`), Solid's transform compiles the module's JSX (`Calls::solid_jsx`) and a build may render it (`reach`, `Run::possible`); the markup validated with the attributes that decide a parse (`solid_html::validate::decided_attributes`: `annotation-xml`'s `encoding`, a `font`'s `color`/`face`/`size`, an `input`'s `type="hidden"`), which the compile's validator drops; on the server, not where a value is written inside such a tag. [`docs/rules/validate-jsx-nesting.md`](../../docs/rules/validate-jsx-nesting.md) | none |
<!-- rule-list:check-rules end -->

What each rule leaves alone, and why, is in its module's documentation (`src/rules/*.rs`).

## What the rules decide from

The rules decide from the compiler's facts (D4: scopes and references, the JSX
classification and static marker, static folding, built-in shadowing), the facts layer's
import table and value origins (`solid_semantic::imports`, `solid_semantic::origins`: computed
once, shared with `solid_project`), the module summaries (D8) and, last, the type layer (D12).
The audit below lists every decision a rule made from the shape of the syntax and what it
reads now; *kept* marks a decision that is the rule's definition or a JSX/eslint convention
(changing it would change the rule's scope, which stays as it is).

<!-- rule-list:check-decisions begin: generated from docs/rules/listing/ by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists` -->
| Rule | Decision | Before | After |
| --- | --- | --- | --- |
| all | which functions are components | eslint-plugin-solid's syntactic rule (`ComponentFn`, in this crate) | fact: `solid_semantic::components` (`ComponentShapes`, the same rule; its `Finder` runs on the shared walk), shared with the facts API (D4 1.1 `component_shapes`, an editor's "component"). The refresh pass's registration (D4 `components`, D8 `component`) stays separate: top-level, capitalized, at most one parameter, JSX or not; neither set holds the other, and using it would change every rule's scope |
| all | server-only code | `ServerCode` (in this crate: the directive, then a fixed point over references) | fact: `solid_semantic::server::ServerOnly`, computed on demand (no `Needs` flag), with the server-function pass's own directive test (`server::has_directive`); the pass's `ServerFacts` sites are not the set (no object methods, nothing nested in an extracted function) and are not among the JSX transform's facts (`NEEDS`) |
| all | Solid's imports | `Imports`, by symbol (in this crate) | `solid_semantic::imports::Imports`, shared with `solid_project` |
| `components-return-once`, `prefer-for` | `<Show>`/`<Switch>`/`<For>` is the built-in in a scope (a fix's condition), and how the fix writes and imports it | a lookup with its own copy of the compiler's shadowing flags | `solid_semantic::shadowing::shadowing_at`: the rule the compiler's `BuiltinShadowing` answers each tag with; `CheckCx::built_ins_for_fix` on the import facts (an alias of Solid's export, a type of that name at the top level, the declaration to join) |
| `components-return-once` | early, final and guard returns; what renders nothing | statements and literals | kept: control flow is the tree's (no fact orders returns) |
| `components-return-once` | a branch reads what the condition narrows (no `<Show>`/`<Match>`) | references: an identifier or `this` and its static members, by symbol | kept: TypeScript's narrowing is syntactic too (a test's references, a call's arguments, a method's object, the object of a member tested, except on the props objects unless compared with a literal or the props' type may be a union; a `const` the test reads followed to its initializer, TS 4.4's aliased conditions, one not found withholding the fix; a later `<Match>` test as a branch; the other locals of a destructuring, by their shared declaration: `solid_semantic::snapshots::props_objects`, the parameter's written type an object type literal, an interface or a top-level alias of these, or a plain parameter of a `function` with no default); no type is asked; a trie of the narrowed paths, linear in what is read |
| `components-return-once` | a condition that changes (reported) | everything not proven constant | the evaluation fact's `Reruns::Yes` (`CheckCx::reruns`; a memo's call only where `Timing::changes` shows its value changes, #149), at any part evaluated whenever the condition is, and through a proven `untrack(fn)`; else, through the operators, members, calls and literals evaluated whenever the condition is (not a logical's right or a conditional's branch the constants do not select, nothing after a `?.`), a props member (the props premise, unless `CheckCx::props_member_constant`), a snapshot (`CheckCx::captures`: not a candidate's, of a computed source that changes, not `CheckCx::snapshot_constant`), a `const` of the component's whose initializer is such a condition (the rule's own walk, once per `const` in source order, where the captures hold no snapshot of it; #149), a local the props pattern binds (unless `CheckCx::prop_constant`); none under the props premise when every use calls the function with primitives (`FunctionUse::primitive_calls_only`), or a member constant at every site counting rows of a `const` list of constants (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`, `CheckCx::prop_constancy`); a truthiness settled whatever the unknown parts hold is no change, and a branch it never takes is not walked; a derived accessor's call (fact C7) only through fact F2 (`CheckCx::flips_choice`: the run's `return`, or the final conditional's branch, `Choice::other_value`, changes after the write) |
| `no-accessor-as-prop` (`solid_project`) | a local accessor from Solid's primitives | its own by-name walk of the declarations | `Origins::accessor`, shared |
| `no-accessor-as-prop` | a local binding that is no accessor | always asked (`Ask::Accessor`) | `Origins::accessor` = no: nothing asked |
| `no-accessor-as-prop` | a function written as a value attribute | — | `Origins::holds` = function (a `function`/class declared, a `const` bound to one), or a function/arrow written in place (not on `class`/`style`): reported, no fix, through the same TypeScript gate |
| `no-accessor-as-prop` | an import that is no accessor | summary kinds; `function`/`unknown` asked | a `function` export the summary marks `plain`: nothing asked |
| `no-accessor-as-prop` | which attributes TypeScript checks | the attribute's name (`Typing`) and the file's dialect (`TypeScope`) | kept (D12: Solid's JSX types, decided without asking) |
| `no-destructure` | the props objects (`merge`, `omit`, `splitProps` of the parameter) | a source-text search for the helpers' names, then imports by symbol | the import table alone (`Imports::imports_solid`) |
| `no-destructure`, `reactivity` | a tracked JSX position | containers, `/*@static*/` from the JSX facts; `on*`/`ref` by name | the JSX facts for the marker; `on*`/`ref` kept (eslint's handler convention: on a component the compiler passes `onX` as a prop) |
| `no-destructure`, `reactivity` | a fix reads the same binding at each use | scoping (`find_binding`, references, writes) | unchanged: scoping is the fact |
| `no-invalid-server-capture` | which functions are extracted, what they capture | — | the server-function pass's own capture check and gate (`server::invalid_captures`), scoping, its dead-code proof (`CheckCx::pass_modes`: the mode facts without the project's constants); silent on `.tsrx` |
| `no-react-specific-props` | a native element the DOM output lays out | a lowercase identifier tag (JSX's own rule), the host's output mode (`RenderConfig::dom_tag`; unknown: silent) | kept |
| `no-react-specific-props` | TypeScript does not report the attribute | every file | the coverage gate (`report_where_accepted`, TS2322 at the attribute): a file TypeScript does not check at once; a checked one only on the type layer's no (Solid 2.0.4's JSX types declare none of the three) |
| `no-unused-signal` | the tuples, every use of each half, contained writes, whether every value written is a primitive | — (new) | facts: `solid_semantic::calls` (the proven `createSignal` call and its standard tuple, every value use of each half by kind, opacity, `solid_semantic::signal_tuples` on it (`Origins::holds` for an initial value or a written value named by a binding); kept in `signal_tuples`: where a call's result is dropped, contained setter arguments, the dev tools (every getter use is a read: no code is provably untracked) |
| `no-unused-signal` | whether TypeScript reports the binding unused | — (new) | the file's dialect and pragmas (`solid_semantic::pragmas`), then, in JavaScript with no pragma, the host's `checkJs` (`AnalysisOptions::checks_js`) |
| `no-write-in-pure-computation` | the pure scopes, the setters, whether the write runs there | `solid_semantic::purity` (PR #10's own engine: component shapes, helper fixed point, `await` order, array callbacks) | facts: `solid_semantic::calls` (proven primitives, `Role::Compute`, `Rendered::Written` with no escape and only render sites, the standard tuple's setter, `PrimitiveCall::value_first`, `Calls::region` = `Reach::Yes`, opacity, escapes and sites for the reach from escaping functions, `Site::props`), the mode facts (`CheckCx::reach`: client `Run::Runs` at the write and at every site of a chain creating the scope, C3's reach through calls), the host's build (`CheckCx::loads`); kept in the rule: the options literal, JSX depth, parameter lists, `onCleanup` references, an `import.meta` read under an attested production build, and what may complete abruptly before the write on the chain (`Prefix`: C5's oracle stops at JSX and at bindings declared outside the range) |
| `prefer-for` | re-evaluated, holds JSX | the JSX facts | unchanged |
| `prefer-for` | an array whose items never change | literals by AST kind | `Origins::constant_array`, a literal whose elements the compiler's static folding (`solid_semantic::static_value`: literals, templates and operators of them) evaluates, or `true`/`false`/`null`, or a `const` never written holding one (through `as const`, `satisfies`); an array (`Origins::is_array`) whose value the evaluation fact proves never changes (`Reruns::never_changes`); a fresh array the realm's built-ins make in place (`Origins::built_array`: an array literal, `Array(…)`, `new Array(…)`, `Array.of`, `Array.from` without a map function, `Object.keys/values/entries`) from values the evaluation fact proves read nothing (`Reruns::No`), lists of the same kind, object literals of data properties, or, for `Object.keys`, a `const` holding an object or array literal (`Origins::literal_object`); a `const` array literal of this module every reference of which is a `.map` receiver given a function of at most two parameters (`CheckCx::literal_list`, `as const` included); a member of a row of such a list of primitive records, read only as `row.key` (`CheckCx::literal_row`: `Array.from({ length: item.lines })`); a `const` snapshot of a plain signal's accessor (`CheckCx::call_snapshot`, `Calls::plain_signal`: silence, recall-map §3) |
| `prefer-for` | the receiver is an array | always the type layer (`Ask::ArrayMap`; unknown: reported, with the fix) | the fix only over a receiver the facts prove a dense array made where it is written (`Origins::dense_array`: an array literal without a hole, `Array.from`, `Object.keys`/`values`/`entries`, `Array`/`Array.of` of not one argument, an array method of one; no type trusted, no binding followed: `.map` skips a hole, `<For>` renders it); any other receiver reported without a fix, and only where TypeScript checks the module (no `@ts-nocheck`, no pragma TypeScript versions read apart, `Ask::Checked` yes: no `noCheck`, `checkJs` for JavaScript), on `Origins::is_array` (a `const` holding an array, an array-typed assertion, ...) or the type layer's `Ask::ArrayMap` yes with `Ask::Declared` yes at each name the receiver is read through (declared in a checked file or TypeScript's own library: not a declaration file, a `declare`, or JavaScript TypeScript does not check) (unknown: silent, since `<For>` over a custom collection renders nothing) (#171) |
| `prefer-for` | a `function` callback reads `arguments` (no fix) | the text contains `arguments` | the scopes: an unresolved `arguments` whose nearest non-arrow function is the callback (`origins::reads_arguments`) |
| `reactivity` | the props objects; a value read once | its own syntax over the initializer (`source`, `derived`), `Origins::primitive` | `solid_semantic::snapshots::Captures` (the props premise with its hidden keys; `Calls::changes` for a signal, `snapshots::Stores` for a store's path, `Timing::changes` for a memo; `Inline` for the fix; `Unproven` with the reason otherwise), kept by component |
| `reactivity` | code that runs after the body; a tracked computation | — (JSX only) | `Calls::runs` roles (S, with `Microtask`, `Observer`, handlers bound by name, `Inserted`), `snapshots::Settled` and `Timing` (the module's re-runs under the props premise, `After` with its anchor, `strict`, `detached`) |
| `reactivity`, `no-destructure` | where a binding is read (tracked JSX, marked static, whole or through) | a walk of each component's subtree | `solid_semantic::snapshots::Placements`, one walk of the module, by reference (`CheckCx::placements`) |
| `reactivity` | a value handed to a component that never reads it (#385 R2) | — | `CheckCx::never_read_by_receiver` (`cx/once_reads.rs`): one walk of the module (component tags' whole-identifier attributes; each function's plain first parameter, its reads by key where they may run: never in an `onMount` callback of `solid-js` under a resolving host), with `Calls::bound`, `CheckCx::renders_alone`, `CheckCx::prop_values` (every site seen), `PropConstancy::inert_method` (a method's `this`) |
| `reactivity` | a zero-argument call of a `const`/import is an accessor read | always the type layer (`Ask::Accessor` at the callee) | `Origins::accessor` first: anything imported from Solid (`createUniqueId`, `createSignal` destructured), a function, class or value of its own type is no accessor (nothing asked); an imported callee carries its import (`ImportedToken`) and `solid_project` settles it from the summaries (D8 `plain`); the type layer only for the rest |
| `reactivity` | `initial*`/`default*`/`static*` names, `props.children` | names | kept: eslint-plugin-solid's conventions |
| `reactivity` | a read after an `await` in an async computation | — | `Calls::primitive` (proven, the in-place first argument; the signal's `createSignal` call), `Calls::tracked`, `Calls::changes`, `Calls::uses` (the getter's and the setter's), `Calls::runs` (`Scheduled::Handler`), `Calls::canonical`, `Calls::escaped_sources` (`CheckCx::escaped`), the effects oracle (`CheckCx::effects`, its accepted step: no cap) and main's walk of the code before the `await` (256 nodes), mode reach (`CheckCx::reach`), the module's imports; the component's top-level statements (the signal's, then the computation's) and the statements' order (a top-level statement after one that awaits); #246: F1 (`CheckCx::executes`), M6 P1 and P2 (`CheckCx::template`, `CheckCx::survives`), `CheckCx::returned_root`, `CheckCx::may_reach_elements` (M2's `Delivery::reached`, F4) |
| `reactivity` | a write to a prop | — | `Calls::tracked` (`Props`: the parameter of a rendered component, never reassigned), `CheckCx::captures` (its props objects), `Calls::uses` (`UseKind::Member { write: true }`: the candidates, before any walk); the modes fact for a write that never runs (`CheckCx::reach`, asked of the writes found), then the dead-code fact (`CheckCx::dead`, both builds); TypeScript's rejection codes at the written member |
| `valid-use-server` | which exports a directive file registers and their values, method directives, directives the parser does not read, whether `@solidjs/web` exports a helper | — | the pass's facts (`server::facts`, `CheckCx::server_module`), its capture check (`CheckCx::server_captures`), `server::misplaced_directives` (`CheckCx::misplaced_directives`), the runtime link fact (`Ask::MissingExport`) |
<!-- rule-list:check-decisions end -->

**Facts the rules read, per rule** (all: component shapes for the component hook, server-only
code for where they report):

<!-- rule-list:check-facts begin: generated from docs/rules/listing/ by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists` -->
- `components-return-once`: components, server code, shadowing, the dead-code fact (`CheckCx::dead`, ruling M).
- `event-handlers`: the compiler's event rule and element paths (`solid_semantic::events`: `binding`, `attribute_path`, `Value`, the declared names, React spellings), origins (functions), the file's type scope (`TypeScope`, the coverage fact); types (`Ask::Any`) for a spread in a checked file.
- `jsx-no-script-url`: the render facts' writers, writes, emission and namespaces (planned on first use, after a cheap literal gate), the printed text (`print`), the constants' result leaves and known starts (`Values::each_leaf`, `Values::prefix`, `relies_on_builtins`), the call graph's JSX identity (`Calls::solid_jsx`), the coverage fact and types (`Ask::Rejected`, both forms; `Ask::Reported` from the attribute through the local `const`s a value is read from, `CheckCx::literal_const`, #244); for a prop a component forwards unchanged (#80 item 1), reported at the render site: `renders_alone`, `prop_written_by` (C1's `PropConstancy::writers`), `props_forwarded` (`cx/forwarded.rs`: every use of the parameter a JSX container's whole `props.key`), the site's value written in the element (a string attribute, a literal or a template of literals), types (`report_where_unreported` over the site's element; no generic or overloaded component).
- `no-accessor-as-prop`: imports, origins (accessors; functions held), syntax (a function written in place), summaries (kinds, `plain`), types for a binding neither knows.
- `no-boolean-enumerated-attribute`: the constants' attribute values, the mode facts (`reach`), the render facts' tree membership, emission, namespace and the attribute's (and `role`'s) writers per mode (planned on first use, for a candidate only), the printed text (`print`), the host's `hydratable`, `server_render`, `spell_checker` and `program` (the root scan: `ProgramScan`), the closed spreads' keys, the refs' bodies; types (`Ask::Rejected`, the gate) for each report.
- `no-browser-globals-in-server-function`: the pass's sites (`server_functions`), the host's attestations (`render_config`: `server_directive`, `server_installs_dom`), scoping, the effects oracle from the body's start (`effects`, `solid_semantic::effects`: one walk per site, kept, that stops at the first evaluation not proven pure), the mode facts (`reach`, for a branch and a candidate only), the coverage fact and types (`Ask::Rejected`, the gate form, in server code).
- `no-destructure`: components, imports, scoping, the JSX facts (tracked uses, marker), the dead-code fact (`CheckCx::dead`, ruling M).
- `no-innerhtml`: the dead-code fact (`CheckCx::dead`, ruling M), the text fact (`written`: the constants' leaves, closed data, the module-closed literals of ruling P (`module_closed`: a signal, a store, a local function; a forwarded prop through `props_forwarded`), with a reason when unknown), the constants' attribute values, the printed text (`print::markup_text`, `Writers::children_markup`), the render facts' content writers and fates (`Writers::of(Sink::Content)`, `kept`, `Fate::Final`; planned on first use, for a fix or conflict candidate only); types (`Ask::Rejected`, the gate and the non-gate form) for each report.
- `no-invalid-server-capture`: the pass's capture check (scoping, the configured directive).
- `no-module-scope-reactive-primitive`: the host's build (`loads`, `server_render`; the project's per-request render fact through `Ask::Rendered`), the call graph (`Calls::primitive`, `Calls::uses`, `Calls::runs`, `Calls::sites`), the mode facts (`reach`, for a candidate only), the constants (`value`), server code.
- `no-react-specific-props`: the render configuration's output mode (`CheckCx::render_config`); the coverage fact (`type_scope`) and types (`Ask::Rejected`, the gate form) for each report.
- `no-restated-default-options`: the call graph (`Calls::primitive`, `Calls::component`, built with the host's aliases), Solid 2.0.4's defaults and the options fact (`solid_semantic::defaults`, `defaults::restated`), the keys (`keys`), F4 (`intrinsics`, `Builtin::ObjectProto`), the `<Show>` lowering (`show_lowering`), the component props (`Render::component_props`, for a candidate prop only), the comments (`fix::remove_*`); types (`Ask::Rejected`) for each report.
- `no-single-arg-create-effect`: the call graph (`Calls::primitive` with its package, `Calls::runs`, built with the host's aliases), the host's build (`module_build`, `loads`; the project's build fact through `Ask::Loaded`), the mode facts (`reach`, for a candidate only), `executes` (the client build's for every report, `Needs::executes`; the server build's for a report that rests on it), the coverage fact (`report_unless_checked`; `Ask::Checked` when unknown), server code.
- `no-store-mutation-outside-setter`: the call graph (`Calls::tracked`, `primitive_calls`, `enclosing`, `sites`, `runs`, `get`), the host's resolver and build, the unresolved timer and global-object references, the coverage fact and `Ask::Rejected` (`report_where_accepted`), server code.
- `no-unused-signal`: the call graph (`calls`), imports, origins (holds), scoping, all through `signal_tuples`; the file's pragmas and the host's `checkJs` (`AnalysisOptions::checks_js`).
- `no-write-in-pure-computation`: the call graph (`calls`), imports, scoping, server code, the mode facts (`reach`), the host's build (`loads`).
- `prefer-for`: the JSX facts (dynamic, JSX, marker), static folding, origins (arrays), scoping (`arguments`, the index's references), shadowing; the literal lists, their rows and the call snapshots (`cx/rows.rs`: one walk of the module), the call graph's plain signals; types for a receiver the origins do not prove an array (reported only when it is one).
- `prefer-structured-class`: the render facts' writers and writes (planned on first use, after its other checks), the template's other parts proven to complete (fact M6, `CheckCx::template`: the completion list, the plain signals' getters, the value kinds the renderer takes; only under an attested DOM output), survival after creation (fact M6 P2, `CheckCx::survives`: every step after the template up to the entry proven to complete, the values returned on the way, every site of each function on the way, the module's effect halves), the evaluation fact (`reruns`: the call graph, closed data, the constants, origins, imports), the constants' result leaves and the printed text table (`solid_plan::effective::print`).
- `reactivity`: components, imports, origins (primitives, accessors), scoping, the JSX facts; summaries and types for an unknown callee; the dead-code fact (`CheckCx::dead`, ruling M), asked of a report only.
- `require-async-server-function`: the pass's sites (`server_functions`), scoping, the host (`solid_host`), the returned values' encoding (`solid_semantic::serializable`), the functions reading `arguments` (`reads_arguments`), F4 (`intrinsics`, for every report: no built-in prototype, `join`, or member named `toString`/`valueOf`/`toJSON` written).
- `valid-use-server`: the server-function pass's facts on a module-level directive file (`server_module`), its capture check (`server_captures`), the misplaced directive statements (`misplaced_directives`), the runtime link fact for `@solidjs/web`'s exports, the host's directive and whether it compiles (`host_compiles`), server code.
- `validate-jsx-nesting`: the JSX facts' pre-filter (`JsxFacts::may_restructure`), the template verdicts (`invalid_templates`, the render facts' plans laid out once per mode), the host's modes and `compiles`; for a refused template only, the call graph's `solid_jsx` and the mode facts (`reach`).
<!-- rule-list:check-facts end -->

**Executes** (research F1, `solid_semantic::executes`): a rule that declares
`Needs::executes(build)` reports nothing at a node not proven to run in that build (one private
push behind `CheckCx::report` and every `report_*`/`ask*` helper); the opt-outs
(`solid_check::EXECUTES_OPT_OUTS`) report code that may never run, each for its reason:

<!-- rule-list:check-executes begin: generated from the registry by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists` -->
| Rule | Executes |
| --- | --- |
| `solid/no-module-scope-reactive-primitive` | silent unless proven to run in the server build |
| `solid/no-single-arg-create-effect` | silent unless proven to run in the client build |
| `solid/no-store-mutation-outside-setter` | silent unless proven to run in the client build |
| `solid/no-write-in-pure-computation` | silent unless proven to run in the client build |
| `solid/prefer-structured-class` | silent unless proven to run in the client build |
| `solid/jsx-no-script-url` | opts out: the claim is the source's (#388): JSX that writes a `javascript:` URL into a URL sink is the defect wherever it is, run or not |
| `solid/reactivity` | opts out: a read that loses reactivity is wrong in the code as written; it misbehaves whenever the component runs, and the fix keeps code that never runs correct |
| `solid/components-return-once` | opts out: its claim is about the condition, not about the return running (an early return is conditional by definition): filtering would need a span of its own |
| `solid/no-browser-globals-in-server-function` | opts out: it reports in server functions, which executes does not accept as entries until server functions are |
<!-- rule-list:check-executes end -->

The dead-path harness (`tests/dead_paths.rs`) moves each statement a rule's tests report on
where it never runs (`if (false)`, after `return;`, after a throwing IIFE, an uncalled function,
a short-circuited operand, `<Show when={false}>`). A flagged rule must stay silent there (the
test fails otherwise); a test rule with its filter turned off shows the harness fails it. Every
other rule's count prints with `cargo test -p solid_check --test dead_paths -- --nocapture`:
what is left of this class of false report. As of fact F1 (reporting literals, mutants that
parse, mutants still reported; rules with no reporting literal left out; an opt-out may be
right to report, see its reason above):

| Rule | Literals | Mutants | Reported |
| --- | --- | --- | --- |
| `solid/components-return-once` | 766 | 4640 | 976 |
| `solid/event-handlers` | 62 | 187 | 181 |
| `solid/jsx-no-script-url` | 82 | 250 | 115 |
| `solid/no-browser-globals-in-server-function` | 27 | 242 | 0 |
| `solid/no-destructure` | 139 | 323 | 83 |
| `solid/no-innerhtml` | 982 | 3921 | 2532 |
| `solid/no-invalid-server-capture` | 18 | 155 | 60 |
| `solid/no-react-specific-props` | 6 | 18 | 18 |
| `solid/no-restated-default-options` | 2928 | 27649 | 27635 |
| `solid/no-single-arg-create-effect` | 1190 | 24586 | 3175 |
| `solid/no-store-mutation-outside-setter` | 347 | 4707 | 3537 |
| `solid/no-unassigned-vars` | 60 | 375 | 51 |
| `solid/no-unused-signal` | 1 | 3 | 0 |
| `solid/prefer-for` | 467 | 3816 | 1481 |
| `solid/reactivity` | 337 | 3790 | 2923 |
| `solid/removed-api` | 152 | 480 | 360 |
| `solid/require-async-server-function` | 10 | 27 | 27 |
| `solid/self-closing-comp` | 48 | 149 | 144 |
| `solid/style-prop` | 951 | 5908 | 3254 |
| `solid/valid-use-server` | 15 | 113 | 6 |

**With a type layer** (D12; the table above is the fast-facts behavior, what the compile's own
checks report): `solid/prefer-for` asks whether the `.map` is an array's, unless the value
origins already prove it, and is reported only on a yes (without a type layer, only the
receivers the origins prove); `solid/reactivity` also
reports a read made once of a callee (a `const`, an import, a member of one) proven one of
Solid's accessors (a custom primitive's, a library's, a memo passed as a prop), asked only when
neither the origins nor the summaries know it is none. `solid/no-accessor-as-prop`'s questions
are the project host's (`solid_project::rules`).

**Never duplicating TypeScript** (D12). A rule reports only what TypeScript accepts but is
wrong for Solid. `solid/no-accessor-as-prop` (the project host's, named and meant as
eslint-plugin-solid's) is scoped that way: in a file TypeScript checks (`.ts`, `.tsx`,
`.tsrx`; `.js`/`.jsx` a checking program holds, or under `// @ts-check`; not with
`// @ts-nocheck`; a file whose coverage the host cannot tell is read as checked) it looks only at attributes whose value TypeScript does not check, decided
from the attribute's name first:

| Attribute in a checked file | TypeScript | The rule |
| --- | --- | --- |
| `class`, `title`, `style`, `value`, any plain name; `aria-*` | typed: rejects `count` (TS2322), or rejects the name | silent, nothing asked |
| `data-*` | a hyphenated name: not checked (Solid's `data-${string}` index signature is not applied in JSX) | reported |
| `attr:title`, `bool:hidden` | rejected for any value (Solid's types declare no such name), and the compiler's error: removed in Solid 2 | silent: no read of the signal makes it compile |
| another hyphenated name (`stroke-width`, `my-attr`) | typed or not, depending on the element and the types | asks `Ask::AcceptsFunction` (the contextual type at the attribute): reported only when it is absent, `any`, `unknown` or holds a call signature; nothing without a type layer |

```tsx
const [count] = createSignal(0);
<div class={count} />          // TypeScript's error (TS2322): not reported
<div data-count={count} />     // reported, fix `count()`
<div attr:title={count} />     // the compiler's error (`solid/removed-attribute`; `solid/removed-api` in a check-only host): not reported
<svg stroke-width={count} />   // asked: typed `string | number`, so TypeScript's: not reported
<svg my-attr={count} />        // asked: undeclared, TypeScript accepts it: reported
```

<!-- no-unused-signal:begin -->
`solid/no-unused-signal` and TypeScript's TS6133 (a destructured binding nothing references,
unless its name starts with `_`: an error under `noUnusedLocals`, the editor's unused-binding
hint otherwise). A case whose reported half is such a binding is left to TypeScript wherever it
checks the file; the rule reads no `tsconfig.json` option:

| Case | TypeScript | The rule |
| --- | --- | --- |
| `const [count, setCount] = createSignal(0)`, `setCount` never referenced, `count` read | TS6133 on `setCount` | `.ts`/`.tsx`/`.tsrx`, `// @ts-check`: nothing; `// @ts-nocheck`: reported; JavaScript with no pragma: reported only where the host knows no checking program holds the file (the coverage fact, `TypeScope`: `solid_project`'s store, the Vite plugin's `checkJs`; a host that cannot tell counts as checking) |
| `const [count, setCount] = ...`, `count` never referenced, `setCount` called | TS6133 on `count` | the same |
| `const [, setCount] = createSignal(0)` and `setCount` never referenced | TS6133 on `setCount` | never reported, in any file (never read needs a referenced setter) |
| `const [count] = createSignal(0)` (no setter), `const [, setCount] = ...; setCount(1)` (no getter) | nothing to report | reported |
| `const [count, _setCount] = ...` | exempt (`_`) | reported |
| `count` read only by `setCount(count() + 1)` in a handler | a read | a read (the handler may run inside a computation: merge gate 3) |
| `count` read only by `setCount(count() + 1)` in the module body | a read | reported |
<!-- no-unused-signal:end -->

In a file TypeScript does not check (`.jsx` no checking program holds), every value attribute (not
namespaced) is looked at, as the facts decide (`<div class={count}>` reported). Not covered by design: a
plain-named attribute typed `any` (`inlist` in `@solidjs/web` 2.0.4's types), and a project
with no JSX types at all; covering them would mean asking about typed attributes.

## Adding a fact

The facts follow ARCHITECTURE.md D1 (rsvelte's `DocumentContext`, `docs/research/
rx-tooling-architecture.md` §0–1, with plain typed fields):

- **One file, one slot.** A fact is one file under `src/cx/` (an `impl CheckCx` block with its
  accessors, and its `Cells`: a `OnceCell` or a struct of them) and one line in `cx::Shared`. The
  slot is plain and typed: no `dyn Any`, no `TypeId` map, so a missing slot is a compile error.
- **Lazy, at most once.** The accessor fills the slot on first use, at most once per document per
  run; a rule that never asks costs nothing.
- **Read, never re-derive.** Every consumer (the rules, `solid_compile`'s passes and session, the
  hosts) reads the slot. A second `find` of the same fact elsewhere is a bug to fix, not a
  shortcut; where a host has no `CheckCx` yet, it gets the slot's value handed to it.
- **Side tables.** A fact's answers live in its own tables keyed by `NodeId`/`SymbolId`/
  `ReferenceId`, never in the tree.
- **Invisible caches.** A slot changes when work is done, never what is reported: diagnostics are
  the same whether it was filled once or on every ask.
- **The module doc** of the fact (in `solid_semantic`/`solid_plan`, and the `cx/` file's) states its
  confident core and every reason it answers `Unknown`; a question outside the core is `Unknown`
  with that reason, never a guess.
- **Linear, and gated.** An O(n) design. Every fact and rule PR passes the scaling gate
  (`crates/solid_scaling`, see its README): each shape of its catalog (n siblings, n-deep
  nesting, n references to one thing, one item of size n; every construct in every context: a
  few hundred shapes) under every workload (the compiler in each output mode, `solid-check`
  with every rule) at n, 2n and 4n, by work counted, never timed: each step at most 2.2× and the
  second growth at most 2.2× the first (linear 2, quadratic 4), or a pin in
  `crates/solid_scaling/pins/` (a known quadratic of main: it may not spread to another shape,
  its quadratic part may not grow, and a fix must drop it). Per pull request: LLVM's coverage
  counters over every crate we build (every loop iteration and call, nothing to instrument by
  hand) and the allocation count, on the whole catalog; callgrind's instruction counts on a
  cover of it (128 shapes), for what the counters cannot see (a closure-free scan in the
  standard library, `slice::contains`, `str::find`, or a raw copy: charge such a scan with
  `solid_kernel::work::add`, which the counters add up). The whole catalog by instructions
  weekly. Locally: `crates/solid_scaling/coverage/cargo run -p solid_scaling --release -- work`
  (`--filter <text>`, `--verbose` for the counts, `--report <md>` for the report); on Linux
  with valgrind, `cargo run -p solid_scaling --release -- instructions [--cover]`. A fact's own
  tests add the n/2n/4n check of its inputs with `tests/support/scaling.rs`'s `assert_linear`
  (the same rule, by `solid_kernel::work`'s hand counter, whose `enter_node` ticks stay for
  this: a crate using it lists `solid_kernel` with `count-work` among its dev-dependencies; a
  crate whose tests cannot depend on `solid_check` includes it by path, as `solid_semantic`'s
  `tests/calls.rs` and `tests/values.rs` do).
- **Stack-safe.** A walk that recurses on the tree reads the module only within
  `CheckCx::depth()` (a fact's accessor returns its `Unknown` with the reason `TooDeep`
  above it); the scaling gate's nesting shapes double as the crash-parity check
  (`crates/solid_scaling/tests/crash_parity.rs`): every rule on, and a rule reading the render
  facts, survives every module no rule survives, on 2 MB and 8 MB threads, through the project
  store and the compile (`check()` and `transform({ checks })`, which must report the same).
- **Runtime agreement.** A test checked in beside the fact (not in review scratch) runs the
  answers against Solid's runtime or the compiler's output.

## Markers

A rule's lines in a shared README (this one, `solid_semantic`'s, `solid_plan`'s) sit between
`<!-- <rule-id>:begin -->` and `<!-- <rule-id>:end -->`, with no space before `begin`/`end`, so
parallel rule branches touch disjoint hunks and a rule's text can be cut out whole. Code uses the
same pairs as `//` comments (`lib.rs`, `rules/mod.rs`; older ones still spell `: begin`).

## Invariants

- A check never mutates and never emits: it holds `&Module` and cannot name an emitter or a
  pass.
- A check reads only `NEEDS` (`solid_compile` asserts the JSX transform's needs hold them), so
  checks inside `transform` cost no extra analysis, and the output is the same with or without
  them (`solid-diff --checks`, `crates/solid_diff/tests/checks.rs`).
- Precision over coverage: a rule reports only what it can decide, and a fix only where the
  edit is known to compile and to remove the diagnostic.

## Tests

Per rule, `tests/<rule>.rs` (reported, not reported, each fix applied and checked again),
`tests/depth.rs` (the depth gate on both hosts and its reasons; the gated facts and every rule
over the kit's catalog, by work counted), `tests/types.rs` (the type questions with canned answers: where each rule asks, at which
token, that every answer unknown is the fast-facts result, what the facts settle without
asking (known arrays, Solid's imports, functions and values of their own type), the imported
tokens recorded, and `Pending::settle` against every combination of known and later answers),
`tests/no_boolean_enumerated_attribute.rs` (each tag and value form, the states that agree, the elements not built or not checked, the builds, the pragmas and TypeScript's answers, the plugin's cases, a linear walk), `tests/no_single_arg_create_effect.rs` (the callee forms, the builds and their reasons, the mode facts on the reviews' guards, the aliases, the pragmas and the coverage answers, eslint-plugin-solid's cases for that rule), `tests/event_handlers.rs` (also eslint-plugin-solid's `event-handlers` suite, each non-report with its reason, and the file's type scope), `tests/imports.rs` (each question per dialect, pragma and coverage, aliases, every fix's text, eslint-plugin-solid's `v2` suite), `tests/server_code.rs`, `tests/no_invalid_server_capture.rs` (with the plugin's suite), `tests/no_unassigned_vars.rs` (writes, refs per element kind and form and their fallbacks, which files are TypeScript's, CommonJS, padded comments before a JSDoc, ambient code, the scope walk at N = 3,072, and eslint-plugin-solid's cases for that rule), `tests/no_unused_signal.rs`
(with eslint-plugin-solid 0.20.1's two suites for the rule, ported in
`tests/support/eslint_no_unused_signal.rs`: every valid case silent, every invalid case reported
with the plugin's suggestion or listed as an intentional non-report; one test per review
finding; the facts in `solid_semantic`'s `tests/signal_tuples.rs`, the store's per-file `checkJs`
and cross-module behaviour in `solid_project`'s `tests/no_unused_signal.rs`), `tests/self_closing_comp.rs` (every option, the children the compiler drops, spreads, fixes applied and re-checked, and eslint-plugin-solid's cases for that rule with their options), and `tests/eslint_plugin_solid.rs` (eslint-plugin-solid's own suites for
the five shared rules, every valid case silent, every invalid one reported or listed as an
intentional non-report with its reason; the cases in `tests/support/eslint_cases.rs`):
`tests/fix.rs` (the removals on the reviews' layouts: rev-facts-pr28 B1/B3, sol-facts-pr28 #3,
sol-pr13; arguments; n/2n/4n per attribute and per statement; the compile-level property is
`solid_compile`'s `tests/removal.rs`): `cargo test -p solid_check`. Over every in-repo input and the corpus,
`crates/solid_diff/tests/checks.rs` (every diagnostic on the in-repo inputs reviewed in
`crates/solid_diff/checks.golden`; every fix compiles and removes one diagnostic; `transform`
prints the same with checks on), and `solid-diff --checks` (0 moved). The JavaScript surface:
`packages/compiler/__tests__/checks.test.js`.
