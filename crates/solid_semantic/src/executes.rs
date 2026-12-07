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
//!      cycle reaching an import before its module initialized it. The importer's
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
//!        list does not prove, so that rules out a sibling's throw too.
//!
//!      Out of such a callback only direct calls are followed, and its chain is judged in an
//!      effect callback's context ([`Oracle::contextual`]: no primitive completes there).
//!      Premise gaps: an importer rendering the component in a transition, or behind a
//!      `Loading` boundary whose fallback never reveals, or disposing of it before the flush;
//!      another export of the module the importer renders first, whose queued code throws;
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
//!      loop gets to it (`Completion::vouch_event_loop`): the module's code ends (fact
//!      Starvation: no loop it does not prove ends, no cycle, no flush re-run, no host loop),
//!      and nothing the module shows may cancel it where F4 leaves the value to the premise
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
//!    children, a native element's expression container: `Completion::deferred`), and not in
//!    a loop or a `catch` clause of its own function (`Completion::looped`: zero runs), and not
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
use rustc_hash::FxHashMap;

use crate::calls::{
    Calls, Escape, FnId, FunctionKind, PrimitiveCall, Rendered, Role, Site, SiteKind,
    SolidPrimitive,
};
use crate::effects::{Ask, Blame, Builds, Completion, Oracle, Registration, Runs, Stops, before};
use crate::modes::Run;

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
        self.via[function.index()] = via;
        self.entry[function.index()] = Some(entry);
        let contextual = Oracle {
            contextual: true,
            ..*oracle
        };
        let oracle = if matches!(entry, Entry::ExportedFunction | Entry::Settled) {
            &contextual
        } else {
            oracle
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
            for site in calls.sites_from(function) {
                solid_kernel::work::tick();
                let to = site.to;
                // A site in erased code (#331) invokes nothing.
                if self.reached[to.index()]
                    || completion.generator(to)
                    || completion.erased(site.span)
                    || (settled && site.kind != SiteKind::Call)
                    || !accept(site)
                {
                    continue;
                }
                let evaluated = Span::new(site.span.start, completion.site_end(site));
                if self
                    .first_at(completion, function, evaluated)
                    .is_some_and(|first| before(first.span, evaluated))
                    || completion.looped(calls, site.span.start)
                    || completion.reordered(site.span)
                    || (oracle.reach)(site.span) != Run::Runs
                {
                    continue;
                }
                self.enter(
                    to,
                    Some((function, site.span.start)),
                    completion,
                    oracle,
                    ask,
                );
                stack.append(&mut self.pending);
            }
        }
    }

    /// Whether `function` was reached.
    pub fn reached(&self, function: FnId) -> bool {
        self.reached[function.index()]
    }

    /// The entry the chain that reached `function` starts from; `None` where it was not
    /// reached.
    pub fn entry(&self, function: FnId) -> Option<Entry> {
        self.entry[function.index()]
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

    /// Fact F1-Q (module documentation, point 1): enters, in the client build, the callbacks of
    /// the registrations F1-T proves return ([`Completion::registrations`]) whose call runs
    /// and returns where it is written, as [`Entry::Timer`] chains from the call, then follows
    /// them as `accept` admits; again, until none is left, for a registration a callback holds.
    /// Each registration is read once, when its function is reached: linear in them.
    /// Nothing outside the client build, nor where the caller did not vouch that the event loop
    /// gets to a registered callback ([`Completion::vouch_event_loop`]).
    pub fn enter_timers(
        &mut self,
        calls: &Calls,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        accept: &dyn Fn(&Site) -> bool,
    ) {
        if ask.builds != Builds::Client || !completion.event_loop() {
            return;
        }
        // Each function's registrations, in source order; a function's are read once it is
        // reached (in the order the chains reach them), so each registration is read once.
        let mut held: FxHashMap<FnId, Vec<&Registration>> = FxHashMap::default();
        for registration in completion.registrations() {
            if registration.fires {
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
            self.spread(calls, completion, oracle, ask, accept);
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
                    if self.entry(current) != Some(Entry::ExportedComponent) {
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

/// The compute function a proven primitive call runs when it is created, in both builds: a
/// `createMemo(fn)`'s, a `createEffect(fn, effect)`'s or a `createRenderEffect(fn, effect)`'s,
/// with no options argument (a `lazy` memo runs when read; a throwing option, given or
/// inherited, stops the call). Solid 2.0.4's `server.js` computes a memo with no options, and
/// either effect, at creation too.
pub fn computes_at_creation(call: &PrimitiveCall) -> bool {
    match call.primitive {
        SolidPrimitive::CreateMemo => call.arity == Some(1),
        SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect => call.arity == Some(2),
        _ => false,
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
        // The exported components, once the module's own code completes: as far as this module
        // shows, what other modules' code does at its top level aside (ruling L).
        let loaded = chains.first(FnId::MODULE).is_none()
            || oracle
                .first_abrupt_loaded(completion, FnId::MODULE, Some(&|_| None), ask)
                .is_none();
        // An importer renders it through `createComponent` (F4: `Completion::renders`).
        if loaded && completion.renders() {
            for id in calls.ids() {
                solid_kernel::work::tick();
                let info = calls.get(id);
                if !(info.kind == FunctionKind::Function
                    && info.escape == Some(Escape::Exported)
                    // `Escape` keeps the first reason: a binding written too (`App = …`, here
                    // or in a function of the module) is not what importers render or call.
                    && calls.plainly_bound(id)
                    && !info.deferred
                    && !info.derived)
                {
                    continue;
                }
                // The component test, then ruling E's entry for every other one, where the
                // reader opts in: the same conditions, the component test aside.
                let entry = if info.node.is_some_and(component) {
                    Entry::ExportedComponent
                } else if entries.exported_functions {
                    Entry::ExportedFunction
                } else {
                    continue;
                };
                chains.enter_entry(id, entry, completion, oracle, ask);
            }
        }
        let computes: FxHashMap<FnId, NodeId> = calls
            .callbacks()
            .filter(|(_, role, _)| *role == Role::Compute)
            .map(|(function, _, call)| (function, call))
            .collect();
        let default = |site: &Site| {
            let to = calls.get(site.to);
            if to.kind != FunctionKind::Function
                || to.deferred
                || to.derived
                || completion.deferred(site.span)
            {
                return false;
            }
            match site.kind {
                SiteKind::Callback(Role::Render) => to.escape.is_none() && completion.renders(),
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
        chains.spread(calls, completion, oracle, ask, &accept);
        if ask.builds == Builds::Client {
            Self::settled(&mut chains, calls, completion, oracle, ask);
            chains.spread(calls, completion, oracle, ask, &accept);
            chains.enter_timers(calls, completion, oracle, ask, &accept);
        }
        Executes {
            chains,
            templates: Default::default(),
            callers: Default::default(),
            survival: Default::default(),
            effects: Default::default(),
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
        let run = (oracle.reach)(span);
        if run != Run::Runs {
            return Exec::Unknown(Why::Reach(run));
        }
        if completion.deferred(span) {
            return Exec::Unknown(Why::Deferred);
        }
        if completion.looped_in(calls, function, span.start) {
            return Exec::Unknown(Why::Looped);
        }
        if !anchored && completion.reordered(span) {
            return Exec::Unknown(Why::Reordered);
        }
        match self.chains.first_at(completion, function, span) {
            Some(runs) if before(runs.span, span) => Exec::Unknown(Why::Abrupt(runs.clone())),
            _ => Exec::Proven,
        }
    }
}
