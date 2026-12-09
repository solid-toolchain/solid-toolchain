//! Executes (research F1): the reported code really runs, in one build.
//!
//! **Question.** Does the node at a span run at least once in a build (the client's or the
//! server's), as far as this module shows?
//!
//! **Answer.** [`Exec::Proven`] only when all three hold, [`Exec::Unknown`] with the first that
//! fails otherwise ([`Why`]):
//!
//! 1. **Invocation.** The function whose own code holds the node (the module, or the innermost
//!    function or class body: `Calls::enclosing`) is invoked at least once in the build, from
//!    an entry, along a chain of sites ([`Chains`]), each site proven to run (points 2 and 3,
//!    at the site) in the function holding it. The entries and the sites, and nothing else:
//!    - the module body (a build that loads the module runs it);
//!    - an exported component (component-shaped, `crate::components`; not `async`, not a
//!      generator, not in a derived class's constructor; held by a plain binding, never
//!      written, so an anonymous default export is not one), under the owner's lifetime premise:
//!      an importer renders it, after the module's own code completed, which is required
//!      (a module that may throw at load exports nothing anyone calls); its reads of the
//!      module's bindings are then initialized. An import cycle that calls it during the
//!      module's evaluation is the unseen caller's. Ruling L: an importer rendering it implies
//!      the module loaded, so the module's own steps that run only another module's code
//!      (reading an import, a member of its value, calling, constructing or tagging with it,
//!      calling what such a call returns, converting or destructuring such a value, directly or
//!      through a module `const` holding it:
//!      `Oracle::first_abrupt_loaded`, with `Oracle::foreign` naming the imports that are not
//!      Solid's) do not stop it. What the module evaluates itself, in its own order, is judged
//!      as ever: an argument's own steps (an object literal, a function literal created, a
//!      literal, a local read or call), and a visible local hazard in that order (`null.x`, a
//!      `throw` statement, a local helper that throws, a temporal dead zone, a global the build
//!      lacks) still stops it. Whatever another module does with what this module hands it is
//!      ruling L's too, not judged: a function literal it calls (`foreign(() => { throw … })`,
//!      or the result of a foreign call calling it), an object literal's getter, `toString` or
//!      `valueOf` it runs, a tagged template's substitution its tag converts, a missing export
//!      it calls. Where that throws, the module never loads and nothing renders the export: the
//!      `Proven` is vacuous, never observed false, like an export no importer imports. A module
//!      importing Solid through a barrel of its own is foreign the same way (the exemption of
//!      Solid's own packages is caution, not this premise's boundary). Premise gap: an import
//!      cycle reaching an import before its module initialized it. Ruling L+: where the
//!      caller proves that nothing can read the module's bindings once its body fails
//!      (`Oracle::sealed`: Vite attested, whose loaders rethrow a failed evaluation, not
//!      webpack 5's default; Solid's own renderer; no import cycle, the module importing
//!      only Solid's packages) and the dead-code fact proves no certain throw at its load in
//!      the asked build (D2, `Modes::load`: W7, the two agree), every top-level step counts
//!      as completed for the exported entries (components, and ruling E's functions): a
//!      global's read (`Promise`, `Intl`, `document`), a conversion, a call the list does not
//!      prove, a top-level `await` (fulfilled). Where one throws (or never settles), nothing
//!      can import the module: vacuous, as above (a module reading `document` at its top
//!      level never loads on the server). Not the module's own entry, whose code after such
//!      a step is judged as ever, and no claim of order (F1-S's flush, Mount's reads). The
//!      importer's
//!      `createComponent` relies on built-ins this module may replace: only where F4 vouches
//!      for them (`Completion::renders`);
//!    - only where the reader opts in ([`Entries::exported_functions`]), ruling E: an exported
//!      function that is not component-shaped, under the same conditions as an exported
//!      component, the component test aside (not `async`, not a generator, not in a derived
//!      class's constructor, held by a plain binding never written: no `export let` written,
//!      no anonymous default; the module loaded as above). The premise: some importer calls
//!      it at least once, synchronously, after the module's own code completed. It proves its
//!      own code is invoked, nothing of the context: the owner, a tracking or setter scope,
//!      whether it runs inside an effect's callback, `this`, its arguments (a parameter's
//!      member stays a hazard, `Read::Member`, as for any function), how often, when. So its
//!      chain is judged with that context unknown ([`Oracle::contextual`]): no call of a Solid
//!      primitive completes there (Solid 2.0.4 throws creating a memo, an effect, a projection
//!      or a root inside an effect's callback, `PRIMITIVE_IN_EFFECT_CALLBACK`, or under an
//!      owner forbidding children), in its own code or a local function it calls; and no site
//!      is followed out of it (a local component, a compute function): its own code only,
//!      and the timers' callbacks it registers (F1-Q) from there. Only a claim that holds in any
//!      context may opt in (the store rule's timer callbacks, which the event loop runs);
//!      fact F2 (`Calls::changes`, `Writes`) never does. A method of an exported object, a
//!      class member, a binding another module exports (`export { f } from`) is none.
//!      Premise gap, as for a component: an import cycle calling a hoisted `export function`
//!      during the module's evaluation, before the bindings it reads are initialized; the
//!      temporal dead zone then throws before the reported code runs, so the answer is
//!      vacuous there, never observed false;
//!    - a local component (a function a tag of this module renders, `Role::Render`, that does
//!      not escape, neither `async` nor a generator nor in a derived class's constructor) from
//!      a render site that runs: Solid 2.0.4's `createComponent` calls it at once, in both
//!      builds, where F4 vouches for the built-ins it relies on (`Completion::renders`:
//!      `Function.prototype.bind`, development's `Object.assign`); a cycle no entry reaches is
//!      never invoked;
//!    - a compute function written in place to a proven `createMemo(fn)`,
//!      `createEffect(fn, effect)` or `createRenderEffect(fn, effect)` (no options argument, no
//!      spread: a `lazy` memo runs when read), from a call that runs: both builds compute it at
//!      creation ([`computes_at_creation`]), where F4 vouches for the built-ins Solid's code
//!      for the call relies on (`Completion::premised`: the client entry's spread, a bound
//!      accessor, a scheduled flush);
//!    - fact F1-D, a direct call: a site [`Site::direct`] (`f(…)` of a plain binding holding
//!      the function, through plain aliases, or an IIFE; never `f?.()`, `new f()`, a tagged
//!      template, `f.call`, `f.apply` or `f.bind`) from a function a chain reached, where
//!      the site runs there: nothing before its call step may complete abruptly (its callee's
//!      read and its arguments included: a `let` or `const` in its temporal dead zone, a `var`
//!      before its declarator, an earlier call not proven to return), not in a loop, a `catch`,
//!      a destructuring pattern or where the renderer defers it, and the mode facts prove it
//!      runs (both builds' `isServer` reach included). Its callee is then called, whatever
//!      it does itself. The callee is neither `async` nor a generator (a generator's call runs
//!      none of its body, an `async` function's only up to its first `await`), nor in a
//!      derived class's constructor, nor component-shaped or rendered by a tag here: a
//!      component is invoked only as one (rendered by its tag, or by an importer), never by a
//!      direct call, whose body runs then without the owner and the props a render gives it.
//!      It runs in its caller's context (the owner, the tracking scope), as the caller's own
//!      code would, and each callee is entered once, by the first chain found: recursion
//!      ends there;
//!    - M14 W-a, a local component's children: a render site whose tag
//!      (`Completion::wakes`: no spread attribute, no `children` attribute) renders a local
//!      component that does not escape, every site of which is a tag (no direct call:
//!      `C({ children: 5 })` hands it anything), and one of whose reads of its props'
//!      `children` (`Completion::children_reads`: `p.children` of a plain first parameter
//!      never written, not `delete`'s operand; a pattern destructuring `children` first)
//!      runs on the chain through that very tag (points 2 and 3 in the component's code, with
//!      that tag's props: [`Wake::reads`]). Solid 2.0.4's `createComponent` hands the
//!      component the object literal the compiler wrote, in every build, so the read runs the
//!      `children` getter at once, which evaluates the children it holds directly: one
//!      element, fragment or dynamic expression that is not a condition, or the elements and
//!      fragments among several (a dynamic expression among several is behind `memo`, which
//!      may not call it; a function child is a value, never run by the read). A single
//!      condition child and a single static-marked one are left out, conservatively: both
//!      compilers keep them in the getter (a condition's test in a `memo` called in place),
//!      so the read would run them.
//!      Those children are then not deferred (`Completion::deferred_unless`; the mode facts'
//!      `Why::Component` there: [`runs`]); their steps are judged in the code holding the
//!      tag, every step before them included but a woken tag's own getters, which run when
//!      its component reads them (`AbruptSteps::before`, the holder's abrupt steps found
//!      once; the SSR build's hoisted reads still count). Tags wake to a fixed point: a tag
//!      among woken children may wake in turn. Each site rejected while it waits on a tag is
//!      examined again only once that tag wakes ([`Parked`], [`Wake`]), and each place the
//!      renderer defers is walked past once (`Excusal`): linear in the nesting;
//!    - M14 W-b, the same where the read is a child insert of a template of the component's
//!      own code (`<div>{props.children}</div>`: the expression container's whole value,
//!      [`Completion::hole`]), in the client build only, where the host attests the DOM's
//!      output (`Completion::dom`): the template's root is created where it is written (in the
//!      component's own code, the mode facts proving it runs, not where the renderer defers
//!      it, not in a loop, a `catch` or a pattern, nothing before it abrupt on the chain through
//!      the tag), and every other part of the template is proven to complete (fact M6, P1:
//!      `Oracle::template`, the insert excepted; on no chain, or on the chain that entered the
//!      component through that tag, each judged once per template, [`Wake`]). Solid 2.0.4's
//!      `insert` then reads the value in a render effect it computes at creation, in every
//!      client mode; a returned value is not needed (no Mount). The server build's `ssr()`
//!      holes are not claimed;
//!    - M14 K-Show, a `<Show>` that creates its memos at once: a tag `Completion::hops` records
//!      (solid-js 2.0.4's `Show`, proven, a plain tag name; its only `when` a truthy literal
//!      both compilers pass as it is, at most a boolean `keyed`, nothing else: no spread, no
//!      `fallback`, no `children` attribute), in a function reached on a chain where Solid may
//!      create a memo ([`Chains::creates`]: never ruling E's, never a callback a reader
//!      vouches for) and where F4 vouches for `createComponent` and `createMemo`. `Show`
//!      reads its children in its last memo at its creation, in every build, development and
//!      production, client, hydration and server; lowered (`lowerShow`, production), it is
//!      `when ? children : void 0` in place. Its tag is woken as a W-a tag is: the children its
//!      getter evaluates directly are not deferred, each judged where it is (its site's steps,
//!      reach, loops, every place holding it). Where `lowerShow` may rewrite it, the mode
//!      facts give its region their data reason (a build may fold the ternary), which
//!      [`runs`] admits for a woken K-Show tag only where nothing but JSX stands between the
//!      tag and the node (no expression container among woken children: a condition there
//!      would rank equal and stay hidden). Its only child an arrow whose first parameter is
//!      neither defaulted nor a rest (`length` not 0) and whose body is an element or a
//!      fragment: `Show` calls it once, at its tag's end (the tag's own site judged up to
//!      it), in the holder's context;
//!
//!    - M14 K-Dynamic, `<Dynamic component={C}>` (`@solidjs/web`'s, a plain tag name; no
//!      spread, one `component`, a bare identifier): `C` a module's plain function (not
//!      async, not a generator, not a method) bound once (never by a `var`, which reads
//!      `undefined` before its declarator), never reassigned, not exported,
//!      every resolved reference to it a tag name or such a `component` value, and no
//!      unresolved reference sharing its name: nothing but Solid reads `C.then` or its
//!      component binding, which the module never sets, so `Dynamic`'s memo calls `C` at
//!      creation on the client (the server calls it directly). A hop as K-Show's, judged the
//!      same way (its tag's site, [`Chains::creates`], F4 vouching for `createMemo` and for
//!      `Object`, `Function` and `Proxy` lookups);
//!
//!    - fact F1-S, in the client build only, under the owner's premise that the first flush
//!      happens (the app is rendered and the microtask queue drains; what other modules and
//!      the importer queue does not halt it): an effect's apply half, and an `onSettled`
//!      callback ([`Entry::Settled`]).
//!      - The apply half written in place to a proven `createEffect(fn, apply)` or
//!        `createRenderEffect(fn, apply)` whose compute function (in place) a chain reached
//!        (as above: no options argument, no spread, the built-ins vouched for), where that
//!        compute function returns normally whatever path it takes (`Oracle::returns_on`:
//!        Solid 2.0.4 runs no apply half after a compute that threw, only its error arm) with
//!        a value never pending (`Completion::settles`: `undefined`, a primitive or a function
//!        literal; an object may be a thenable or an async iterable, whose apply half waits for
//!        it, or never runs). A render effect's runs at once, at its creation (`runEffect(node,
//!        0)`); a user effect's is queued for the first flush. The server build never runs a
//!        user effect's (`createEffect` passes none), and this fact never claims a render
//!        effect's there.
//!      - The callback of an `onSettled(fn)` the completion list proves completes (`fn` a
//!        function literal in place, the only argument: M14 P3), from a site that runs: run at
//!        the first flush, through the owner's tracked effect or, unowned, a queued job. The
//!        server build never calls it.
//!      - The flush's premise along the chain (`Chains::flushes`), for a user effect's apply
//!        half and an `onSettled` callback: the chain that reached the function holding the
//!        call starts at the module or an exported component (never ruling E's) and goes on by
//!        direct calls only (an owner made by a compute function, a local component or a root
//!        may be disposed of, re-run or never rendered before the flush); and that entry's
//!        code completes normally whatever path it takes (an exported component's whole body,
//!        the module once loaded, or the whole module) in the flush mode
//!        (`Oracle::flushing`): one throw in an effect callback halts Solid 2.0.4's runtime,
//!        so every apply half, compute half and `onSettled` callback it queues, at any depth,
//!        must be proven to complete too, with `undefined` or a function (development throws
//!        on any other cleanup), and creating no primitive (development throws in an effect
//!        callback). A throw after the registration leaves an `Errored` boundary to dispose of
//!        the owner before the flush; a component rendered in the entry's code is a step the
//!        list proves only with its body, in the flush mode too (M6 P3a: a props-blind
//!        component, never in an effect callback's context), so that rules out a sibling's
//!        throw too.
//!
//!      Out of such a callback only direct calls are followed, and its chain is judged in an
//!      effect callback's context ([`Oracle::contextual`]: no primitive completes there).
//!      Premise gaps: an importer rendering the component in a transition, or behind a
//!      `Loading` boundary whose fallback never reveals, or disposing of it before the flush;
//!      another export of the module the importer renders first, whose queued code throws;
//!
//!    - only where the reader opts in ([`Entries::mount`]), ruling Mount and the consumed
//!      fact ([`Consume`]): an exported component's `return` (or arrow expression body) that
//!      runs on its entry's chain with its argument completed (nothing before it, nothing in
//!      it, may complete abruptly) hands the importer a value it reads at least once, the way
//!      Solid 2.0.4's `insert` and `resolveSSRNode` do (`flatten`: a function of `length` 0
//!      called until a value that is not one, an array read element by element, in order). Of
//!      that value ([`Completion::returned`]'s parts), a function literal with no formal
//!      parameter, neither `async` nor a generator, is called (its function entered from the
//!      holder at the literal), its own value read the same way when it completes a `return`
//!      so. A `finally` may replace the return or throw, so returns within a try with a
//!      finalizer are refused. A part is read only if every part before it is read without
//!      a throw. A native element and a literal read nothing. Any other part may throw and
//!      end the read.
//!      Nothing of the context (the owner, tracking, when, how often): no K-Show hop from
//!      there ([`Chains::creates`]), and every answer resting on it is tagged
//!      ([`Executes::mounted`]). Never in the shared answer: no rule takes it yet, and fact
//!      F2, the dead facts and no-module-scope-reactive-primitive never do;
//!      M14 K-For: a `<For>` tag in such a value ([`Completion::returned`]'s
//!      `Part::Rows`, `Items::rows` in `effects`: solid-js 2.0.4's, a never-empty `each`
//!      array literal, a function or arrow callback in place) creates its rows when read
//!      (the fresh client; the hydrating client and the server at the tag already): its
//!      callback is entered from the holder at the tag, its container excused, each row's
//!      value read the same way. Its tag is a step that completes in every build (a memo
//!      catches what a row throws where rows run at the tag). In the first-flush mode the
//!      step may throw because the renderer can read the list then;
//!      M14 K-Provider: a tag `<C value={v}>…</C>` of a closed context of the module's in
//!      such a value (`Part::Provider`, `Items::provider_tag` in `effects`: `C` a module
//!      `const`, not exported, initialized with `createContext(…)` of `solid-js`, every
//!      reference a tag name or a `useContext` argument; no spread, no prop but `value`), not
//!      in a K-For row: the read calls the memo the provider returned, which evaluates the
//!      children getter under the provider's owner, its context set (client, hydration and
//!      server alike): the tag is woken as a W-a tag is, and the children's value read the
//!      same way where no step among them may complete abruptly. Its tag completes in every
//!      build (the shared answer: two lazy memos), its children never run without the read;
//!
//!    - fact F1-Q, in the client build only: a timer's or a microtask's callback ([`Entry::Timer`]), entered from the event loop.
//!      Its registration is one F1-T proves returns (`Completion::registrations`: the global
//!      `setTimeout` or `setInterval` given the callback and at most a number literal delay
//!      of at most 2^31 - 1 ms, then any arguments; `queueMicrotask(callback)`;
//!      `Promise.resolve().then(callback)`; the callback a function or arrow literal, or a
//!      function of the module a plain binding holds; F4 answers `intact(Timer)`: no timer,
//!      canceller or `Promise` of the module's, none written or held, no canceller named
//!      anywhere, no timer given a string), in a function a chain reached, where its call
//!      runs and returns there: nothing up to and including its own step may complete
//!      abruptly, not in a loop, a `catch`, a destructuring pattern or where the renderer
//!      defers it, and the mode facts prove it runs. The callback is neither `async` nor a
//!      generator, nor in a derived class's constructor. And the caller vouches that the event
//!      loop gets to it (`Completion::vouch_event_loop`, per registration): the code that may
//!      run between the registration and its callback ends (fact Starvation's window,
//!      `Starvation::starving`, #329: no loop it does not prove ends, no cycle, no flush
//!      re-run, no host loop there; starving code outside it, a function never run, a user's
//!      listener the module never dispatches, another timer's own code after its write,
//!      silences nothing; a microtask's window is judged as a timer's registered at the same
//!      call. That window includes the rest of the registering task and earlier jobs in the
//!      microtask queue. Jobs enqueued after the registration can also delay the timer), and
//!      nothing the module shows may cancel it where F4 leaves the value to the premise
//!      (`crate::cancellers::reaches_canceller`: a computed member read whose key it does not
//!      spell, on anything but a store's proxy; a computed key of an object or a pattern;
//!      `Reflect`; the global `close`; the enumerators `values`, `entries`,
//!      `getOwnPropertyDescriptor(s)`).
//!      The callback then runs at least once (a `setInterval`'s too), after the module's code
//!      and the registering task end, with no owner and no listener, outside any setter's
//!      write scope or batch: the context the module's own code has, so it is judged as the
//!      module's (not [`Oracle::contextual`]), and what it reaches is followed as from the
//!      module. Its chain goes through the registration (`via` its call): a binding declared
//!      after it is judged in its temporal dead zone, and F1-S's flush premise
//!      (`Chains::flushes`) never holds through it. A callback a chain reached first keeps that
//!      chain's entry: a reader that needs the event loop's context asks the entry. The server
//!      build is left out (F1-T: workerd throws on a timer set at global scope).
//!      `requestAnimationFrame` (a worker lacks it) and `requestIdleCallback` (Safari lacks
//!      it) are none. Premises, the store rule's (#274): the host's timers are native and run
//!      their callbacks where the module does not replace or cancel them (another module may);
//!      the page stays loaded until they fire (a navigation the module spells may unload it
//!      first, or not, depending on the network; a modal dialog the user answers); another
//!      module's code ends (an endless loop, a microtask chain it runs is its own). A
//!      registration has no site in the call graph ([`Site`]), so [`Executes::find_with`]'s
//!      `also` never sees one.
//!
//!    Not a call of any other kind, a callback of any other kind (an event handler, a timer
//!    F1-Q does not enter, an array method, `createRoot`), a function stored or passed:
//!    `Unknown`.
//! 2. **Reach and place.** The node is not in code TypeScript erases (`Completion::erased`:
//!    `declare` code, an ambient module or `declare global`, a body-less function's
//!    parameters, a `declare` or `abstract` field, an interface; #331), nor is any site of a
//!    chain. The mode facts prove the node runs whenever its function's body runs
//!    to it (`Run::Runs`), it is not where the renderer defers it (a component's props or
//!    children, a native element's expression container: `Completion::deferred`; but the
//!    children a woken tag runs, W-a above, and fact M6's piece P4 below), and not in
//!    a loop or a `catch` clause of its own function (`Completion::looped`: zero runs; a loop
//!    entered at once looks only past its first iteration, and the mode facts' `Why::Iterates`
//!    counts as running there), and not
//!    in a destructuring pattern (`Completion::reordered`: it runs after the value it
//!    destructures, written after it). A pattern a declarator with an initializer binds, or a
//!    parameter's, asked at exactly its span, is asked where its own step runs
//!    (`Completion::anchor`): once the initializer (the parameter's default, the parameters
//!    before it) is evaluated, so `function C({ label })` runs whenever `C` is invoked.
//!
//!    The node is the span without the parentheses enclosing all of it ([`unwrapped`]: the
//!    parser keeps none, so a `(` lies outside the operand's interval in the mode facts).
//! 3. **Completion.** Everything its function evaluates before it, from the body's entry,
//!    completes normally ([`crate::effects::Oracle::completes`] on the chain that reached the
//!    function), the node's own operands included: only its own step is not judged (a step
//!    counts when it ends before the node, or ends with it and starts inside it:
//!    [`crate::effects::before`]). Outside the getters the compiler wraps a local component's
//!    props and children in (`Completion::getter`), their steps are not judged: they run when
//!    the component reads them, never before its body starts, and the tag's own step comes
//!    before anything after it. Inside one, every step before the node is.
//!
//! **Insert containers** (fact M6, piece P4, client build only: `Chains::inserted`). A node,
//! or a site, whose one deferred place is a child expression container X of a native template
//! T (`Completion::insert`: X in no component's props or children and in no other expression
//! container; its expression not dynamic, so both client compilers, `@solidjs/babel-plugin`
//! 2.0.3 and this one, pass it to `insert` as it is, evaluated where X is in T's code), under
//! a host attesting the DOM output, runs there when T is in its function's own code, on a
//! chain where Solid may create a primitive (`Chains::creates`: an earlier insert creates a
//! render effect, which development forbids in an effect callback), and nothing before it
//! may complete abruptly: the steps before T (outside local components' getters), what T
//! runs before X (`Oracle::insert_limit`: every eager part of the elements before X, as a set,
//! every earlier insert with its value's kind, every step of T in no part; T's dynamic
//! attributes only where the host attests the effect wrapper, which computes them after
//! every insert; an attribute with a comment, a non-dynamic one and an `on…` one are eager;
//! a template P1 declines whatever its steps is not proven), and X's own steps before it
//! (`AbruptSteps::inside`). The client half of `{!isServer ? <C /> : null}` runs `C` so.
//! This only grants `Proven` (under `<Errored>` an effect part still computes after a
//! throwing insert: nothing here says what does not run). Never the server build, a dynamic
//! container (`{cond() && <C />}`), an accessor that is a function literal
//! (`{() => <C />}`: no call F1 sees), a template inside another container or a
//! component's children. Runtime twins: `solid_equiv`'s `inserts`.
//!
//! **Creation** ([`Executes::created`]): a function is created where the expression that
//! creates it, or its declaration, is written: points 1–3 at that place in the code holding it.
//! [`Executes::of`] at a function's own span is about its invocation, not its creation.
//!
//! **Cost.** Once per build and module, lazily: one pass over the module's sites from the
//! entries, each function entered once (by the first chain found, a stack of sites in their
//! order), its own steps scanned once. A question is then a binary search
//! (`Calls::enclosing`), the mode facts at the span, and two binary searches.

use oxc_span::Span;
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::{OnceCell, RefCell};

use crate::calls::{
    Calls, Escape, FnId, FunctionKind, PrimitiveCall, Rendered, Role, Site, SiteKind,
    SolidPrimitive,
};
use crate::effects::{
    AbruptSteps, Ask, Blame, Builds, Completion, Deferral, Excusal, Hop, Oracle, Part,
    Registration, Returned, Runs, Stops, before,
};
use crate::modes::{Run, Why as Mode};

/// Whether a node runs ([module documentation](self)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exec {
    Proven,
    Unknown(Why),
}

/// Why [`Exec::Unknown`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The module's call graph is opaque (`eval`, `with`, a classic script, too deep).
    Opaque,
    /// The function holding it is not proven invoked from an entry.
    Invoked(FnId),
    /// The mode facts do not prove it runs where its function runs.
    Reach(Run),
    /// The renderer defers it.
    Deferred,
    /// In a loop or a `catch` clause of its own function.
    Looped,
    /// In a destructuring pattern: it runs after the value, written after it
    /// (`Completion::reordered`).
    Reordered,
    /// What its function evaluates before it may complete abruptly: the first such step.
    Abrupt(Runs),
    /// The span starts with a `(` whose match is not provably its last character
    /// ([`unwrapped`]).
    Parenthesized,
    /// In code TypeScript erases (`Completion::erased`: `declare` code, an ambient module, an
    /// overload's parameters, an interface; #331).
    Erased,
}

/// `span` without the parentheses that enclose all of it, and the whitespace and comments
/// inside them: the operand the facts recorded (the parser keeps no parentheses: a
/// parenthesized operand's node, and its interval in the mode facts, starts after the `(`, so
/// the `(` itself would read the reach around a short-circuited operand). TypeScript's
/// wrappers (`as`, `satisfies`, `!`, `<T>`) need nothing: each is a node, the operand's
/// own. `None` where the span starts with a `(` this scan cannot match (a string or a regular
/// expression it misreads): the answer is then not decided. `source` is the module's text.
pub fn unwrapped(source: &str, span: Span) -> Option<Span> {
    let bytes = source.as_bytes();
    let (mut start, mut end) = (span.start as usize, (span.end as usize).min(bytes.len()));
    loop {
        (start, end) = trimmed(source, start, end);
        if start >= end || bytes[start] != b'(' {
            return Some(Span::new(start as u32, end as u32));
        }
        match closing(source, start, end)? {
            close if close + 1 == end => {
                start += 1;
                end -= 1;
            }
            // The `(` closes earlier (`(a)(b)`, an arrow's parameters): a node of its own.
            _ => return Some(Span::new(start as u32, end as u32)),
        }
    }
}

/// `start..end` without leading and trailing whitespace and comments.
fn trimmed(source: &str, mut start: usize, mut end: usize) -> (usize, usize) {
    loop {
        let text = &source[start..end];
        let trimmed = text.trim_start();
        start += text.len() - trimmed.len();
        if source[start..end].starts_with("/*") {
            match source[start + 2..end].find("*/") {
                Some(at) => start += 2 + at + 2,
                None => break,
            }
        } else if source[start..end].starts_with("//") {
            match source[start..end].find('\n') {
                Some(at) => start += at + 1,
                None => break,
            }
        } else {
            break;
        }
    }
    let text = &source[start..end];
    end -= text.len() - text.trim_end().len();
    (start, end)
}

/// The offset of the `)` matching the `(` at `open`, before `end`; `None` where it is not
/// found or the scan meets what it does not read (a regular expression, an unclosed string).
fn closing(source: &str, open: usize, end: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut index = open;
    while index < end {
        match bytes[index] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            quote @ (b'"' | b'\'' | b'`') => {
                index += 1;
                while index < end && bytes[index] != quote {
                    if bytes[index] == b'\\' {
                        index += 1;
                    }
                    index += 1;
                }
                if index >= end {
                    return None;
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index = source[index + 2..end]
                    .find("*/")
                    .map(|at| index + 2 + at + 1)?;
            }
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                index = source[index..end].find('\n').map(|at| index + at)?;
            }
            // A division or a regular expression: not read.
            b'/' => return None,
            _ => {}
        }
        index += 1;
    }
    None
}

/// The functions a build is proven to run along chains of sites from some entries, each with
/// the chain it was reached by and the first step of its own code that may complete abruptly
/// there (`Oracle::first_abrupt`). One pass: [`Chains::enter`] the entries, then
/// [`Chains::spread`].
pub struct Chains {
    reached: Vec<bool>,
    via: Vec<Option<(FnId, u32)>>,
    first: Vec<Option<Runs>>,
    /// The first outside the getters of local components' props and children
    /// (`Oracle::first_abrupt_eager`).
    eager: Vec<Option<Runs>>,
    /// Entered and not yet spread from, in order.
    pending: Vec<FnId>,
    /// Every function entered, in order ([`Chains::enter_timers`]' worklist).
    order: Vec<FnId>,
    /// The entry each reached function's chain starts from.
    entry: Vec<Option<Entry>>,
    /// Every function entered, in order (W-a: [`Wake`] reads the ones it waits on).
    entered: Vec<FnId>,
    /// W-a: by reached function, its steps that may complete abruptly on its chain, found on
    /// the first question about a tag in a getter there ([`Chains::site_runs`]).
    steps: Vec<OnceCell<AbruptSteps>>,
    /// K-Show: by reached function, whether Solid 2.0.4 may create a memo where its chain runs
    /// it ([`Chains::creates`]).
    creates: Vec<bool>,
    /// Fact M6, piece P4: by template, the position up to which its insert containers run
    /// (`Oracle::insert_limit`, on the chain that reached its function), found on the first
    /// question about one of them ([`Chains::inserted`]).
    limits: std::cell::RefCell<FxHashMap<usize, u32>>,
    /// Ruling Mount: by reached function, whether its chain goes through a read Mount grants
    /// ([`Executes::mounted`]).
    mounted: Vec<bool>,
    /// M14 K-Provider: the children of the provider tags a Mount read woke, by their holders
    /// ([`Executes::mounted`]): what runs there rests on the read.
    mount_regions: Vec<(FnId, Span)>,
}

/// The kind of entry a chain of [`Chains`] starts from ([module documentation](self), point 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// The module body, and what its own code reaches.
    Module,
    /// An exported component, under the owner's lifetime premise.
    ExportedComponent,
    /// An exported function that is not component-shaped, under ruling E: only where the
    /// reader opts in ([`Entries::exported_functions`]).
    ExportedFunction,
    /// Fact F1-S: an effect's apply half or an `onSettled` callback, which Solid runs as an
    /// effect callback (its context: no primitive completes there, [`Oracle::contextual`]).
    /// Only direct calls are followed out of it.
    Settled,
    /// Fact F1-Q: a timer's or a microtask's callback, entered from the event loop once the
    /// module's code and the task registering it end: it runs with no owner and no listener,
    /// outside any setter's write scope or batch (they are synchronous), the context the
    /// module's own code has. What it reaches is followed as from the module.
    Timer,
    /// A root's callback ([`Entries::roots`]): `createRoot(fn)`'s function, or the callback
    /// written in place as `render(fn, el)`'s first argument (of `@solidjs/web`,
    /// [`Completion::roots`]), entered from its call where that call runs, under the owner's
    /// premise that the app renders (`render`'s element exists: development throws before
    /// calling `fn` otherwise; a reader resting a claim on it has the project host prove the
    /// mount, as `Ask::Owned` does). Solid 2.0.4 runs `fn` under a fresh root (`createRoot`),
    /// synchronously. `hydrate` is none: it reads `globalThis._$HY` first, which only a server
    /// render's hydration script defines (R5-B5). What it reaches is followed as from the
    /// module.
    Root,
}

/// A premise a reader rests a claim on beyond what this module shows, named so that each
/// claim resting on it says so. Each is read only by the readers its documentation names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Premise {
    /// Ruling RC (rendered context): an exported component ([`Entry::ExportedComponent`]'s
    /// conditions, entered by [`Chains::enter_exported`]) is set up by Solid 2.0.4's
    /// `createComponent`, whatever renders it (a tag, `<Dynamic>`, `lazy`, a router,
    /// `render()`): its development build runs the setup under a fresh transparent root that
    /// allows children (`observedComponent`'s `createRoot(…, { transparent: true })`), not
    /// while an owner is disposed, not inside a ref callback, never as a plain ownerless call.
    /// Of the context, nothing else: when, how often, under which parent. Read only by
    /// no-write-in-pure-computation (a write in the component's own setup, or in a compute
    /// function that setup creates in place); never fact F2, a dead fact or a value fold.
    /// Residual: an importer calling the component as a plain function with no owner, or
    /// rendering it while a cleanup runs.
    RenderedContext,
}

/// The entries beyond the default ones a reader opts in to ([`Executes::find_with`]).
/// Each is a premise only some claims may rest on: the reader that opts in answers for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entries {
    /// Ruling E: some importer calls each exported function that is not component-shaped at
    /// least once, synchronously, after the module's own code completed. Only that the
    /// function's own code is invoked: never the context it runs in (the owner, a tracking or
    /// setter scope, `this`, its arguments, how often, when). A reader may opt in only for a
    /// claim that holds whatever that context is: the store rule's writes in a timer's
    /// callback the function registers, which the event loop runs. Never a signal's change
    /// (`Calls::changes`, fact F2: `Writes` asks the shared executes, which never opts in).
    pub exported_functions: bool,
    /// Ruling Mount: an importer that renders an exported component reads the value of each
    /// `return` it completes at least once, the way Solid's `insert` does (every function of
    /// `length` 0 called until a value that is not one, every array element by element).
    /// Nothing about when, how often, under which owner or tracking scope, nor whether the DOM
    /// is ever committed: what the read runs ([`Executes::mounted`]) is proven invoked, nothing
    /// of its context. A reader may opt in only for a report anchored on the node the read
    /// reaches and true in any calling context (no-single-arg-create-effect,
    /// prefer-structured-class's own anchor, the store rule's render-path writes). Never fact
    /// F2 (`Calls::changes`, `Writes`: an importer that drops the value runs the component's
    /// body and never the write), no dead fact (D0–D4, M2: a returned value is never "never
    /// mounted"), nor no-module-scope-reactive-primitive.
    pub mount: bool,
    /// [`Entry::Root`]: a root's callback is entered where its call runs, the app rendering
    /// as the owner's lifetime premise has it. Only for a reader whose claim holds under a
    /// root's owner (no-write-in-pure-computation's component setup); never fact F2, a dead
    /// fact or a value fold.
    pub roots: bool,
}

impl Chains {
    pub fn new(calls: &Calls) -> Self {
        let count = calls.functions().len();
        Chains {
            reached: vec![false; count],
            via: vec![None; count],
            first: vec![None; count],
            eager: vec![None; count],
            pending: Vec::new(),
            order: Vec::new(),
            entry: vec![None; count],
            entered: Vec::new(),
            steps: (0..count).map(|_| OnceCell::new()).collect(),
            creates: vec![false; count],
            limits: Default::default(),
            mounted: vec![false; count],
            mount_regions: Vec::new(),
        }
    }

    /// Enters `function`, reached through `via` (the function running it and the site's
    /// start; `None` for the module): its first abrupt step on that chain is found now.
    pub fn enter(
        &mut self,
        function: FnId,
        via: Option<(FnId, u32)>,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
    ) {
        // A chain's entry is its first function's.
        let entry = match via {
            Some((from, _)) => self.entry[from.index()].unwrap_or(Entry::Module),
            None => Entry::Module,
        };
        self.enter_as(function, via, entry, completion, oracle, ask);
    }

    /// [`Chains::enter`], the chain starting from `entry`. Ruling E's chains are judged with
    /// the caller's context unknown ([`Oracle::contextual`]: no Solid primitive completes).
    fn enter_as(
        &mut self,
        function: FnId,
        via: Option<(FnId, u32)>,
        entry: Entry,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
    ) {
        self.reached[function.index()] = true;
        self.entered.push(function);
        self.via[function.index()] = via;
        // Ruling Mount's tag: what a chain through a Mount read reaches rests on it too.
        self.mounted[function.index()] = via
            .is_some_and(|(from, at)| self.mounted[from.index()] || self.in_mount_region(from, at));
        self.entry[function.index()] = Some(entry);
        // The module body and an exported component an importer renders (its entry's hop);
        // a site's callee only where its site says so (`Chains::spread_woken`, K-Show's hops).
        self.creates[function.index()] = matches!(
            (via, entry),
            (None, Entry::Module) | (Some((FnId::MODULE, u32::MAX)), Entry::ExportedComponent)
        );
        let contextual = Oracle {
            contextual: true,
            ..*oracle
        };
        // Every kind decides here (no wildcard): only the module, an exported component and
        // a timer's callback (F1-Q: the context the module's own code has) run in the plain
        // mode, so `Completion::owned`, which takes a chain reaching the module past its end
        // as an importer's render, is asked only on an exported component's (M14 P1; a
        // timer's chain starts at its registration, no Solid site, so no owner hop is met and
        // `owned` refuses it); the others are contextual, where no primitive completes.
        let oracle = match entry {
            Entry::Module | Entry::ExportedComponent | Entry::Timer | Entry::Root => oracle,
            Entry::ExportedFunction | Entry::Settled => &contextual,
        };
        let (first, eager) = {
            let chain = |function: FnId| self.via[function.index()];
            let first = oracle.first_abrupt(completion, function, Some(&chain), ask);
            let eager = match &first {
                Some(runs) if completion.getter(runs.span) => {
                    oracle.first_abrupt_eager(completion, function, Some(&chain), ask)
                }
                other => other.clone(),
            };
            (first, eager)
        };
        self.first[function.index()] = first;
        self.eager[function.index()] = eager;
        self.pending.push(function);
        self.order.push(function);
    }

    /// Follows every site `accept` admits from the entered functions, depth first (a stack, in
    /// the sites' order): a site runs when nothing before its end in its function may complete
    /// abruptly, it is not in a loop or a `catch` there, and the mode facts prove it runs
    /// (`Run::Runs`); never into a generator (a call runs none of its body). Each function is
    /// entered once, by the first chain found.
    pub fn spread(
        &mut self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        accept: &dyn Fn(&Site) -> bool,
    ) {
        let excusal = completion.excusal();
        let deferral = Woken {
            woken: &|_| false,
            excusal: &excusal,
        };
        self.spread_woken(calls, completion, oracle, ask, accept, &deferral, None);
    }

    /// [`Chains::spread`], where the children `woken` admits run when their tag's component
    /// reads them (W-a, [`Completion::deferred_unless`]). With `parked`, a function followed
    /// again examines only its sites a scan rejected while a tag they wait on slept, and that
    /// tag woke since ([`Parked`]): no other site's answer changed.
    #[allow(clippy::too_many_arguments)]
    fn spread_woken(
        &mut self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        accept: &dyn Fn(&Site) -> bool,
        woken: &Woken<'_>,
        mut parked: Option<&mut Parked>,
    ) {
        let mut stack = std::mem::take(&mut self.pending);
        while let Some(function) = stack.pop() {
            solid_kernel::work::tick();
            // Nothing is followed out of ruling E's chains: whether a site there runs, and what
            // it runs, may depend on the importer's context (a memo's compute function is never
            // run where its creation throws, inside an effect's callback).
            if self.entry[function.index()] == Some(Entry::ExportedFunction) {
                continue;
            }
            // Out of an effect callback, only a direct call: a primitive's creation throws
            // there before its compute function runs, and a component is rendered by no tag
            // there that this fact follows.
            let settled = self.entry[function.index()] == Some(Entry::Settled);
            let again = match parked.as_deref_mut() {
                Some(parked) if parked.scanned[function.index()] => {
                    let mut ready = parked.ready.remove(&function).unwrap_or_default();
                    ready.sort_unstable();
                    ready.dedup();
                    Some(ready)
                }
                Some(parked) => {
                    parked.scanned[function.index()] = true;
                    None
                }
                None => None,
            };
            let count = calls.sites_from_len(function);
            let indices: &mut dyn Iterator<Item = usize> = match &again {
                Some(ready) => &mut ready.iter().copied(),
                None => &mut (0..count),
            };
            for index in indices {
                solid_kernel::work::tick();
                let site = calls.site_from(function, index);
                let to = site.to;
                // A site in erased code (#331) invokes nothing; out of an effect callback,
                // only a direct call.
                if self.reached[to.index()]
                    || completion.generator(to)
                    || completion.erased(site.span)
                    || (settled && site.kind != SiteKind::Call)
                {
                    continue;
                }
                if !accept(site)
                    || !self.site_runs(calls, completion, oracle, function, site, ask, woken)
                {
                    if let Some(parked) = parked.as_deref_mut()
                        && let Deferral::Waits(tag) =
                            completion.deferral(site.span, woken.woken, woken.excusal)
                    {
                        parked
                            .by_tag
                            .entry(tag)
                            .or_default()
                            .push((function, index));
                    }
                    continue;
                }
                self.enter(
                    to,
                    Some((function, site.span.start)),
                    completion,
                    oracle,
                    ask,
                );
                // A component, a compute function and a direct call run in their caller's
                // context (an effect's callback is not one: development throws creating a memo
                // there, `PRIMITIVE_IN_EFFECT_CALLBACK`).
                self.creates[to.index()] = self.creates[function.index()]
                    && matches!(
                        site.kind,
                        SiteKind::Call
                            | SiteKind::Callback(Role::Render)
                            | SiteKind::Callback(Role::Compute)
                    );
                stack.append(&mut self.pending);
            }
        }
    }

    /// Whether `site`, in the reached `function`'s own code, runs there: nothing before its end
    /// may complete abruptly, it is not in a loop or a `catch` there, and the mode facts prove
    /// it runs (`Run::Runs`).
    #[allow(clippy::too_many_arguments)]
    fn site_runs(
        &self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        function: FnId,
        site: &Site,
        ask: Ask,
        woken: &Woken<'_>,
    ) -> bool {
        let evaluated = Span::new(site.span.start, completion.site_end(site));
        // In an insert container (fact M6, P4), what runs before it in its template and its own
        // steps before the site (the filter admitted it only there: `Executes::find_with`).
        let abrupt = if completion.insert(site.span).is_some() {
            self.inserted(completion, oracle, ask, function, evaluated) != Some(true)
        // In a getter (W-a: children a woken tag runs), every step before the site is judged
        // but those of the site's own tag's getters, which run when its component reads them.
        } else if completion.getter(evaluated) {
            let steps = self.steps[function.index()].get_or_init(|| {
                let chain = |function: FnId| self.via[function.index()];
                oracle.abrupt_steps(completion, function, &chain, ask)
            });
            steps.before(evaluated, completion.tag_getters(site.span.start))
        } else {
            self.first_at(completion, function, evaluated)
                .is_some_and(|first| before(first.span, evaluated))
        };
        !(abrupt
            || completion.erased(site.span)
            || completion.looped(calls, site.span.start)
            || completion.reordered(site.span)
            || !runs((oracle.reach)(site.span), completion, site.span, woken))
    }

    /// Fact M6, piece P4, in the client build: whether the node at `node`, in the reached
    /// `function`'s own code, inside an insert container X of a native template T
    /// ([`Completion::insert`]: X the one place the renderer defers holding it, its expression
    /// passed to `insert` as it is), runs once the function's code reaches T, as far as what
    /// runs before it shows. `None` where no such container holds it.
    ///
    /// Solid 2.0.4's client compilers (`@solidjs/babel-plugin` 2.0.3 and this one, hydratable or
    /// not) clone T, then bind each element's eager parts and run its children's inserts in
    /// pre-order, evaluating X's expression as `insert`'s argument where X is; T's dynamic
    /// attributes are computed after every insert (where the host attests the effect wrapper;
    /// otherwise they are eager). So, with T in `function`'s own code (not a nested function's)
    /// on a chain where Solid may create a primitive (an earlier insert's render effect:
    /// [`Chains::creates`]), the node runs when nothing before it may complete abruptly among:
    /// the steps before T outside the getters of local components (`Chains::first_at`'s eager
    /// view); what T runs before X (`Oracle::insert_limit`: every part but its effect
    /// attributes, every step of T's own in no part); and X's own steps before the node
    /// (`AbruptSteps::inside`). This only ever proves that the node runs (under `<Errored>` an
    /// effect part still computes after a throwing insert: nothing here says what does not).
    fn inserted(
        &self,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        function: FnId,
        node: Span,
    ) -> Option<bool> {
        let (index, container) = completion.insert(node)?;
        let (root, holder) = (
            completion.template_root(index),
            completion.template_function(index),
        );
        if ask.builds != Builds::Client
            || holder != Some(function)
            || !self.reached[function.index()]
            || !self.creates[function.index()]
        {
            return Some(false);
        }
        let known = self.limits.borrow().get(&index).copied();
        let limit = known.unwrap_or_else(|| {
            let chain = |function: FnId| self.via[function.index()];
            let limit = oracle.insert_limit(completion, index, Some(&chain), ask);
            self.limits.borrow_mut().insert(index, limit);
            limit
        });
        if container.start >= limit
            || self.eager[function.index()]
                .as_ref()
                .is_some_and(|first| first.span.end <= root.start)
        {
            return Some(false);
        }
        let steps = self.steps[function.index()].get_or_init(|| {
            let chain = |function: FnId| self.via[function.index()];
            oracle.abrupt_steps(completion, function, &chain, ask)
        });
        Some(!steps.inside(container, node))
    }

    /// M14 K-Provider: whether `at`, in `function`'s own code, sits among the children of a
    /// provider tag a Mount read woke.
    fn in_mount_region(&self, function: FnId, at: u32) -> bool {
        self.mount_regions
            .iter()
            .any(|&(holder, region)| holder == function && region.start <= at && at < region.end)
    }

    /// Whether `function` was reached.
    pub fn reached(&self, function: FnId) -> bool {
        self.reached[function.index()]
    }

    /// K-Show: whether `function` was reached on a chain where Solid 2.0.4 may create a memo,
    /// in every build: from the module body, an exported component, and from there only
    /// through components, compute functions, direct calls and K-Show's own hops (each runs
    /// in its caller's context, or under a memo). Not on ruling E's chains (their context is
    /// unknown), nor in a callback a reader vouches for, nor in an effect's callback
    /// (`PRIMITIVE_IN_EFFECT_CALLBACK`), an `onSettled` callback or a tracked effect
    /// (`PRIMITIVE_IN_FORBIDDEN_SCOPE`): none of them is followed with this set.
    pub fn creates(&self, function: FnId) -> bool {
        self.creates[function.index()]
    }

    /// The entry the chain that reached `function` starts from; `None` where it was not
    /// reached.
    pub fn entry(&self, function: FnId) -> Option<Entry> {
        self.entry[function.index()]
    }

    /// Enters the exported components (and, with `exported_functions`, ruling E's exported
    /// functions), once the module's own code completes (module documentation, point 1):
    /// as far as this module shows, what other modules' code does at its top level aside
    /// (ruling L), or where the module is sealed (ruling L+, `Oracle::sealed`). Asked after
    /// the module was entered ([`Chains::enter`]); a function a chain already reached keeps
    /// it. Returns the exported components entered, in the functions' order.
    pub fn enter_exported(
        &mut self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        component: &dyn Fn(NodeId) -> bool,
        exported_functions: bool,
    ) -> Vec<FnId> {
        let loaded = self.first(FnId::MODULE).is_none()
            || oracle
                .first_abrupt_loaded(completion, FnId::MODULE, Some(&|_| None), ask)
                .is_none()
            // Ruling L+ last: the caller's proof that nothing reads the module's bindings once
            // its body fails, where D2 proves no certain throw at load (`Oracle::sealed`).
            || (oracle.sealed)();
        let mut roots = Vec::new();
        // An importer renders it through `createComponent` (F4: `Completion::renders`).
        if !(loaded && completion.renders()) {
            return roots;
        }
        // The functions a plain binding holds, collected once: `Calls::plainly_bound` is linear
        // in the module's plain bindings, and a module may export many functions.
        let plain = OnceCell::new();
        let plainly_bound = |id| {
            plain
                .get_or_init(|| calls.plain_bindings().collect::<FxHashSet<FnId>>())
                .contains(&id)
        };
        for id in calls.ids() {
            solid_kernel::work::tick();
            let info = calls.get(id);
            // Each function is entered once, by the first chain found (a tag of the module's
            // own may have reached it).
            if self.reached(id) {
                continue;
            }
            if !(info.kind == FunctionKind::Function
                && info.escape == Some(Escape::Exported)
                // `Escape` keeps the first reason: a binding written too (`App = …`, here
                // or in a function of the module) is not what importers render or call.
                && (plainly_bound(id) || calls.anonymous_default() == Some(id))
                && !info.deferred
                && !info.derived)
            {
                continue;
            }
            // The component test, then ruling E's entry for every other one, where the
            // reader opts in: the same conditions, the component test aside.
            let entry = if info.node.is_some_and(component) {
                Entry::ExportedComponent
            } else if exported_functions {
                Entry::ExportedFunction
            } else {
                continue;
            };
            self.enter_entry(id, entry, completion, oracle, ask);
            if entry == Entry::ExportedComponent {
                roots.push(id);
            }
        }
        roots
    }

    /// Enters `function` as an entry of kind `entry`, reached from the module once its own
    /// code completed ([`Chains::enter`] with the module's site past its end).
    fn enter_entry(
        &mut self,
        function: FnId,
        entry: Entry,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
    ) {
        self.enter_as(
            function,
            Some((FnId::MODULE, u32::MAX)),
            entry,
            completion,
            oracle,
            ask,
        );
    }

    /// [`Entries::roots`]: enters each root's callback whose call runs where it is written
    /// (`createRoot(fn)`'s through `accept`'s sites; `render`'s from
    /// [`Completion::roots`]: the holder reached, nothing before the call may complete
    /// abruptly (the call's own arguments, the element among them, are the app-renders
    /// premise's), not in a loop or a `catch`, the
    /// mode facts proving the call runs) as [`Entry::Root`] chains from the call, then follows
    /// them as `accept` admits; again until none is left (a root a component holds).
    pub fn enter_roots(
        &mut self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        accept: &dyn Fn(&Site) -> bool,
    ) {
        let excusal = completion.excusal();
        let deferral = Woken {
            woken: &|_| false,
            excusal: &excusal,
        };
        loop {
            let mut entered = false;
            for &(callback, call) in completion.roots() {
                solid_kernel::work::tick();
                let holder = calls.get(callback).parent.unwrap_or(FnId::MODULE);
                if self.reached(callback) || !self.reached(holder) {
                    continue;
                }
                // What runs before the call starts; its own arguments (the element: a host
                // read, `document.getElementById(…)`) are the premise's: the app renders.
                let start = Span::empty(call.start);
                let abrupt = self
                    .first_at(completion, holder, start)
                    .is_some_and(|first| before(first.span, start));
                if abrupt
                    || completion.erased(call)
                    || completion.looped(calls, call.start)
                    || completion.reordered(call)
                    || !runs((oracle.reach)(call), completion, call, &deferral)
                {
                    continue;
                }
                self.enter_as(
                    callback,
                    Some((holder, call.start)),
                    Entry::Root,
                    completion,
                    oracle,
                    ask,
                );
                entered = true;
            }
            self.spread_woken(calls, completion, oracle, ask, accept, &deferral, None);
            if !entered {
                break;
            }
        }
    }

    /// Fact F1-Q (module documentation, point 1): enters, in the client build, the callbacks of
    /// the registrations F1-T proves return ([`Completion::registrations`]) whose call runs
    /// and returns where it is written, as [`Entry::Timer`] chains from the call, then follows
    /// them as `accept` admits; again, until none is left, for a registration a callback holds.
    /// Each registration is read once, when its function is reached: linear in them.
    /// Nothing outside the client build, nor for a registration whose callback the caller did
    /// not vouch the event loop gets to ([`Completion::vouch_event_loop`]).
    pub fn enter_timers(
        &mut self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        accept: &dyn Fn(&Site) -> bool,
    ) {
        let excusal = completion.excusal();
        let deferral = Woken {
            woken: &|_| false,
            excusal: &excusal,
        };
        self.enter_timers_woken(calls, completion, oracle, ask, accept, &deferral, None);
    }

    /// [`Chains::enter_timers`], following what the callbacks reach as [`Chains::spread_woken`]
    /// does, with the children `woken` admits.
    #[allow(clippy::too_many_arguments)]
    fn enter_timers_woken(
        &mut self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        accept: &dyn Fn(&Site) -> bool,
        woken: &Woken<'_>,
        mut parked: Option<&mut Parked>,
    ) {
        if ask.builds != Builds::Client {
            return;
        }
        // Each function's registrations, in source order; a function's are read once it is
        // reached (in the order the chains reach them), so each registration is read once.
        // Only those whose callback the caller vouched the event loop gets to, each on its own
        // window (`Completion::event_loop`).
        let mut held: FxHashMap<FnId, Vec<&Registration>> = FxHashMap::default();
        for (index, registration) in completion.registrations().iter().enumerate() {
            if registration.fires && completion.event_loop(index) {
                held.entry(calls.enclosing(registration.call.start))
                    .or_default()
                    .push(registration);
            }
        }
        let mut next = 0;
        loop {
            while let Some(&holder) = self.order.get(next) {
                next += 1;
                let Some(registrations) = held.remove(&holder) else {
                    continue;
                };
                for registration in registrations {
                    solid_kernel::work::tick();
                    let (callback, call) = (registration.callback, registration.call);
                    let info = calls.get(callback);
                    // The registration's own step returns (F1-T), with everything before it.
                    let returns = self
                        .first_at(completion, holder, call)
                        .is_none_or(|runs| !before(runs.span, call) && runs.span != call);
                    if !self.reached(callback)
                        && info.kind == FunctionKind::Function
                        && !info.deferred
                        && !info.derived
                        && !completion.lazy(callback)
                        && returns
                        && !completion.looped(calls, call.start)
                        && !completion.reordered(call)
                        && !completion.deferred(call)
                        && !completion.erased(call)
                        && (oracle.reach)(call) == Run::Runs
                    {
                        self.enter_as(
                            callback,
                            Some((holder, call.start)),
                            Entry::Timer,
                            completion,
                            oracle,
                            ask,
                        );
                    }
                }
            }
            // What the entered callbacks reach, and its registrations in turn.
            if self.pending.is_empty() {
                break;
            }
            self.spread_woken(
                calls,
                completion,
                oracle,
                ask,
                accept,
                woken,
                parked.as_deref_mut(),
            );
        }
        self.pending.clear();
    }

    /// The first step of a reached function's own code that may complete abruptly on its
    /// chain.
    pub fn first(&self, function: FnId) -> Option<&Runs> {
        self.first[function.index()].as_ref()
    }

    /// [`Chains::first`] for the node at `span` in that function: outside the getters of local
    /// components' props and children (`Completion::getter`), the first step outside them
    /// (a getter runs when the component reads it, not before its tag's step).
    pub fn first_at(&self, completion: &Completion, function: FnId, span: Span) -> Option<&Runs> {
        if completion.getter(span) {
            self.first(function)
        } else {
            self.eager[function.index()].as_ref()
        }
    }

    /// `function` is reached, and its own code runs to the node at `span` with nothing before
    /// it that may complete abruptly, outside its loops and `catch` clauses.
    pub fn runs_to(
        &self,
        calls: &Calls,
        completion: &Completion,
        function: FnId,
        span: Span,
    ) -> bool {
        self.reached(function)
            && !completion.erased(span)
            && self
                .first_at(completion, function, span)
                .is_none_or(|runs| !before(runs.span, span))
            && !completion.looped(calls, span.start)
            && !completion.reordered(span)
    }

    /// Fact F1-S's premise along the chain that reached `holder` (module documentation, point
    /// 1): the client build's first flush runs what `holder` queued. The chain starts at the
    /// module or an exported component and goes on by direct calls only (a compute function,
    /// a local component, an effect callback may be disposed, re-run or never rendered before
    /// the flush), and its first function's code completes normally whatever path it takes,
    /// in the flush mode ([`Oracle::flushing`]: nothing it queues halts the flush first):
    /// an exported component's whole body, once the module loaded (ruling L) with its own
    /// code in the flush mode too, or the whole module. A throw after the registration would
    /// leave an `Errored` boundary to dispose of the owner before the flush.
    ///
    /// `Some` with the callbacks queued on the way not proven to complete ([`Blame`]): a
    /// claim holds for the callback blamed alone (its own throw comes after its own code ran),
    /// and for every one where none is.
    fn flushes(
        &self,
        calls: &Calls,
        completion: &Completion,
        flush: &Oracle<'_>,
        ask: Ask,
        holder: FnId,
    ) -> Option<Blame> {
        if !self.reached(holder) {
            return None;
        }
        let chain = |function: FnId| self.via[function.index()];
        let mut current = holder;
        for _ in 0..1024 {
            solid_kernel::work::tick();
            match self.via[current.index()] {
                None if current == FnId::MODULE => {
                    return flush.returns_blamed(
                        completion,
                        FnId::MODULE,
                        Some(&chain),
                        ask,
                        false,
                    );
                }
                None => return None,
                Some((from, u32::MAX)) if from == FnId::MODULE => {
                    // The renderer reads the value it returns at the first flush, before the
                    // queued user effects: a read that runs code may halt the flush first.
                    if self.entry(current) != Some(Entry::ExportedComponent)
                        || completion.read_runs_code(current)
                    {
                        return None;
                    }
                    let module = flush.returns_blamed(
                        completion,
                        FnId::MODULE,
                        Some(&|_| None),
                        ask,
                        true,
                    )?;
                    // An importer renders it once the module loaded: whatever it runs, it runs
                    // after the module's top-level bindings are initialized.
                    let after = Oracle {
                        loaded: true,
                        ..*flush
                    };
                    let entry =
                        after.returns_blamed(completion, current, Some(&chain), ask, false)?;
                    return Some(module.with(entry));
                }
                Some((from, at)) => {
                    let direct = calls.sites_from(from).any(|site| {
                        site.to == current
                            && site.span.start == at
                            && site.kind == SiteKind::Call
                            && site.direct
                    });
                    if !direct {
                        return None;
                    }
                    current = from;
                }
            }
        }
        None
    }
}

/// Nothing is known.
fn unknown() -> Runs {
    Runs {
        span: Span::empty(0),
        kind: crate::effects::Kind::Unlisted,
    }
}

/// Whether the mode facts' `run` at `span` proves it runs whenever its function's body runs to
/// it: [`Run::Runs`], or (W-a) a component's props and children
/// ([`Mode::Component`]: no other condition on the way, which would rank below it)
/// where every place the renderer defers holding `span` is children `woken` admits
/// ([`Completion::deferred_unless`]).
///
/// K-Show: also a lowerable `<Show>`'s region ([`Mode::Data`] at its name: a build may fold
/// the ternary `lowerShow` makes of it) where that tag is one of [`Completion::hops`], woken,
/// and `span` sits in no expression container among woken children: between the tag and
/// `span` there is then only JSX (elements, fragments, tags whose children are woken), no
/// code of the module's that a condition could be part of, which the tag's data would hide
/// (an equal rank keeps the outer reason).
fn runs(run: Run, completion: &Completion, span: Span, woken: &Woken<'_>) -> bool {
    let excused = || {
        completion.deferred(span) && !completion.deferred_unless(span, woken.woken, woken.excusal)
    };
    match run {
        Run::Runs => true,
        // A `for … of` over an array literal: its body is entered only where F4 vouches for
        // `Array`, which `Completion::looped` asks (an entered loop's body is not looped
        // there), and every caller of this asks it too.
        Run::Unknown(Mode::Iterates(_)) => true,
        Run::Unknown(Mode::Component { .. }) => excused(),
        Run::Unknown(Mode::Data(tag)) => {
            completion.hop_at(tag.start)
                && (woken.woken)(tag.start)
                && !completion.in_woken_expression(span)
                && excused()
        }
        _ => false,
    }
}

/// The compute function a proven primitive call runs when it is created, in both builds: a
/// `createMemo(fn)`'s or a `createDeferred(fn)`'s (a memo over a wrapper that calls `fn` at
/// once; the server's `createDeferred` is its `createMemo`), a `createEffect(fn, effect)`'s or a
/// `createRenderEffect(fn, effect)`'s,
/// with no options argument (a `lazy` memo runs when read; a throwing option, given or
/// inherited, stops the call). Solid 2.0.4's `server.js` computes a memo with no options, and
/// either effect, at creation too.
pub fn computes_at_creation(call: &PrimitiveCall) -> bool {
    match call.primitive {
        SolidPrimitive::CreateMemo | SolidPrimitive::CreateDeferred => call.arity == Some(1),
        SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect => call.arity == Some(2),
        _ => false,
    }
}

/// W-a: the tags woken so far, and the places known excused for them ([`Excusal`]).
struct Woken<'w> {
    woken: &'w dyn Fn(u32) -> bool,
    excusal: &'w Excusal,
}

/// W-a: the sites a scan of [`Chains::spread_woken`] rejected while they waited on a tag not
/// woken (`Deferral::Waits`), each examined again when the function holding it is followed
/// again after that tag woke, in the order of its sites: every other site's answer is the
/// same as at its last scan (whether a site is admitted and runs changes only with the tags
/// woken, the chain of a reached function never).
struct Parked {
    /// By tag: the functions and the indices of their sites ([`Calls::sites_from`]).
    by_tag: FxHashMap<u32, Vec<(FnId, usize)>>,
    /// By function: the indices of its sites whose tag woke, examined at its next scan.
    ready: FxHashMap<FnId, Vec<usize>>,
    /// The functions scanned once (every site examined).
    scanned: Vec<bool>,
}

impl Parked {
    fn new(calls: &Calls) -> Self {
        Parked {
            by_tag: FxHashMap::default(),
            ready: FxHashMap::default(),
            scanned: vec![false; calls.functions().len()],
        }
    }

    /// `tag` woke: the sites waiting on it are examined at their function's next scan.
    fn wake(&mut self, tag: u32) {
        for (function, index) in self.by_tag.remove(&tag).unwrap_or_default() {
            solid_kernel::work::tick();
            self.ready.entry(function).or_default().push(index);
        }
    }
}

/// W-a: the render sites whose component may read the children their tag hands it
/// ([`Completion::wakes`], [`Completion::children_reads`]), each decided once its holder is
/// reached and the site runs there. A site waits, unexamined, on what it waits for: its holder
/// reached, or a tag it sits in woken (`Deferral::Waits`).
struct Wake {
    /// The candidates (their starts are their tags' names'), in order; with the hop of a tag
    /// of Solid's own components (K-Show, [`Completion::hops`]: no component site, `to` the
    /// function it calls, or the holder).
    pending: Vec<(Site, Option<Hop>)>,
    /// The candidates to examine at the next step (indices into `pending`).
    ready: Vec<usize>,
    /// The candidates waiting on their holder's being reached.
    by_holder: FxHashMap<FnId, Vec<usize>>,
    /// The candidates waiting on a tag they sit in.
    by_tag: FxHashMap<u32, Vec<usize>>,
    /// How many of [`Chains::entered`] were read.
    seen: usize,
    /// W-b: by a child insert's read ([`Completion::hole`], its start), whether its template's
    /// other parts are proven ([`Wake::inserted`]): on no chain (`None`: a binding of an
    /// enclosing function counts as uninitialized, so the proof holds on every chain), and on
    /// the chain the component was entered by. Each judged once: the template is not scanned
    /// again for every tag.
    inserts: RefCell<FxHashMap<u32, Judged>>,
}

/// W-b: a template's other parts, judged ([`Wake::inserts`]).
#[derive(Clone, Copy, Default)]
struct Judged {
    /// On no chain.
    free: Option<bool>,
    /// On the chain the component was entered by.
    entered: Option<bool>,
}

/// What one [`Wake::step`] found: the tags newly woken, each with its holder, and (K-Show)
/// the functions a hop calls, each with the chain's hop (its holder and its tag's start).
struct Step {
    fresh: Vec<(u32, FnId)>,
    hops: Vec<(FnId, (FnId, u32))>,
}

impl Wake {
    /// The candidates: a site of a local component tag [`Completion::wakes`] records, whose
    /// component reads its children ([`Completion::children_reads`]), is a plain function
    /// (neither `async` nor a generator nor in a derived class's constructor), does not escape,
    /// and is invoked only by tags: no direct call (`C({ children: 5 })` hands it anything),
    /// no other site.
    fn new(calls: &Calls, completion: &Completion) -> Self {
        let tags: FxHashSet<u32> = completion.wakes().collect();
        let mut pending = Vec::new();
        if !tags.is_empty() {
            for component in calls.ids() {
                solid_kernel::work::tick();
                let info = calls.get(component);
                if completion.children_reads(component).is_empty()
                    || info.kind != FunctionKind::Function
                    || info.escape.is_some()
                    || info.deferred
                    || info.derived
                    || completion.lazy(component)
                {
                    continue;
                }
                let sites = calls.sites(component);
                if !sites
                    .iter()
                    .all(|site| site.kind == SiteKind::Callback(Role::Render))
                {
                    continue;
                }
                pending.extend(
                    sites
                        .iter()
                        .filter(|site| tags.contains(&site.span.start))
                        .map(|&site| (site, None)),
                );
            }
        }
        for &(name, hop) in completion.hops() {
            solid_kernel::work::tick();
            let from = calls.enclosing(name.start);
            let site = Site {
                from,
                to: match hop {
                    Hop::Calls(function) => function,
                    Hop::Children => from,
                },
                span: name,
                kind: SiteKind::Callback(Role::Render),
                certain: false,
                direct: false,
                props: false,
            };
            pending.push((site, Some(hop)));
        }
        Wake {
            ready: (0..pending.len()).collect(),
            pending,
            by_holder: FxHashMap::default(),
            by_tag: FxHashMap::default(),
            seen: 0,
            inserts: RefCell::default(),
        }
    }

    /// `tag` woke: the candidates waiting on it are examined at the next step.
    fn wake(&mut self, tag: u32) {
        if let Some(waiting) = self.by_tag.remove(&tag) {
            self.ready.extend(waiting);
        }
    }

    /// The tags newly woken, each with its holder: the holder is reached (never on ruling E's
    /// chains, which nothing is followed out of), the site is one `accept` admits and runs
    /// there, and on the chain through it (the props that tag hands the component) one of the
    /// component's children reads runs ([`Wake::reads`]). A site not yet admitted (where a tag
    /// it sits in is not woken yet) waits; every other candidate is decided. Only the
    /// candidates whose holder was reached or whose tag woke since are examined, in order.
    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        chains: &Chains,
        accept: &dyn Fn(&Site) -> bool,
        woken: &Woken<'_>,
    ) -> Step {
        for function in &chains.entered[self.seen..] {
            solid_kernel::work::tick();
            if let Some(waiting) = self.by_holder.remove(function) {
                self.ready.extend(waiting);
            }
        }
        self.seen = chains.entered.len();
        let mut ready = std::mem::take(&mut self.ready);
        ready.sort_unstable();
        ready.dedup();
        let mut fresh = Vec::new();
        let mut hops = Vec::new();
        for index in ready {
            solid_kernel::work::tick();
            let (site, hop) = &self.pending[index];
            let (holder, tag) = (site.from, site.span.start);
            if !chains.reached(holder) {
                self.by_holder.entry(holder).or_default().push(index);
                continue;
            }
            // K-Show: Solid's own component creates its memos where its tag runs (the chain's
            // context must allow it: never ruling E's, `Chains::creates`), through
            // `createComponent` (F4: RENDERS).
            if let Some(hop) = hop {
                if !chains.creates(holder) || !completion.renders() {
                    continue;
                }
                match hop {
                    // Each child's own site, and each node in them, is judged where it is: its
                    // reach, its loops, every step before it in the holder, every place the
                    // renderer defers holding it (the tag's own excused by this).
                    Hop::Children => fresh.push((tag, holder)),
                    // Called once the tag's props are built: the tag runs up to its end.
                    Hop::Calls(function) => {
                        match completion.deferral(site.span, woken.woken, woken.excusal) {
                            Deferral::Runs => {}
                            Deferral::Waits(other) => {
                                self.by_tag.entry(other).or_default().push(index);
                                continue;
                            }
                            Deferral::Deferred => continue,
                        }
                        if chains.site_runs(calls, completion, oracle, holder, site, ask, woken) {
                            hops.push((*function, (holder, tag)));
                            fresh.push((tag, holder));
                        }
                    }
                }
                continue;
            }
            // Nothing is followed out of ruling E's chains, and no tag wakes in an effect
            // callback's (F1-S: only direct calls are followed there).
            if matches!(
                chains.entry(holder),
                Some(Entry::ExportedFunction | Entry::Settled)
            ) {
                continue;
            }
            if !accept(site) {
                // Admitted only once a tag it sits in wakes, if ever.
                if let Deferral::Waits(other) =
                    completion.deferral(site.span, woken.woken, woken.excusal)
                {
                    self.by_tag.entry(other).or_default().push(index);
                }
                continue;
            }
            if chains.site_runs(calls, completion, oracle, holder, site, ask, woken)
                && self.reads(
                    calls,
                    completion,
                    oracle,
                    ask,
                    chains,
                    site.to,
                    (holder, tag),
                )
            {
                fresh.push((tag, holder));
            }
        }
        Step { fresh, hops }
    }

    /// Whether one of `component`'s children reads runs when the site `via` invokes it: the
    /// read is in its own code, the mode facts prove it runs, not where the renderer defers it,
    /// not in a loop or a `catch`, not in a destructuring pattern (a pattern at its anchor), and
    /// nothing before it may complete abruptly on the chain through `via` (the read's own step
    /// runs the getter).
    #[allow(clippy::too_many_arguments)]
    fn reads(
        &self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        chains: &Chains,
        component: FnId,
        via: (FnId, u32),
    ) -> bool {
        let chain = |function: FnId| {
            if function == component {
                Some(via)
            } else {
                chains.via[function.index()]
            }
        };
        let first = oracle.first_abrupt_eager(completion, component, Some(&chain), ask);
        completion.children_reads(component).iter().any(|&read| {
            let (span, anchored) = match completion.anchor(read) {
                Some(anchor) => (anchor, true),
                None => (read, false),
            };
            if calls.enclosing(read.start) != component
                || completion.erased(span)
                || (oracle.reach)(span) != Run::Runs
                || completion.looped_in(calls, component, span.start)
                || (!anchored && completion.reordered(span))
            {
                return false;
            }
            if !completion.deferred(span) {
                return first.as_ref().is_none_or(|runs| !before(runs.span, span));
            }
            // M14 W-b: the read is a child insert of a template of the component's own code.
            // Nothing before the template's root may complete abruptly (what the template
            // evaluates is its parts'): a step ending where the root starts is before it (a
            // fragment's sibling written against it, `<><Th /><div>…`).
            !anchored
                && self
                    .inserted(calls, completion, oracle, ask, chains, component, read, via)
                    .is_some_and(|root| {
                        first.as_ref().is_none_or(|runs| runs.span.end > root.start)
                    })
        })
    }

    /// M14 W-b, in the client build where the host attests the DOM's output: whether the read
    /// at `read`, the whole value of a child insert of a template of `component`'s own code
    /// ([`Completion::hole`]: `<div>{props.children}</div>`), runs when the template is created.
    /// The template's root element is created where it is written: in `component`'s own code,
    /// the mode facts proving it runs, not where the renderer defers it (a component's props
    /// or children, another element's expression container), not in a loop, a `catch` or a
    /// destructuring pattern (the caller judges the steps before it). Then Solid 2.0.4's
    /// client code creates the template's parts in an order fact M6 (P1) does not rely on, a
    /// throw in one stopping every one after it: so every other part of the template must be
    /// proven to complete ([`Oracle::template`], the insert itself excepted): on no chain, or
    /// on the chain through the tag `via` where the component was entered by it (both kept,
    /// [`Wake::inserts`]: a template judged once, not once per tag; another tag's chain is not
    /// tried, a recall loss). The insert then reads the value at once, in a render effect computed
    /// at creation (or as its argument): the `children` getter runs. Nothing is claimed in the
    /// server build (`ssr()`'s holes are another fact's), nor of what the insert does with
    /// the value. The template's root, when it does.
    #[allow(clippy::too_many_arguments)]
    fn inserted(
        &self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        chains: &Chains,
        component: FnId,
        read: Span,
        via: (FnId, u32),
    ) -> Option<Span> {
        if ask.builds != Builds::Client || !completion.dom() {
            return None;
        }
        let Some((index, Some(function))) = completion.hole(read) else {
            return None;
        };
        let root = completion.template_root(index);
        let created = function == component
            && calls.enclosing(root.start) == component
            && !completion.erased(root)
            && (oracle.reach)(root) == Run::Runs
            && !completion.deferred(root)
            && !completion.looped_in(calls, component, root.start)
            && !completion.reordered(root)
            && self.proven(completion, oracle, ask, chains, component, index, read, via);
        created.then_some(root)
    }

    /// [`Wake::inserted`]: whether every part of template `index` but the insert at `read` is
    /// proven, on no chain or, where `component` was entered by the tag `via`, on that chain.
    #[allow(clippy::too_many_arguments)]
    fn proven(
        &self,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        chains: &Chains,
        component: FnId,
        index: usize,
        read: Span,
        via: (FnId, u32),
    ) -> bool {
        let judged = self
            .inserts
            .borrow()
            .get(&read.start)
            .copied()
            .unwrap_or_default();
        let free = judged.free.unwrap_or_else(|| {
            let free = oracle
                .template(completion, index, None, ask)
                .but(Some(read))
                .is_none();
            self.inserts
                .borrow_mut()
                .entry(read.start)
                .or_default()
                .free = Some(free);
            free
        });
        if free {
            return true;
        }
        if chains.via[component.index()] != Some(via) {
            return false;
        }
        judged.entered.unwrap_or_else(|| {
            let chain = |function: FnId| chains.via[function.index()];
            let entered = oracle
                .template(completion, index, Some(&chain), ask)
                .but(Some(read))
                .is_none();
            self.inserts
                .borrow_mut()
                .entry(read.start)
                .or_default()
                .entered = Some(entered);
            entered
        })
    }
}

/// Ruling Mount and the consumed fact: what a read of a value runs, the way Solid 2.0.4's
/// `insert` and `resolveSSRNode` read it ([`Completion::returned`], [`Part`]). A value is
/// consumed when an exported component an importer renders completes a `return` (or an
/// arrow's expression body) that runs on its chain, its argument completed (ruling Mount: the
/// importer reads it at least once); and the value a consumed read calls or creates returns
/// the same way (a thunk's, a row's). Its parts are read in order, each only if every part
/// before it is read without a throw: a native element or a literal reads nothing; a thunk
/// is called (its function entered, reached from the holder at the literal), its value read
/// if it completes a `return` so; a K-For tag's rows are created (its callback entered, from
/// the holder at the tag, its container excused), each row's value read so; anything else
/// may throw, and ends the read. What it enters creates no memo for K-Show
/// ([`Chains::creates`]: the reader's context is unseen) and carries the tag
/// ([`Executes::mounted`]).
struct Consume<'c, 'o> {
    calls: &'c Calls,
    completion: &'c Completion,
    oracle: &'c Oracle<'o>,
    ask: Ask,
    woken: &'c RefCell<FxHashSet<u32>>,
    excusal: &'c Excusal,
    /// The K-For and K-Provider tags a read woke, in order.
    tags: Vec<u32>,
    /// How many K-For rows the read is in: a provider there is not read (conservative: the
    /// row's owner and its value's read are not modeled for it).
    rows: u32,
}

impl Consume<'_, '_> {
    /// Reads the value of `function`'s first `return` that runs on its chain with its argument
    /// completed (the `return` is then the first step of its code that may complete abruptly:
    /// nothing before it, nothing in its argument; an expression body has none at all);
    /// whether the whole read completes.
    fn returns(&mut self, chains: &mut Chains, function: FnId) -> bool {
        let returned = self
            .completion
            .returned(function)
            .iter()
            .find(|returned| self.completes(chains, function, returned));
        match returned {
            Some(returned) => {
                let parts = returned.reads.clone();
                self.read(chains, function, &parts)
            }
            None => false,
        }
    }

    /// Whether `returned`, in `function`'s own code, runs on its chain and its argument
    /// completes ([`Consume::returns`]).
    fn completes(&self, chains: &Chains, function: FnId, returned: &Returned) -> bool {
        let span = returned.statement;
        let admits = |tag: u32| self.woken.borrow().contains(&tag);
        let woken = Woken {
            woken: &admits,
            excusal: self.excusal,
        };
        chains.reached(function)
            && runs((self.oracle.reach)(span), self.completion, span, &woken)
            && !self.completion.deferred_unless(span, &admits, self.excusal)
            && !self.completion.looped_in(self.calls, function, span.start)
            && match chains.first_at(self.completion, function, span) {
                None => returned.expression,
                Some(first) => !returned.expression && first.span == span,
            }
    }

    /// Reads `parts` of a value `holder` returned, in order: whether every part's read
    /// completes.
    fn read(&mut self, chains: &mut Chains, holder: FnId, parts: &[Part]) -> bool {
        for &part in parts {
            solid_kernel::work::tick();
            let read = match part {
                Part::Inert => true,
                Part::Opaque => false,
                Part::Thunk(function) => {
                    let at = self.calls.get(function).span.start;
                    self.call(chains, holder, function, at)
                }
                Part::Rows { tag, function } => {
                    self.woken.borrow_mut().insert(tag);
                    self.tags.push(tag);
                    self.rows += 1;
                    let read = self.call(chains, holder, function, tag);
                    self.rows -= 1;
                    read
                }
                Part::Provider { tag } => self.provide(chains, holder, tag),
            };
            if !read {
                return false;
            }
        }
        true
    }

    /// M14 K-Provider: the read calls the memo the provider tag `tag` (in `holder`'s own code)
    /// returned: its children getter runs (the tag woken, as a W-a tag's: each child judged
    /// in `holder`'s code, the steps before it included), under the provider's owner. Their
    /// value is then read ([`crate::effects::Provider::reads`]) only where no step among the children may
    /// complete abruptly (the getters of the component tags among them aside, which run when
    /// those read them): a throw there leaves the rest unread. Whether the read completes.
    fn provide(&mut self, chains: &mut Chains, holder: FnId, tag: u32) -> bool {
        let Some(provider) = self.completion.provider(tag) else {
            return false;
        };
        if self.rows > 0 || provider.holder != holder {
            return false;
        }
        self.woken.borrow_mut().insert(tag);
        self.tags.push(tag);
        chains.mount_regions.push((holder, provider.children));
        let steps = chains.steps[holder.index()].get_or_init(|| {
            let chain = |function: FnId| chains.via[function.index()];
            self.oracle
                .abrupt_steps(self.completion, holder, &chain, self.ask)
        });
        // Every step ending among the children (one spanning them all included), and every
        // step before them in `holder`'s code: the children run after the value is returned.
        let point = Span::new(
            provider.children.start.saturating_sub(1),
            provider.children.end,
        );
        if steps.before(point, &provider.nested) {
            return false;
        }
        let parts = provider.reads.clone();
        self.read(chains, holder, &parts)
    }

    /// The read calls `function`, created in `holder` at `at`: entered there, unless another
    /// chain reached it; whether its value's read completes.
    fn call(&mut self, chains: &mut Chains, holder: FnId, function: FnId, at: u32) -> bool {
        // Neither `async` nor a generator, by its part ([`Part`]).
        if chains.reached(function) {
            return false;
        }
        chains.enter(
            function,
            Some((holder, at)),
            self.completion,
            self.oracle,
            self.ask,
        );
        chains.creates[function.index()] = false;
        chains.mounted[function.index()] = true;
        self.returns(chains, function)
    }
}

/// The functions a build is proven to invoke ([module documentation](self)).
pub struct Executes {
    chains: Chains,
    /// Each template's parts not proven ([`Executes::template`]), by its index.
    templates: std::cell::RefCell<FxHashMap<usize, Stops>>,
    /// Whether each function's callers survive it ([`Executes::survives`]): the first step
    /// found that may not complete, by the function (being judged: not proven).
    callers: std::cell::RefCell<FxHashMap<FnId, Option<Runs>>>,
    /// Each template's survival ([`Executes::survives`]), by its index.
    survival: std::cell::RefCell<FxHashMap<usize, Option<Runs>>>,
    /// The module's first effect half not proven to return (`Oracle::effects`).
    effects: std::cell::OnceCell<Option<Runs>>,
    /// W-a: the local component tags (their names' starts) whose children getter runs
    /// ([`Wake`]).
    woken: FxHashSet<u32>,
    /// W-a: the places known excused for `woken` ([`Excusal`]).
    excusal: Excusal,
    /// The build it answers for.
    ask: Ask,
}

impl Executes {
    /// The invoked functions of the module whose call graph is `calls` (not opaque), in the
    /// build `ask` and `oracle` ask about; `component`: whether a function node is
    /// component-shaped (asked of an exported function and of every direct call's callee).
    pub fn find(
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        component: &dyn Fn(NodeId) -> bool,
    ) -> Self {
        Self::find_with(
            calls,
            completion,
            oracle,
            ask,
            component,
            Entries::default(),
            &|_| false,
        )
    }

    /// [`Executes::find`], following also every site `also` admits (a caller's invocation
    /// kinds beyond the module documentation's: F2's listeners and timers), from any function
    /// reached, when it runs there (completion, not in a loop or a `catch`, the mode facts).
    /// `also` makes its own premises: it is asked only of a site the default rejects.
    /// `entries`: the entries beyond the default ones the reader opts in to.
    pub fn find_with(
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        component: &dyn Fn(NodeId) -> bool,
        entries: Entries,
        also: &dyn Fn(&Site) -> bool,
    ) -> Self {
        let mut chains = Chains::new(calls);
        chains.enter(FnId::MODULE, None, completion, oracle, ask);
        // Ruling Mount's roots: the exported components entered.
        let roots = chains.enter_exported(
            calls,
            completion,
            oracle,
            ask,
            component,
            entries.exported_functions,
        );
        let computes: FxHashMap<FnId, NodeId> = calls
            .callbacks()
            .filter(|(_, role, _)| *role == Role::Compute)
            .map(|(function, _, call)| (function, call))
            .collect();
        let root_calls: FxHashMap<FnId, NodeId> = if entries.roots {
            calls
                .callbacks()
                .filter(|(_, role, _)| *role == Role::Root)
                .map(|(function, _, call)| (function, call))
                .collect()
        } else {
            FxHashMap::default()
        };
        let woken: RefCell<FxHashSet<u32>> = RefCell::default();
        let excusal = completion.excusal();
        let admits = |tag: u32| woken.borrow().contains(&tag);
        let deferral = Woken {
            woken: &admits,
            excusal: &excusal,
        };
        let default = |site: &Site| {
            let to = calls.get(site.to);
            // Fact M6, P4: a site in an insert container of the client build's template is
            // judged where it runs (`Chains::site_runs`).
            // An `async` compute function (not a generator) runs its own code up to its first
            // `await` at once, where Solid calls it; `completes` never passes an `await`
            // (`Kind::Thenable`), so a chain proves that prefix alone (review 3 of lane B, F3).
            let prefix_only =
                to.deferred && !to.generator && site.kind == SiteKind::Callback(Role::Compute);
            if to.kind != FunctionKind::Function
                || (to.deferred && !prefix_only)
                || to.derived
                || (completion.deferred_unless(site.span, &admits, &excusal)
                    && !(ask.builds == Builds::Client && completion.insert(site.span).is_some()))
            {
                return false;
            }
            match site.kind {
                SiteKind::Callback(Role::Render) => to.escape.is_none() && completion.renders(),
                // `createRoot(fn)`: run at once under a fresh root (`Entries::roots`).
                SiteKind::Callback(Role::Root) if entries.roots => {
                    root_calls.get(&site.to).is_some_and(|&node| {
                        calls.primitive(node).is_some_and(|call| {
                            call.proven
                                && !call.spread
                                && call.primitive == SolidPrimitive::CreateRoot
                                && call.arity == Some(1)
                        })
                    })
                }
                SiteKind::Callback(Role::Compute) => computes.get(&site.to).is_some_and(|&node| {
                    completion.premised(node)
                        && calls.primitive(node).is_some_and(|call| {
                            call.proven && !call.spread && computes_at_creation(call)
                        })
                }),
                // F1-D: a direct call runs its callee once its callee and arguments are
                // evaluated, in the caller's own context; never a component's body (a
                // component is invoked only as one: rendered, or by an importer).
                SiteKind::Call => {
                    site.direct
                        && !completion.lazy(site.to)
                        && to.rendered != Rendered::Written
                        && !to.node.is_some_and(component)
                }
                _ => false,
            }
        };
        let accept = |site: &Site| default(site) || also(site);
        // W-a: each tag whose component is proven to read its children wakes them; what they
        // reach is followed in turn (a tag among another's children may wake then), each
        // site a scan rejected while it waited on a tag examined again once that tag woke.
        let mut wake = Wake::new(calls, completion);
        let mut parked = (!wake.pending.is_empty()).then(|| Parked::new(calls));
        chains.spread_woken(
            calls,
            completion,
            oracle,
            ask,
            &accept,
            &deferral,
            parked.as_mut(),
        );
        if entries.roots {
            chains.enter_roots(calls, completion, oracle, ask, &accept);
        }
        // Ruling Mount: read once every other chain is found (what the reads reach is entered
        // only where no other chain reached it, so nothing proven without it moves).
        let mut mount = entries.mount;
        loop {
            let Step { fresh, hops } =
                wake.step(calls, completion, oracle, ask, &chains, &accept, &deferral);
            if fresh.is_empty() && hops.is_empty() {
                if !std::mem::take(&mut mount) {
                    break;
                }
                let mut consume = Consume {
                    calls,
                    completion,
                    oracle,
                    ask,
                    woken: &woken,
                    excusal: &excusal,
                    tags: Vec::new(),
                    rows: 0,
                };
                for &root in &roots {
                    solid_kernel::work::tick();
                    consume.returns(&mut chains, root);
                }
                for tag in consume.tags {
                    wake.wake(tag);
                    if let Some(parked) = parked.as_mut() {
                        parked.wake(tag);
                    }
                    chains.pending.push(calls.enclosing(tag));
                }
                chains.spread_woken(
                    calls,
                    completion,
                    oracle,
                    ask,
                    &accept,
                    &deferral,
                    parked.as_mut(),
                );
                continue;
            }
            // K-Show: a hop's callee runs in its holder's context (under `Show`'s memo).
            for (function, via) in hops {
                solid_kernel::work::tick();
                if !chains.reached(function) {
                    chains.enter(function, Some(via), completion, oracle, ask);
                    chains.creates[function.index()] = chains.creates[via.0.index()];
                }
            }
            for (tag, holder) in fresh {
                woken.borrow_mut().insert(tag);
                wake.wake(tag);
                if let Some(parked) = parked.as_mut() {
                    parked.wake(tag);
                }
                chains.pending.push(holder);
            }
            chains.spread_woken(
                calls,
                completion,
                oracle,
                ask,
                &accept,
                &deferral,
                parked.as_mut(),
            );
        }
        if ask.builds == Builds::Client {
            // F1-S: the first flush's callbacks, once every tag woke (only direct calls are
            // followed out of them: no tag there wakes).
            Self::settled(&mut chains, calls, completion, oracle, ask);
            chains.spread_woken(
                calls,
                completion,
                oracle,
                ask,
                &accept,
                &deferral,
                parked.as_mut(),
            );
            chains.enter_timers_woken(
                calls,
                completion,
                oracle,
                ask,
                &accept,
                &deferral,
                parked.as_mut(),
            );
        }
        Executes {
            chains,
            templates: Default::default(),
            callers: Default::default(),
            survival: Default::default(),
            effects: Default::default(),
            woken: woken.into_inner(),
            excusal,
            ask,
        }
    }

    /// Fact F1-S (module documentation, point 1): enters, in the client build, the apply
    /// halves and `onSettled` callbacks the first flush runs (a render effect's at its
    /// creation), as [`Entry::Settled`] chains from the call.
    fn settled(
        chains: &mut Chains,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
    ) {
        let flush = Oracle {
            flushing: true,
            ..*oracle
        };
        let mut later: Vec<(FnId, Span)> = Vec::new();
        for (apply, role, node) in calls.callbacks() {
            solid_kernel::work::tick();
            let render = match role {
                Role::Effect => false,
                Role::RenderEffect => true,
                _ => continue,
            };
            let Some(call) = calls.primitive(node) else {
                continue;
            };
            if !(call.proven
                && !call.spread
                && computes_at_creation(call)
                && completion.premised(node))
            {
                continue;
            }
            // The compute half ran (its call ran: F1), returned normally whatever path it took,
            // with a value never pending.
            let Some(compute) = call
                .callbacks
                .iter()
                .find(|(index, _)| *index == 0)
                .map(|(_, function)| *function)
            else {
                continue;
            };
            let chain = |function: FnId| chains.via[function.index()];
            if !chains.reached(compute)
                || !completion.settles(compute)
                || !oracle.returns_on(completion, compute, Some(&chain), ask, false)
            {
                continue;
            }
            // A user effect's apply half runs at the first flush; a render effect's at once.
            if !render
                && !chains
                    .flushes(
                        calls,
                        completion,
                        &flush,
                        ask,
                        calls.enclosing(call.span.start),
                    )
                    .is_some_and(|blame| blame.spares(apply))
            {
                continue;
            }
            later.push((apply, call.span));
        }
        for &(callback, span) in completion.settled() {
            solid_kernel::work::tick();
            let holder = calls.enclosing(span.start);
            if !chains.runs_to(calls, completion, holder, span)
                || completion.deferred(span)
                || (oracle.reach)(span) != Run::Runs
                || !chains
                    .flushes(calls, completion, &flush, ask, holder)
                    .is_some_and(|blame| blame.spares(callback))
            {
                continue;
            }
            later.push((callback, span));
        }
        later.sort_by_key(|(_, span)| span.start);
        for (callback, span) in later {
            let info = calls.get(callback);
            if chains.reached(callback)
                || info.kind != FunctionKind::Function
                || info.deferred
                || info.derived
                || completion.lazy(callback)
            {
                continue;
            }
            let holder = calls.enclosing(span.start);
            chains.enter_as(
                callback,
                Some((holder, span.start)),
                Entry::Settled,
                completion,
                oracle,
                ask,
            );
        }
    }

    /// The entry the chain that invoked `function` starts from ([`Chains::entry`]).
    pub fn entry(&self, function: FnId) -> Option<Entry> {
        self.chains.entry(function)
    }

    /// Ruling Mount's tag ([`Entries::mount`]): whether the answer at `span` rests on it, its
    /// function reached through a read Mount grants (found only where the reader opted in).
    /// A reader that opted in for some reports only checks it for the others.
    pub fn mounted(&self, calls: &Calls, span: Span) -> bool {
        let function = calls.enclosing(span.start);
        self.chains.mounted[function.index()] || self.chains.in_mount_region(function, span.start)
    }

    /// Whether the node at `span` runs ([module documentation](self)); `oracle` asks about the
    /// build [`Executes::find`] was asked about.
    pub fn of(
        &self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        span: Span,
    ) -> Exec {
        let function = calls.enclosing(span.start);
        match completion.anchor(span) {
            // The pattern itself runs where its own step does: after the value it destructures.
            Some(anchor) => self.at(calls, completion, oracle, function, anchor, true),
            None => self.at(calls, completion, oracle, function, span, false),
        }
    }

    /// Fact M6's piece P1 ([`Oracle::template`]): `None` when every part of the template
    /// holding the native element `element` (its `JSXElement`'s node), but the one whose value
    /// is at `except`, is proven to complete in the client build, judged on the chain that
    /// reached the template's function (ruling E's chains with the context unknown: not
    /// proven); the first part not proven otherwise, or an empty span where nothing is known.
    /// Whether the element is created is [`Executes::of`]'s question at its tag. Each
    /// template is judged once.
    pub fn template(
        &self,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        element: NodeId,
        except: Option<Span>,
    ) -> Option<Runs> {
        let Some((index, function)) = completion.template(element) else {
            return Stops::Unknown.but(except);
        };
        if let Some(stops) = self.templates.borrow().get(&index) {
            return stops.but(except);
        }
        let contextual = Oracle {
            contextual: true,
            ..*oracle
        };
        let oracle = match function.and_then(|function| self.chains.entry(function)) {
            Some(Entry::ExportedFunction) => &contextual,
            _ => oracle,
        };
        let chain = |function: FnId| self.chains.via[function.index()];
        let stops = oracle.template(completion, index, Some(&chain), ask);
        let answer = stops.but(except);
        self.templates.borrow_mut().insert(index, stops);
        answer
    }

    /// Fact M6's piece P2 (`crate::effects::Oracle::after`, its module documentation): `None`
    /// when, once the template holding the native element `element` is created, nothing
    /// evaluated after it in the function holding it, nor after the site in each function on
    /// every way up to an entry, may complete abruptly, and each of them returns a value the
    /// renderer takes as is: its owner stays alive, so its effect computes again on a change.
    /// The first step found not proven otherwise, or an empty span where nothing is known.
    pub fn survives(
        &self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        element: NodeId,
    ) -> Option<Runs> {
        let Some((index, Some(function))) = completion.template(element) else {
            return Some(unknown());
        };
        if let Some(known) = self.survival.borrow().get(&index) {
            return known.clone();
        }
        if let Some(stop) = self
            .effects
            .get_or_init(|| oracle.effects(completion, ask))
            .clone()
        {
            return Some(stop);
        }
        let root = completion.template_root(index);
        let answer = oracle
            .after(
                completion,
                function,
                completion.jsx_start(root),
                root,
                None,
                ask,
            )
            .or_else(|| self.callers(calls, completion, oracle, ask, function, 0));
        self.survival.borrow_mut().insert(index, answer.clone());
        answer
    }

    /// Whether every site that may run `function` survives it, recursively up to an entry
    /// ([`Executes::survives`]): `None` when proven. Kept per function.
    fn callers(
        &self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        function: FnId,
        depth: u32,
    ) -> Option<Runs> {
        if function == FnId::MODULE {
            return None;
        }
        if let Some(known) = self.callers.borrow().get(&function) {
            return known.clone();
        }
        if depth > 64 {
            return Some(unknown());
        }
        // A cycle, or a way up that reaches the function again: not proven.
        self.callers.borrow_mut().insert(function, Some(unknown()));
        let answer = (|| {
            let info = calls.get(function);
            match info.escape {
                // Every way it runs is one of its sites (none: it never runs).
                None => {}
                // The importer rendering it is the lifetime premise.
                Some(Escape::Exported)
                    if calls.exported_only(function)
                        && self.chains.entry(function) == Some(Entry::ExportedComponent) => {}
                _ => return Some(unknown()),
            }
            for site in calls.sites(function) {
                solid_kernel::work::tick();
                let end = completion.site_end(site);
                let own = match site.kind {
                    SiteKind::Call => Some(site.span),
                    SiteKind::Callback(Role::Render) => completion.tag(site.span.start, end),
                    _ => return Some(unknown()),
                };
                if own.is_none() || site.props || completion.deferred(site.span) {
                    return Some(unknown());
                }
                let evaluated = Span::new(site.span.start, end);
                if let Some(stop) = oracle.after(
                    completion,
                    site.from,
                    completion.jsx_start(evaluated),
                    evaluated,
                    own,
                    ask,
                ) {
                    return Some(stop);
                }
                if let Some(stop) =
                    self.callers(calls, completion, oracle, ask, site.from, depth + 1)
                {
                    return Some(stop);
                }
            }
            None
        })();
        self.callers.borrow_mut().insert(function, answer.clone());
        answer
    }

    /// Whether `function` is created at least once (the expression that creates it is
    /// evaluated, or the declaration is reached): the node that creates it, at its place in
    /// the code holding it, runs ([`Executes::of`]'s points 1–3 there, the holder's invocation
    /// included). A declaration counts at its place: it is created earlier, at the entry of
    /// its scope, so the answer is never wrong, only missed. A class member, the class's
    /// (`Kind::Class`: not proven): `Unknown`. The module is loaded by the build: `Proven`.
    /// Whether it is then invoked is [`Executes::of`]'s question at a node of its own code.
    pub fn created(
        &self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        function: FnId,
    ) -> Exec {
        let info = calls.get(function);
        let Some(holder) = info.parent else {
            return Exec::Proven;
        };
        if calls.get(holder).kind == FunctionKind::Class {
            return Exec::Unknown(Why::Invoked(holder));
        }
        self.at(calls, completion, oracle, holder, info.span, false)
    }

    /// Whether the node at `span` in `function`'s own code runs; `anchored`: a pattern at
    /// its [`Completion::anchor`] (it is not reordered there).
    fn at(
        &self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        function: FnId,
        span: Span,
        anchored: bool,
    ) -> Exec {
        if completion.erased(span) {
            return Exec::Unknown(Why::Erased);
        }
        if !self.chains.reached(function) {
            return Exec::Unknown(Why::Invoked(function));
        }
        let admits = |tag: u32| self.woken.contains(&tag);
        let woken = Woken {
            woken: &admits,
            excusal: &self.excusal,
        };
        let run = (oracle.reach)(span);
        if !runs(run, completion, span, &woken) {
            return Exec::Unknown(Why::Reach(run));
        }
        // Fact M6, P4: in an insert container of the client build's template, judged there.
        let inserted = if completion.deferred_unless(span, &admits, &self.excusal) {
            match self
                .chains
                .inserted(completion, oracle, self.ask, function, span)
            {
                Some(true) => true,
                _ => return Exec::Unknown(Why::Deferred),
            }
        } else {
            false
        };
        if completion.looped_in(calls, function, span.start) {
            return Exec::Unknown(Why::Looped);
        }
        if !anchored && completion.reordered(span) {
            return Exec::Unknown(Why::Reordered);
        }
        if inserted {
            return Exec::Proven;
        }
        match self.chains.first_at(completion, function, span) {
            Some(runs) if before(runs.span, span) => Exec::Unknown(Why::Abrupt(runs.clone())),
            _ => Exec::Proven,
        }
    }
}

/// Which of `spans` (each a node of `program`, at any depth) the client build proves to run,
/// [`Executes::of`]'s answer with root callbacks entered ([`Entries::roots`]) and nothing the
/// host attests (each of [`crate::effects::Attests`] off: no premise beyond the module's own
/// code). A host's walk over many modules asks it of a module's root calls alone (review 6 of
/// lane B, R6-B5: a `render` after a `throw`, a `break` out of its block, is not reached; the
/// local component path asks the same chains). Every answer is `false` where the module's call
/// graph is opaque.
pub fn proven_in_client(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &oxc_semantic::Scoping,
    spans: &[Span],
) -> Vec<bool> {
    let imports = crate::Imports::find(program);
    let calls = Calls::find(program, scoping, &imports, crate::calls::Host::SOLID);
    if calls.opaque() {
        return vec![false; spans.len()];
    }
    let modes = crate::modes::Modes::find(program, scoping, &imports, None);
    let intrinsics = crate::intrinsics::Intrinsics::find(program, scoping);
    let completion = Completion::of(
        program,
        scoping,
        &calls,
        &imports,
        &crate::JsxFacts::default(),
        crate::effects::Attests::default(),
        &|group| intrinsics.intact(group),
    );
    completion.vouch_renders(&|group| intrinsics.intact(group));
    let shapes = crate::components::ComponentShapes::find_used(program, &calls);
    let context = crate::effects::Context::default();
    let ready = |symbol| imports.from_solid(symbol);
    let reach = |span| modes.of(span).client;
    let oracle = Oracle {
        scoping,
        context: &context,
        reach: &reach,
        ready: &ready,
        foreign: &|_| false,
        sealed: &|| false,
        suspends: false,
        allow: None,
        contextual: false,
        flushing: false,
        loaded: false,
    };
    let ask = Ask {
        builds: crate::effects::Builds::Client,
        suspends: false,
    };
    let executes = Executes::find_with(
        &calls,
        &completion,
        &oracle,
        ask,
        &|node| shapes.contains(node),
        Entries {
            roots: true,
            ..Entries::default()
        },
        &|_| false,
    );
    spans
        .iter()
        .map(|span| executes.of(&calls, &completion, &oracle, *span) == Exec::Proven)
        .collect()
}
