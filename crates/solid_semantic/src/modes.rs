//! Mode reachability (FACTS.md M): does a node run in the client build, in the server build, in
//! both or in neither.
//!
//! **Question.** For a node of the module, in each build (the client's: Solid's browser
//! entries; the server's: its server entries), whether it runs when control reaches the start
//! of its function's body (or the module's).
//!
//! **Answer.** [`Reach`] `{ client, server }`, each a [`Run`]:
//!
//! - [`Run::Never`]: proven never to run in that build: a condition before it that the facts
//!   fold in that build rules it out, or it follows a `return`, `throw`, `break` or `continue`
//!   in every way control reaches it, or it is in the body of a function declaration nothing
//!   references (neither exported, nor seen by a direct `eval`, nor in a file that may be a
//!   classic script: there a top-level one is global, one in a block is also a `var` of the
//!   function around it, and nothing is claimed).
//! - [`Run::Runs`]: every condition on the way to it folds in its favour in that build, so it
//!   runs whenever its function's body runs to it. It claims nothing the call graph or the
//!   runtime decides: that its function is called, that a loop before it ends, or that a call
//!   before it returns.
//! - [`Run::Unknown`], always with its reason ([`Why`]): [`Why::Data`] when the first condition
//!   the facts do not decide tests runtime data that this module's environment reads do not
//!   reach (it may run in that build when the data allows; another module's data is not
//!   followed); [`Why::Environment`] when that condition reads the environment;
//!   [`Why::Entangled`] when it is runtime data in a module where the environment reaches
//!   state the facts do not follow; [`Why::Component`] when every condition the facts do not
//!   decide is a component element's (its props and children run when the component reads
//!   them); [`Why::Builtins`] when the condition folds only through a built-in a program may
//!   replace; [`Why::TooDeep`] for a module nested deeper than [`MAX_DEPTH`].
//!
//! A rule that needs "runs" is silent on `Unknown`; one whose premise is "not excluded by the
//! build" may read [`Run::possible`], which counts [`Why::Data`] as possible. A question about
//! the build's output rather than the run (does a build that drops unused code keep it?) may
//! read [`Run::kept`], which also counts [`Why::Component`] in an entangled module: whether a
//! component reads its props is the runtime's, and no build folds it. Whether a function
//! is called at all is the call graph's: [`crate::called`] adds `Never` where every site that
//! runs a function never runs in a build (`solid_check`'s `CheckCx::reach` composes the two).
//!
//! # The confident core
//!
//! **Conditions.** Each condition is folded by the constants ([`crate::values`]) in each build:
//! `if`, `?:`, `&&`, `||`, `??`, `while`, `do … while`, `for`, a `switch`'s discriminant against
//! its case tests (strict equality), an optional chain's object (`a?.b(c)`: `c` runs when `a`
//! is not nullish), a default's absence (a parameter's or a pattern's default is data). When
//! the constants are opaque (a classic script, `eval`), literal tests still fold (`false`,
//! `0`, `""`, `null`, `void x`, `!lit`, a regular expression, array or object literal).
//!
//! A fold is a proof only when nothing a program can change stands behind it. The constants
//! fold a few built-ins in a realm that kept them (`String(x)`, `.trim()`, `.join()`,
//! `.filter(Boolean)`, an array converted by an operator or a template:
//! [`Values::relies_on_builtins`]); a module, or any other script of the page, may replace
//! `globalThis.String` or `Array.prototype.join`, so a condition that folds through one, or
//! through a `const` that does, is [`Why::Builtins`], never `Never` nor `Runs` (sol-pr76 §3).
//! What stays: literals, operators on primitives, `typeof`, a string's or an array's `length`,
//! the globals nobody can write (`undefined`, `NaN`, `Infinity`), a `const` nothing writes.
//!
//! **What a build fixes**, bound through [`Outside`]:
//!
//! - `isServer` imported (by name) from `@solidjs/web`: `false` in the client build, `true` in
//!   the server build (Solid 2.0.4's `web.js` and `server.js`, chosen by the package's `browser`
//!   and server conditions). So is `web.isServer` of a namespace import of `@solidjs/web` (no
//!   optional link), and an import the host proves is that `isServer` re-exported through named
//!   re-exports ([`Outside::reexports_is_server`]). From any other module it is not folded.
//! - `window` and `document`, read where no binding declares them: objects in the client
//!   build, which renders into a browser document. Not folded in the server build: the
//!   runtime may define them (a DOM shim, Deno 1's `window`), and the compile, whose
//!   server-function check reads these answers, does not know the runtime. Except `document`
//!   under [`ServerDom::Absent`] (ruling U, a premise the caller takes): absent in the server
//!   build, so `typeof document` is `"undefined"` there.
//! - `import.meta.env.SSR` (`true` in the server build, `false` in the client build) only
//!   where the host attests Vite replaces it so ([`MetaEnv`]: `RenderConfig::vite_env`), and
//!   `import.meta.env.DEV`/`PROD` only where it also knows `dev`; written as a static member
//!   with no optional link (research 2.10: an unattested flag is never a default).
//! - Nothing else: any other `import.meta.env.*`, `process.env.*` and the other host globals
//!   are not folded (the bundler that would replace them is not known), and a condition reading
//!   them is [`Why::Environment`].
//!
//! **Control flow.** Statement lists in order: after a statement that completes abruptly in a
//! build (`return`, `throw`, `break`, `continue`, a block or `if` whose every way out does, a
//! loop or labelled statement left only by its `break`s, a `try` whose `finally` does) the rest
//! of the list never runs in that build, except function declarations, which are hoisted and
//! keep the reach of the list's start: of the `switch`'s start for one declared in a case (it is
//! created with the `switch`'s scope, and any case may call it; sol-pr76 §2). A case's test has
//! the reach of no earlier case having matched, whatever its own case's is (§1). A jump out of
//! a `try` with a `finally` goes on only where the finalizer ends normally: its `return`,
//! `throw` or jump overrides it (§6), through every finalizer the jump leaves. What follows a
//! `for … in`/`of` whose body leaves for somewhere else (a `return`, a `throw`, a jump past the
//! loop) is data. A function's body runs with the reach of the place the
//! function is created; a `catch` runs on a throw (data); a `for … in`/`of` body is data; so are
//! a component element's props and children (`<Show when={…}>{x}</Show>`: the component decides
//! whether and when it reads them; [`Why::Component`], below every other undecided condition
//! on the way, but a `<Show>` `lowerShow` may rewrite into a ternary, which is data), while a
//! native element's run where the element is created. A native element's `children` attribute
//! it does not render (#355, `crate::jsx::unrendered_children_attributes`: beside JSX children
//! that render something, or shadowed by a later valued one, on an element without a spread)
//! is dropped unevaluated by every build of Solid's transform, as a void element's children are
//! by the DOM and SSR ones (#282): never `Runs`, the build's ([`Why::Environment`], a `Never`
//! inside kept); with literal control flow read, where Solid's transform is proven to compile
//! the module, `Never`. So is a component's `ref` that is no ref target
//! (`crate::jsx::dropped_component_refs`: not a function, an array, a call, `this`, an
//! identifier or a member, `ref={<b />}`, `ref={c ? a : b}`), which every build drops
//! unevaluated, spread or not. A native element's `ref` beside a spread whose evaluation calls
//! nothing (`crate::jsx::server_dropped_refs`) is dropped by the server build alone: its
//! server reach is `Never` there, or the build's ([`Why::Environment`]), its client's as is.
//!
//! **Server functions** ([`Modes::find_extracted`] only: every other constructor reads none).
//! A function the host's server-function pass extracts (its own sites, the caller's) is not
//! run where it is created: the client build replaces it with a reference that fetches, so its
//! parameters and body never run there; the server build registers it and runs its body
//! whenever a reference from either build is called (registering runs nothing: ruling R). Its
//! parameters and body start `Never` in the client build and, in the server build, with the
//! join of its creation's reach in both builds: `Runs` where either build creates it whenever
//! its holder runs to it, `Never` where neither does (no reference exists to call it). Its
//! head (an arrow's own start, `async function name`) keeps the creation's reach. A function
//! held in its body takes the body's reach, at any depth. Without it (the pass's own view of
//! the module, [`Modes::find`]), the body takes the creation's reach as any function's does.
//!
//! The view with the sites read takes the creation view's entanglement (below): a write in an
//! extracted body is otherwise always at a reach that differs between the builds (`Never` in
//! the client's), which would entangle every module with a server function that writes even a
//! local of its own. So outside the extracted bodies the two views answer the same. A write in
//! an extracted body to state outside it (a module binding the server's body changes) is a
//! build correlation the creation view does not see either (it reads the body as run where it
//! is created): a limit of both views, not of this one alone.
//!
//! **Environment reach.** A first walk follows where the module's environment reads go
//! (`isServer` from any Solid module or re-exported, a namespace member of one, static or
//! computed, `typeof` or a read of a host global, `import.meta.env`, `process`), through
//! operators and `const` bindings: a condition
//! they reach is [`Why::Environment`] when it does not fold. If one reaches anything else (an
//! argument, a `let`, a return, a property, JSX), or code whose reach differs between the builds
//! writes a binding or a property (an assignment, an update, a `delete`, a `var` initialized),
//! data conditions may depend on the build through state the facts do not follow: the module is
//! entangled, and each of its data conditions is [`Why::Entangled`] (a component element's is
//! [`Why::Component`], entangled). A call made in only one
//! build is not followed (what it changes is the callee's), nor is another module's state.
//!
//! **Literal control flow** ([`Modes::find_with_control`] only: [`Modes::find_with`]'s answers
//! keep a component element's parts [`Why::Component`]). For a JSX element the caller proves
//! renders one of Solid 2.0.4's components (its identity under the host, in a module Solid's
//! transform compiles), with no spread attribute, where its only `when` or `each` is a literal
//! (`false`, `null`, `0`, `""`, `undefined` unbound, `void x`, `!lit`, `[]`; a `when` with no
//! value is `true`), in both builds, development and production (`solid-js`'s `Show`, `Switch`,
//! `Match` and `For`, client and server entries; a `<Show>` `lowerShow` rewrites is
//! `when ? children : fallback`, the same), some parts are never read:
//!
//! - `<Show when={falsy}>`: its children (JSX children and a `children` attribute): `Show`
//!   reads `children` only in its memo's truthy branch. Its `fallback` is read.
//! - `<Show when={truthy}>`: its `fallback` attribute (read only in the falsy branch).
//! - `<Match when={falsy}>` written directly among the JSX children of a proven `Switch` with
//!   no `children` attribute: its children (`Switch` reads a `Match`'s `children` only once its
//!   `when` is selected). A `Match` anywhere else hands its props to whoever holds the element,
//!   which may read them.
//! - `<For each={[]}>`: a function literal written as its child (`{(row) => …}`, or the
//!   `children` attribute) is never called: `mapArray` calls it once per item.
//!
//! A part never read is dead only where Solid's transform puts it behind a getter, which runs
//! when the component reads the prop: a prop whose value is dynamic by the compiler's own test
//! (the module's [`JsxFacts`], Babel's `isDynamic` with `checkMember` and `checkTags`), the
//! JSX children when two or more are kept or the one kept is an element, a fragment or a
//! dynamic expression (DOM and SSR alike). A value passed as it is (a literal, an identifier,
//! an assignment, `x++`, `new F()`, a function literal) is evaluated where the props object is
//! built, whatever the component reads: it keeps its reach, and only a function literal's
//! parameters and body are dead (it is created, never called), as a `<For each={[]}>`'s
//! callback's are (any other child of a `For` is created when it reads `children`).
//!
//! The answers are the parts' own: what a function written there calls is the call graph's
//! ([`crate::called`] on these answers).
//!
//! **Slots a local component never reads** ([`Modes::find_dead`] with [`Dead::unread`] only,
//! research D3). Under the same transform, for a component element with no spread attribute
//! whose tag is a plain identifier, where the caller proves the component its binding always
//! holds never reads the prop `key` of the props object a render site builds (`solid_check`'s
//! `CheckCx::prop_unread`): its JSX children and `children` attribute (`key` `children`), and
//! each other attribute but a namespaced one and `ref` (the transform applies a component's
//! `ref` where the element is built), are parts never read, under the same getter condition: a
//! dynamic value is dead, a function literal passed as it is has only its parameters and body
//! dead, any other value runs where the element is built. Under SSR `hoistProps` (on by
//! default) a getter reads the bindings it closes over off its props object, which the tag
//! fills when it builds it: the values are read there, the getter's own code still never runs.
//!
//! **An empty array's callback** ([`Modes::find_dead`] with [`Dead::arrays`] only, research
//! D4). A call of `every`, `filter`, `find`, `findIndex`, `findLast`, `findLastIndex`,
//! `flatMap`, `forEach`, `map`, `some`, `sort` or `toSorted` (and `reduce` or `reduceRight`
//! given an initial value: without one they throw) on an empty array literal (`[]`, through
//! parentheses and TypeScript's wrappers; not a hole, `[,]`) never calls its first argument,
//! given `Array.prototype` intact in the module (F4, the caller's): a function literal written
//! there has its parameters and body dead, created and never called.
//!
//! **Certain throws** ([`Modes::find_dead`] only, research D2). A step that certainly throws
//! ends the path like a `throw`: what follows it straight-line in its own function never runs,
//! and the existing control flow says where that ends (a `catch` runs on a throw, as data; an
//! arm, a callback, a loop body that may not run keep their own). The steps, each read once its
//! operands are evaluated:
//!
//! - a member read, not optional, of the literal `null` or of `undefined` no binding declares
//!   (`null.x`, `null[k]`, under `void`, `typeof` or `delete` too; `null?.x` does not throw).
//!   A premise: no optimizer of the build deletes the read (Rolldown's, Oxc's and esbuild's
//!   defaults keep it; Rollup's or Rolldown's `treeshake.propertyReadSideEffects: false` and
//!   terser's `pure_getters`, both opt-in, do not). Not read where the host says the build may
//!   ([`Dead::nullish_reads`]: `RenderConfig::property_reads_kept` known `false`);
//! - a member read, not optional, of a binding in its temporal dead zone (`u.x; let u = {}`,
//!   under `void` or `typeof` too, not under `delete`): a `let` or `const` with no
//!   initializer, `null` or an object literal (any other value some minifier folds into the
//!   read and deletes it: [`Walk::late_variables`]), not `declare`d, merged with nothing
//!   hoisted, in no namespace (whose exports are lowered to properties), declared in no loop of
//!   its function (a build lowering `let` to `var`, TypeScript's or Babel's ES5 output, keeps
//!   one `var` across the iterations, so a read the first iteration skips finds the previous
//!   value: [`Walk::in_loop`]), and written before the binding's name in the own code of the
//!   function (or the program) whose scope holds it. Each entry of that scope runs the read
//!   before the declaration: no jump goes back within one entry, a `switch`'s cases run in the
//!   order written, and a function in between (where it is called is not followed) or a
//!   class's code (not read) leaves it out. On the premise of a member read of `null` (read
//!   only where [`Dead::nullish_reads`] is) and in no module `eval` makes opaque
//!   ([`Dead::tdz`]): Vite 8's default build (Rolldown and Oxc's minifier), esbuild's, terser's
//!   and SWC's minifiers keep every such read (held on their output, 2026-12-08), and a
//!   binding a build lowers to `var` is `undefined` there, whose member read throws as well.
//!   Read in the second walk only: the first does not record a function whose code such a
//!   read ends;
//! - a call, not optional, not marked `/*#__PURE__*/`, of a function literal (an IIFE) or of a
//!   binding the caller proves always holds one function ([`Dead::bound`]), neither `async` nor
//!   a generator nor marked `/*#__NO_SIDE_EFFECTS__*/` nor holding a directive but
//!   `"use strict"` (a pass may leave a stub in its place; terser and Vite 8's default build
//!   delete such a call whose value is unused, throw and all, held 2026-12-08), whose own
//!   code never completes normally in that build: the end of its body is `Never` there, and no
//!   `return` may run. Its own code only: a first walk records it, with no call read (one
//!   level, so the answer never depends on which function the walk meets first);
//! - under Solid's transform ([`Dead::control`]), a component element whose tag names such a
//!   binding: the transform calls the component where the element is built
//!   (`createComponent`, which calls it at once in every build). Among the children of one
//!   JSX element or fragment, the component elements after it are never built either: the
//!   transform builds a list's component children in order, each as an eager argument (DOM
//!   `insert(el, createComponent(…))`, SSR `escape(createComponent(…))`, a component's
//!   `children` an array in one getter).
//!
//! A step in the arguments of a call of `console`'s method (`console.log(boom())`) is read
//! only where [`Dead::console_calls`] is: terser's `drop_console`, esbuild's and Oxc's
//! `drop: ["console"]` (`dropConsole`) delete the call, arguments and all, so the code after
//! it runs in that build.
//!
//! No step is read where the code is not evaluated with the code around it: in JSX (the
//! transform moves its parts into getters and effects), in a class's instance fields (run at
//! construction) and decorators (see "Class definitions"), in a destructuring pattern or a `for … in`/`of` target (evaluated after the
//! value, though written first); an arm keeps the reach it started with. [`Modes::load`] is the
//! reach at the module body's end: `Never` in a build where it never completes, so that nothing
//! imports the module ([`crate::called`] then counts an export as no way to run, the converse
//! of ruling L, only where the caller proves nothing reads its bindings once its body fails:
//! no import cycle, [`crate::imports::acyclic`], and a loader that rethrows a failed module to
//! every later import). In a classic script nothing is read.
//!
//! **Class definitions** (every walk; [`Defining`]). A class not `declare`d runs, where it is
//! written, the computed keys of its fields and then its static initializers and static blocks
//! in the order written. The computed key of each field with an initializer (not abstract, not
//! `declare`d) starts from where the class is defined; each static initializer and static block
//! from where the previous one ends; what follows the class from where all of them end (a
//! certain throw in any of them: never). Their certain throws are read as the code around the
//! class, but a read in a temporal dead zone (a class lowered to ES5, or a minifier's view of
//! one, is not held). Held on the output of TypeScript (with and without
//! `useDefineForClassFields`, ES5 to ESNext, legacy decorators), esbuild, Babel (ES5, loose or
//! not), SWC (ES5 to ES2022) and Oxc's transform, each alone and then minified by terser,
//! esbuild, Oxc's minifier and SWC's (2026-12-08): every one throws at the definition (static
//! fields are assigned right after the class, an instance field's computed key is hoisted into
//! a temporary evaluated there). Not read: an instance field's initializer (run at
//! construction), a field's key with no initializer (Babel's TypeScript preset, which
//! vite-plugin-solid runs, drops the field, key and all, unless `allowDeclareFields`), an accessor (`accessor x`), a decorator (TypeScript's legacy
//! decorators run after the class), the heritage and a method's computed key (Babel's and SWC's
//! ES5 output pass them into a class IIFE marked `/*#__PURE__*/`, which a minifier deletes when
//! the class is unused, throw and all). The keys are not ordered among themselves (Babel hoists
//! an instance field's key above the class). A method body runs with the reach of where the
//! class is defined.
//!
//! **Unmounted templates** ([`Modes::find_dead`] under Solid's transform only,
//! [`Modes::unmounted`]). A template is a native element and the native elements written
//! directly among its children, down through each (not a component's children, not an element
//! in an expression container: each its own template). The transform evaluates every insert of
//! a template where it builds the template, before it returns its root: DOM `insert(el, boom)`
//! creates a render effect whose first run is synchronous, SSR `ssr(tmpl, escape(boom()))`
//! calls it as an argument. Where an insert certainly throws in a build (an expression child
//! whose own step is a certain throw above, `{boom()}`, or a component child whose tag names a
//! function that never returns), the template is in no output there (Solid 2.0.4, held by
//! `solid_equiv/tests/jsx_no_script_url.rs`):
//!
//! - the client: with no error boundary above, the render effect's throw halts the system and
//!   propagates out of the template's code; with one, the throw is routed to it at once and it
//!   shows its fallback in place of everything under it, the template included;
//! - the server: the call throws out of the `ssr` call, so the markup is the boundary's
//!   fallback, or none.
//!
//! Its nodes are then never in the document, unless code obtains them: each native element of
//! the template is unmounted only where none may hand out its nodes or run code while it is
//! detached (a `ref`, a spread, a `use:` directive, an event handler of any spelling, a custom
//! element or `is`, `innerHTML`). A premise: under a boundary the client returns the template
//! as usual, and only Solid's render mounts what a function returns (code that appends a
//! component's returned nodes itself, `document.body.append(App())`, would mount it).
//!
//! Three kinds of step hold only on a premise about the build: a member read of `null` or
//! `undefined` (an optimizer told that property reads have no effect deletes it), one in a
//! temporal dead zone (held on the output of the builds tested only), and any step in a
//! `console` call's arguments (an optimizer told to drop `console` deletes the call). The
//! answers say whether one was read anywhere ([`Modes::premised`], both walks): a caller that needs steps every build
//! keeps (`solid_check`'s `CheckCx::dead_in_every_build`) reads the module again without them
//! only where one was, and the answers are otherwise the same.
//!
//! A bare read of a binding in its temporal dead zone (`u;`, `typeof u;`) or a call of one
//! (`f(); const f = () => 1`) is not a step: Vite's default production build deletes the read
//! as an unused identifier and the call of a function it sees is pure, so the code after it
//! runs in the built output; nor is a member read of a primitive `const` (`w.length; const w =
//! "abc"`), which it inlines before deleting the read, nor one of an array, a function, an
//! arrow or a class (SWC's minifier and terser's delete some: [`Walk::late_variables`]).
//!
//! **Overriding finalizers** ([`Modes::finally_overrides`], every walk). A `try` statement's
//! finalizer runs however its block and its handler end, and where it ends other than
//! normally (a `return`, a `throw`, a jump out, a certain throw with [`Modes::find_dead`]),
//! that ending replaces theirs: `try { return a } finally { return b }` returns `b`. The walk
//! records each `try` whose finalizer holds, in its own code and where it may run (not
//! proven never to), a `return`; a `throw` or a certain throw no `try` of the finalizer with a
//! `catch` around it catches (a `catch` whose pattern destructures the value may throw again,
//! and catches nothing); a `break` or `continue` whose target is outside it (or not found);
//! or a loop whose exit is not certain (it may never end). So a caller asking whether a
//! `return` of the block or the handler gives its function's result can withdraw. A `break`
//! of its own loop or label, a dead `return` and a caught `throw` end it normally, and so does
//! a `while` or `for` loop whose body is a `break` or holds one among its own statements, with
//! no `continue` of its own that may run (each pass reaches that `break`; `for (;;) { f();
//! break; }`). A call
//! that may throw counts as ending normally, as everywhere in this module, and so does a
//! `for…of` (it ends, as [`Walk::each`] reads it).
//!
//! # Cost
//!
//! At most two walks of the module, each node visited once, with one condition stack: no fixed
//! point, no walk per question. The scopes a direct `eval` sees are found once, each scope
//! entered once, so an unreferenced declaration is decided by one lookup (sol-pr76 §4). The environment walk runs only in a module that reads the
//! environment, and builds two more constants tables (one per build) only when one of the
//! module's reads is bound per build. Both walks stop descending past [`MAX_DEPTH`] (the shared
//! depth guard, `depth::pruned!`), so they never recurse deeper whatever the module; such a
//! module answers [`Why::TooDeep`] everywhere. The answers are kept as sorted ranges of the
//! source, queried by binary search.

use std::cell::Cell;

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::{
    node::NodeId,
    scope::{ScopeFlags, ScopeId},
    symbol::{SymbolFlags, SymbolId},
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::calls::SolidComponent;
use crate::evaluation::HOST_GLOBALS;
use crate::imports::{Import, Imports, is_solid_module};
use crate::jsx::{JsxFacts, component_child_kept, is_component_tag};
use crate::values::{Const, Global, Outside, Value, Values};

/// The deepest nesting the walks descend, in oxc AST nodes (the constants' own bound).
pub const MAX_DEPTH: usize = crate::values::MAX_DEPTH;

/// The module `isServer` is bound per build from (Solid 2.0.4).
pub const IS_SERVER_MODULE: &str = "@solidjs/web";

/// What [`Modes::find_with_control`] reads literal control flow with.
#[derive(Clone, Copy)]
pub struct LiteralControl<'a> {
    /// Which of Solid's components a JSX element (by node) renders, where that is proven, and
    /// only where Solid's transform compiles the module's JSX.
    pub component: &'a dyn Fn(NodeId) -> Option<SolidComponent>,
    /// The module's JSX facts, whose dynamic test decides which props the transform puts
    /// behind a getter.
    pub jsx: &'a JsxFacts,
    /// The host attests that the build's static marker is the one the JSX facts read
    /// (`RenderConfig::static_marker`): their dynamic test, the marker honored, is the
    /// compiler's. Otherwise any comment before a value is taken for the marker
    /// ([`Walk::deferred`]).
    pub marker_attested: bool,
}

/// What [`Modes::find_dead`] reads certain throws with (see the module documentation, "Certain
/// throws").
#[derive(Clone, Copy)]
pub struct Dead<'a> {
    /// Literal control flow, and the component tags Solid's transform calls where the element
    /// is built; `None` in a module it does not compile.
    pub control: Option<LiteralControl<'a>>,
    /// The start of the function a binding holds whenever it is called (`Calls::bound`, in a
    /// module that is not opaque); `None` for any other binding, and for one a pass may wrap
    /// (solid-refresh registers a top-level component in a development build).
    pub bound: Holds<'a>,
    /// With `control` (research D3): whether the component a tag's binding always holds never
    /// reads the prop `key` of the props object a render site builds for it (`None`: not read).
    pub unread: Option<Unread<'a>>,
    /// Whether `Array.prototype` is intact in this module (F4, research D4): asked at most
    /// once, at the first empty array literal's method call given a function literal (`None`:
    /// not read).
    pub arrays: Option<&'a dyn Fn() -> bool>,
    /// Whether a member read of `null` or `undefined` counts as a certain throw: `false` where
    /// the host says the production build may delete such a read
    /// (`RenderConfig::property_reads_kept` known `false`), the premise otherwise.
    pub nullish_reads: bool,
    /// Whether a member read of a binding in its temporal dead zone counts as a certain throw
    /// (see the module documentation, "Certain throws"): `false` in a module `eval` makes
    /// opaque. Read only with [`Dead::nullish_reads`], whose premise it shares.
    pub tdz: bool,
    /// Whether a step in the arguments of a call of a method of `console` counts (see the
    /// module documentation, "Certain throws"): a build dropping `console` deletes the call.
    pub console_calls: bool,
}

/// What else a binding of [`Throws::late`] may be: hoisted (a `var`, a function), merged with
/// a value a declaration initializes earlier (an enum, a namespace), ambient or imported.
const LATE_EXCLUDES: SymbolFlags = SymbolFlags::FunctionScopedVariable
    .union(SymbolFlags::Function)
    .union(SymbolFlags::Ambient)
    .union(SymbolFlags::Enum)
    .union(SymbolFlags::ValueModule)
    .union(SymbolFlags::Import);

/// [`Dead::bound`].
type Holds<'a> = &'a dyn Fn(SymbolId) -> Option<u32>;

/// [`Dead::unread`].
type Unread<'a> = &'a dyn Fn(SymbolId, &str) -> bool;

/// What [`Modes::find_inner`] reads beyond the mode facts: literal control flow, certain
/// throws, the slots a local component never reads and an empty array's callbacks.
#[derive(Clone, Copy, Default)]
struct Extra<'a> {
    control: Option<LiteralControl<'a>>,
    bound: Option<Holds<'a>>,
    unread: Option<Unread<'a>>,
    arrays: Option<&'a dyn Fn() -> bool>,
    /// [`Dead::nullish_reads`].
    nullish_reads: bool,
    /// [`Dead::tdz`].
    tdz: bool,
    /// [`Dead::console_calls`].
    console_calls: bool,
    /// The functions the host's server-function pass extracts, sorted
    /// ([`Modes::find_extracted`]); empty: none read.
    extracted: &'a [NodeId],
    /// With `extracted`: whether the module is entangled in the view without them
    /// ([`Modes::entangled`]), taken as this view's; `None`: the walk's own.
    entangled: Option<bool>,
}

/// The methods of `Array.prototype` that call their function argument only for an element (or
/// a pair of them, `sort`'s comparator) and never otherwise (research D4): on an empty array,
/// never. `reduce` and `reduceRight` are read apart (only with an initial value: without one
/// they throw).
const PER_ELEMENT: [&str; 12] = [
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "forEach",
    "map",
    "some",
    "sort",
    "toSorted",
];

/// The certain throws a walk reads ([`Dead`]): the first walk records which functions never
/// return, the second reads them at their calls.
struct Throws<'s> {
    bound: Holds<'s>,
    /// Each plain function's start (not `async`, not a generator), and the builds in which its
    /// own code never completes normally (a `return` that may run counts as completing).
    ends: FxHashMap<u32, [bool; 2]>,
    /// The first walk: `ends` is being recorded, and no call is read.
    first: bool,
    /// The builds in which the current function's own code may run a `return`.
    returned: [bool; 2],
    /// Inside JSX, a class, or a pattern or assignment target: evaluated later than written, or
    /// not with the code around it. No throw there is read.
    nested: u32,
    /// [`Dead::nullish_reads`].
    nullish_reads: bool,
    /// [`Dead::tdz`] (and [`Dead::nullish_reads`]).
    tdz: bool,
    /// The steps of [`Premised`] that certainly threw somewhere (`Cell`: found where a step is
    /// read, which only reads the walk).
    premised: Cell<Premised>,
    /// How many `delete` operands the walk is in: no read there is in a temporal dead zone
    /// (SWC's minifier deletes `delete u.x; const u = {}`, held 2026-12-08).
    deleting: u32,
    /// [`Dead::console_calls`].
    console_calls: bool,
    /// How many argument lists of a `console` method's call the walk is in: a step there is
    /// read only with [`Throws::console_calls`].
    consoling: u32,
    /// The `let` and `const` bindings whose value no optimizer folds into a read
    /// ([`Walk::late_variables`]): recorded by the first walk, read by the second.
    late: FxHashSet<SymbolId>,
}

/// The certain throws ([`Modes::find_dead`]) that hold only on a premise about the build (see
/// the module documentation, "Certain throws"), by kind: whether one was read anywhere in the
/// module. Where none was, reading the module without that kind gives the same answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Premised {
    /// A member read of the literal `null` or of `undefined`: a build whose optimizer is told
    /// that a property read has no effect deletes it ([`Dead::nullish_reads`]).
    pub nullish: bool,
    /// A member read of a binding in its temporal dead zone ([`Dead::tdz`]): held on the
    /// output of the builds tested only, and a build lowering `let` to `var` (an ES5 target)
    /// reads `undefined` or an earlier value there.
    pub tdz: bool,
    /// A step in the arguments of a call of a method of `console` ([`Dead::console_calls`]):
    /// a build dropping `console` deletes the call.
    pub console: bool,
}

/// Whether a node runs in one build (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    Runs,
    Never,
    Unknown(Why),
}

/// Why a [`Run`] is unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The first condition not decided (its span) tests runtime data the module's environment
    /// reads do not reach.
    Data(Span),
    /// The condition (its span) reads the environment, and does not fold in this build.
    Environment(Span),
    /// The condition (its span) tests runtime data, in a module where the environment reaches
    /// state the facts do not follow.
    Entangled(Span),
    /// Every condition not decided on the way is a component element's (`tag`: the outermost
    /// one's tag): its props and children run when the component reads them. `entangled`: in a
    /// module where the environment reaches state the facts do not follow (as
    /// [`Why::Entangled`]), so whether the component reads them may depend on the build.
    Component { tag: Span, entangled: bool },
    /// The condition (its span) folds only in a realm whose built-ins are intact (`String(x)`,
    /// `.trim()`, `.join()`, `.filter(Boolean)`, an array converted to a primitive): a program
    /// may replace them, so the fold is no proof.
    Builtins(Span),
    /// The module nests deeper than [`MAX_DEPTH`].
    TooDeep,
}

impl Run {
    /// Whether it may run in this build, as far as the build decides: `Some(true)` for
    /// [`Run::Runs`] and for [`Why::Data`] (runtime data decides), `Some(false)` for
    /// [`Run::Never`], `None` when the build may rule it out unseen.
    pub fn possible(self) -> Option<bool> {
        match self {
            Run::Runs
            | Run::Unknown(
                Why::Data(_)
                | Why::Component {
                    entangled: false, ..
                },
            ) => Some(true),
            Run::Never => Some(false),
            Run::Unknown(_) => None,
        }
    }

    /// Whether a build that drops the code it proves unused may keep it: [`Run::possible`], and
    /// a component's props and children in an entangled module too ([`Why::Component`]). The
    /// build may differ from the other in whether the component reads them, but it cannot tell
    /// whether it does: Solid's transform hands them to the component (its `createComponent`
    /// call's props, getters and functions), and no build sees through that.
    pub fn kept(self) -> Option<bool> {
        match self {
            Run::Unknown(Why::Component { .. }) => Some(true),
            other => other.possible(),
        }
    }

    /// Whether it may run in this build, for a question whose premise is "may": [`Run::Runs`],
    /// and a condition on runtime data ([`Why::Data`]), on data that may correlate with the
    /// build ([`Why::Entangled`]) or on the environment ([`Why::Environment`]: `location`,
    /// `document`, `import.meta.env`), none of which proves it never runs. `false` for
    /// [`Run::Never`], a fold that rests on replaceable built-ins and a module too deep.
    pub fn may_run(self) -> bool {
        matches!(
            self,
            Run::Runs
                | Run::Unknown(
                    Why::Data(_) | Why::Entangled(_) | Why::Environment(_) | Why::Component { .. }
                )
        )
    }

    /// The order the meet and the join follow: `Never` below anything unknown, a data
    /// condition above the other reasons, a component element's above it (any other condition
    /// on the way wins the meet), `Runs` on top.
    fn rank(self) -> u8 {
        match self {
            Run::Never => 0,
            Run::Unknown(Why::Data(_)) => 2,
            Run::Unknown(Why::Component { .. }) => 3,
            Run::Unknown(_) => 1,
            Run::Runs => 4,
        }
    }

    /// Both hold (a condition on the way): the lower; on a tie, `self`.
    fn and(self, other: Run) -> Run {
        if other.rank() < self.rank() {
            other
        } else {
            self
        }
    }

    /// Either way reaches it (two paths joining): the higher; on a tie, `self`.
    fn or(self, other: Run) -> Run {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }
}

/// Whether a node runs in each build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    pub client: Run,
    pub server: Run,
}

impl Reach {
    pub const RUNS: Reach = Reach {
        client: Run::Runs,
        server: Run::Runs,
    };
    pub const NEVER: Reach = Reach {
        client: Run::Never,
        server: Run::Never,
    };
    const TOO_DEEP: Reach = Reach {
        client: Run::Unknown(Why::TooDeep),
        server: Run::Unknown(Why::TooDeep),
    };

    /// In the build `mode`.
    pub fn of(self, mode: Mode) -> Run {
        match mode {
            Mode::Client => self.client,
            Mode::Server => self.server,
        }
    }

    fn and(self, other: Reach) -> Reach {
        Reach {
            client: self.client.and(other.client),
            server: self.server.and(other.server),
        }
    }

    fn or(self, other: Reach) -> Reach {
        Reach {
            client: self.client.or(other.client),
            server: self.server.or(other.server),
        }
    }

    /// Whether the builds may differ here: not the same kind of answer in both, or one the
    /// environment leaves unknown.
    fn depends_on_build(self) -> bool {
        let hard = |run: Run| matches!(run, Run::Unknown(Why::Environment(_)));
        std::mem::discriminant(&self.client) != std::mem::discriminant(&self.server)
            || hard(self.client)
            || hard(self.server)
    }
}

/// A build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Client,
    Server,
}

/// What the host attests the bundler replaces `import.meta.env`'s flags with (research 2.10:
/// none is assumed; a flag the host does not attest stays an environment read).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MetaEnv {
    /// `import.meta.env.SSR` is `true` in the server build and `false` in the client build
    /// (Vite's, in the builds that load Solid's server and browser entries).
    pub ssr: bool,
    /// `import.meta.env.DEV` in both builds (`PROD` is its negation).
    pub dev: Option<bool>,
}

/// What the server build's global object holds of a DOM, under a premise the caller takes
/// (research gaps-server-rules D, ruling U).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerDom {
    /// Not known: a shim, an import or the deployment may define `document` (no fold).
    #[default]
    Unknown,
    /// No `document`: the host attests that the server installs no DOM shim, unseen code
    /// installs none (ruling U), and the module itself visibly installs none
    /// ([`crate::intrinsics::Intrinsics::dom_global_intact`]). No server runtime Solid 2.0.4
    /// publishes a condition for defines it (Node, Bun, Deno, workerd). `window` and the others
    /// are not covered: Deno 1 defines `window`, and other runtimes the rest (#88).
    Absent,
}

impl MetaEnv {
    /// Whether the host attests any flag.
    fn any(self) -> bool {
        self.ssr || self.dev.is_some()
    }
}

/// The module's mode reachability (see the module documentation).
#[derive(Debug, PartialEq, Eq)]
pub struct Modes {
    /// Where each answer starts, sorted; the first at 0.
    starts: Vec<u32>,
    answers: Vec<Reach>,
    /// Each function's start and its body's (its parameters'), sorted by start: the part
    /// between (`async function name`) runs where the function is created, with no call.
    heads: Vec<(u32, u32)>,
    /// The reach at the end of the module's body ([`Modes::load`]).
    load: Reach,
    /// Whether the module is entangled ([`Modes::entangled`]).
    entangled: bool,
    /// The native elements of a template one of whose inserts certainly throws, sorted by
    /// start: (start, end, the builds) ([`Modes::unmounted`]).
    unmounted: Vec<(u32, u32, [bool; 2])>,
    /// The starts of the `try` statements whose finalizer may end other than normally, sorted
    /// ([`Modes::finally_overrides`]).
    overriding: Vec<u32>,
    /// The kinds of premised certain throw read ([`Modes::premised`]).
    premised: Premised,
}

impl Modes {
    /// The reachability of `program` (with its `scoping` and `imports`). `values`, when given,
    /// are the module's constants found with no [`Outside`] (reused when no read of the module
    /// is bound per build).
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        values: Option<&Values>,
    ) -> Modes {
        Modes::find_with(
            program,
            scoping,
            imports,
            values,
            None,
            MetaEnv::default(),
            ServerDom::Unknown,
        )
    }

    /// [`Modes::find`], with `outside` answering for the module's other imports (a project
    /// host's exported constants, [`crate::values::Exported`], and a re-exported `isServer`,
    /// [`Outside::reexports_is_server`]) in both builds, `env` the flags of `import.meta.env` the
    /// host attests, and `dom` the premise on the server's `document` ([`ServerDom`]): `values`,
    /// when given, must have been found with the same `outside`.
    pub fn find_with(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        values: Option<&Values>,
        outside: Option<&dyn Outside>,
        env: MetaEnv,
        dom: ServerDom,
    ) -> Modes {
        Modes::find_inner(
            program,
            scoping,
            imports,
            values,
            outside,
            (env, dom),
            Extra::default(),
        )
    }

    /// [`Modes::find_with`], with `extracted` (sorted) the functions the host's server-function
    /// pass extracts from the module (see the module documentation, "Server functions"): each
    /// one's parameters and body start with their own reach, not their creation's. The head of
    /// each (its own start, up to its parameters) keeps the creation's. `creation` is
    /// [`Modes::find_with`]'s answer on the same inputs (the creation view), whose entanglement
    /// this view takes: outside the extracted bodies the answers are the creation view's.
    #[allow(clippy::too_many_arguments)]
    pub fn find_extracted(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        values: Option<&Values>,
        outside: Option<&dyn Outside>,
        env: MetaEnv,
        dom: ServerDom,
        extracted: &[NodeId],
        creation: &Modes,
    ) -> Modes {
        Modes::find_inner(
            program,
            scoping,
            imports,
            values,
            outside,
            (env, dom),
            Extra {
                extracted,
                entangled: Some(creation.entangled),
                ..Extra::default()
            },
        )
    }

    /// [`Modes::find_with`], with Solid's control flow written with a literal condition read
    /// as well ([`LiteralControl`], see the module documentation, "Literal control flow"). The
    /// answers add [`Run::Never`] where such an element never reads a part; every
    /// other answer is [`Modes::find_with`]'s.
    pub fn find_with_control(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        values: Option<&Values>,
        outside: Option<&dyn Outside>,
        env: MetaEnv,
        control: LiteralControl<'_>,
    ) -> Modes {
        Modes::find_inner(
            program,
            scoping,
            imports,
            values,
            outside,
            (env, ServerDom::Unknown),
            Extra {
                control: Some(control),
                ..Extra::default()
            },
        )
    }

    /// [`Modes::find_with_control`] (where `dead.control` is given), with certain throws read
    /// as well (see the module documentation, "Certain throws"): the answers add
    /// [`Run::Never`] after one, and [`Modes::load`] is `Never` in a build whose module body
    /// never completes. Every other answer is [`Modes::find_with`]'s.
    pub fn find_dead(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        values: Option<&Values>,
        outside: Option<&dyn Outside>,
        env: MetaEnv,
        dead: Dead<'_>,
    ) -> Modes {
        // In a classic script, nothing: a binding may be written by another script.
        let module = !crate::script::is_script(program);
        Modes::find_inner(
            program,
            scoping,
            imports,
            values,
            outside,
            (env, ServerDom::Unknown),
            Extra {
                control: dead.control,
                bound: module.then_some(dead.bound),
                unread: dead.unread.filter(|_| module),
                arrays: dead.arrays,
                nullish_reads: dead.nullish_reads,
                tdz: dead.tdz,
                console_calls: dead.console_calls,
                extracted: &[],
                entangled: None,
            },
        )
    }

    /// `attested`: what the host attests of `import.meta.env`, and the premise on the server's
    /// `document`.
    fn find_inner(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        values: Option<&Values>,
        outside: Option<&dyn Outside>,
        attested: (MetaEnv, ServerDom),
        extra: Extra<'_>,
    ) -> Modes {
        let (env, dom) = attested;
        let Extra {
            control,
            bound: binding,
            unread,
            arrays,
            nullish_reads,
            tdz,
            console_calls,
            extracted,
            entangled,
        } = extra;
        // The imports another module's `isServer` is re-exported to, asked once.
        let reexported: FxHashSet<SymbolId> = match outside {
            Some(outside) => imports
                .iter()
                .filter(|(_, import)| {
                    !import.is_namespace()
                        && !is_solid_module(&import.source)
                        && outside.reexports_is_server(import)
                })
                .map(|(symbol, _)| symbol)
                .collect(),
            None => FxHashSet::default(),
        };
        let environment = !reexported.is_empty() || reads_environment(program, scoping, imports);
        let flow = if environment {
            let mut flow = Flow::new(scoping, imports, &reexported);
            walk::walk_program(&mut flow, program);
            if flow.deeper {
                return Modes::opaque();
            }
            flow.finish()
        } else {
            Environment::default()
        };
        let bound = environment
            && (!reexported.is_empty()
                || (env.any() && program.source_text.contains("import.meta"))
                || binds_per_build(scoping, imports));
        let own;
        let per_build;
        let tables = if bound {
            let client = Bound {
                server: false,
                outside,
                env,
                dom,
            };
            let server = Bound {
                server: true,
                outside,
                env,
                dom,
            };
            per_build = [
                Values::find(program, scoping, imports, Some(&client), false),
                Values::find(program, scoping, imports, Some(&server), false),
            ];
            Tables::PerBuild(&per_build)
        } else if let Some(values) = values {
            Tables::One(values)
        } else {
            own = Values::find(program, scoping, imports, outside, false);
            Tables::One(&own)
        };
        let unreferenced = Unreferenced::find(program, scoping);
        let new = |throws| Walk {
            scoping,
            imports,
            tables,
            environment: &flow,
            unreferenced: &unreferenced,
            source: program.source_text,
            comments: &program.comments,
            throws,
            unmounted: Vec::new(),
            scanned: FxHashSet::default(),
            exporting: false,
            reach: Reach::RUNS,
            scope: Reach::RUNS,
            intervals: Vec::new(),
            targets: Vec::new(),
            finals: Vec::new(),
            outward: u32::MAX,
            hoist: None,
            pending: Vec::new(),
            optional: None,
            components: Vec::new(),
            voids: Vec::new(),
            unrendered: FxHashSet::default(),
            server_dropped: FxHashSet::default(),
            control: control.map(|control| control.component),
            jsx: control.map(|control| control.jsx),
            marker_attested: control.is_some_and(|control| control.marker_attested),
            parts: Vec::new(),
            held: false,
            uncalled: None,
            unread: control.and(unread),
            arrays,
            intact: None,
            heads: Vec::new(),
            extracted,
            entangled: flow.entangled,
            cuts: 0,
            depth: 0,
            deeper: false,
            home: scoping.root_scope_id(),
            overriding: Vec::new(),
            finalizers: Vec::new(),
            catching: 0,
            classes: Vec::new(),
        };
        // Certain throws: a first walk records which functions never return; the second reads
        // them at their calls (one level: a call does not count in the first).
        let throws = |bound, first, ends, late| Throws {
            bound,
            ends,
            first,
            returned: [false; 2],
            nested: 0,
            nullish_reads,
            tdz: tdz && nullish_reads,
            premised: Cell::new(Premised::default()),
            deleting: 0,
            console_calls,
            consoling: 0,
            late,
        };
        let mut walk = new(binding.map(|bound| {
            let mut first = new(Some(throws(
                bound,
                true,
                FxHashMap::default(),
                FxHashSet::default(),
            )));
            first.visit_program(program);
            let (ends, late, premised) = first
                .throws
                .map(|throws| (throws.ends, throws.late, throws.premised.get()))
                .unwrap_or_default();
            let second = throws(bound, false, ends, late);
            second.premised.set(premised);
            second
        }));
        walk.visit_program(program);
        if walk.deeper {
            return Modes::opaque();
        }
        // The view with the pass's sites read takes the creation view's (see "Server
        // functions").
        let entangled = entangled.unwrap_or(walk.entangled);
        let mut heads = std::mem::take(&mut walk.heads);
        heads.sort_unstable();
        let mut modes = flatten(walk.intervals);
        modes.heads = heads;
        modes.load = walk.reach;
        modes.entangled = entangled;
        let mut unmounted = std::mem::take(&mut walk.unmounted);
        unmounted.sort_unstable_by_key(|&(start, end, _)| (start, end));
        modes.unmounted = unmounted;
        let mut overriding = std::mem::take(&mut walk.overriding);
        overriding.sort_unstable();
        modes.overriding = overriding;
        if let Some(throws) = &walk.throws {
            modes.premised = throws.premised.get();
        }
        if entangled {
            for answer in &mut modes.answers {
                answer.client = entangle(answer.client);
                answer.server = entangle(answer.server);
            }
        }
        modes
    }

    /// The answer of a module too deep to walk: every node [`Why::TooDeep`] in both builds.
    pub fn opaque() -> Modes {
        Modes {
            starts: vec![0],
            answers: vec![Reach::TOO_DEEP],
            heads: Vec::new(),
            load: Reach::TOO_DEEP,
            entangled: false,
            unmounted: Vec::new(),
            overriding: Vec::new(),
            premised: Premised::default(),
        }
    }

    /// Whether the module is entangled (see the module documentation, "Environment reach"):
    /// each data condition's answer is then [`Why::Entangled`].
    pub fn entangled(&self) -> bool {
        self.entangled
    }

    /// Whether an answer is [`Run::Never`] in some build.
    pub fn any_never(&self) -> bool {
        self.answers
            .iter()
            .any(|reach| reach.client == Run::Never || reach.server == Run::Never)
    }

    /// Whether `offset` lies in the body of the function that starts at `start` (its
    /// parameters on): past the head (`async function name`, an arrow's start), which runs
    /// where the function is created. `true` for a start no function of the walk has.
    pub fn in_body(&self, start: u32, offset: u32) -> bool {
        let index = self.heads.partition_point(|(head, _)| *head < start);
        match self.heads.get(index) {
            Some(&(head, body)) if head == start => offset >= body,
            _ => true,
        }
    }

    /// Whether the node at `span` runs in each build (the answer where it starts).
    pub fn of(&self, span: Span) -> Reach {
        self.at(span.start)
    }

    /// The answer at `offset`.
    pub fn at(&self, offset: u32) -> Reach {
        let index = self.starts.partition_point(|start| *start <= offset);
        self.answers[index.saturating_sub(1)]
    }

    /// Whether the module's body runs to its end, in each build: `Never` where it never
    /// completes (it certainly throws, or never ends), so that no module waiting on it runs (a
    /// module of an import cycle may run before it, [`crate::imports::acyclic`], and a loader
    /// may hand a later import the exports of a module that threw). Read only
    /// from [`Modes::find_dead`]'s answers.
    pub fn load(&self) -> Reach {
        self.load
    }

    /// The builds in which the native element at `span` is built in a template that is in no
    /// output, and that no code obtains (see the module documentation, "Certain throws": a
    /// template one of whose inserts certainly throws). Read only from [`Modes::find_dead`]'s
    /// answers; `[false; 2]` for any other node.
    pub fn unmounted(&self, span: Span) -> [bool; 2] {
        let index = self
            .unmounted
            .partition_point(|&(start, end, _)| (start, end) < (span.start, span.end));
        match self.unmounted.get(index) {
            Some(&(start, end, builds)) if start == span.start && end == span.end => builds,
            _ => [false; 2],
        }
    }

    /// Whether the finalizer of the `try` statement starting at `start` may end other than
    /// normally in some build: it holds, where it may run, a `return`, a `throw` or a certain
    /// throw (with [`Modes::find_dead`]) it does not catch, a jump out of it, or a loop that
    /// may not end (see the module documentation, "Overriding finalizers"). Its own completion then overrides the block's or
    /// the handler's (`try { return a } finally { return b }` returns `b`), so a `return` of
    /// its block or handler may not be the function's result. `false` for any other start,
    /// and for a statement the walk did not reach (past [`MAX_DEPTH`]).
    pub fn finally_overrides(&self, start: u32) -> bool {
        self.overriding.binary_search(&start).is_ok()
    }

    /// The starts of the `try` statements [`Modes::finally_overrides`] answers `true` for,
    /// sorted.
    pub fn overriding(&self) -> &[u32] {
        &self.overriding
    }

    /// The kinds of certain throw resting on a premise about the build that were read, in
    /// either walk ([`Premised`]; none but from [`Modes::find_dead`]): a caller that needs
    /// answers every build keeps reads the module again without a kind only where it is set.
    pub fn premised(&self) -> Premised {
        self.premised
    }

    /// How many ranges the answers are kept in.
    pub fn ranges(&self) -> usize {
        self.starts.len()
    }
}

fn entangle(run: Run) -> Run {
    match run {
        Run::Unknown(Why::Data(span)) => Run::Unknown(Why::Entangled(span)),
        Run::Unknown(Why::Component { tag, .. }) => Run::Unknown(Why::Component {
            tag,
            entangled: true,
        }),
        other => other,
    }
}

/// The intervals (nested or apart, as their nodes are) as sorted ranges: each offset answers its
/// innermost interval's reach, [`Reach::RUNS`] outside all of them.
fn flatten(mut intervals: Vec<(u32, u32, u32, Reach)>) -> Modes {
    intervals
        .sort_unstable_by_key(|&(start, end, order, _)| (start, std::cmp::Reverse(end), order));
    let mut modes = Modes {
        starts: vec![0],
        answers: vec![Reach::RUNS],
        heads: Vec::new(),
        load: Reach::RUNS,
        entangled: false,
        unmounted: Vec::new(),
        overriding: Vec::new(),
        premised: Premised::default(),
    };
    let push = |modes: &mut Modes, at: u32, reach: Reach| {
        if *modes.starts.last().expect("one range") == at {
            *modes.answers.last_mut().expect("one range") = reach;
        } else if *modes.answers.last().expect("one range") != reach {
            modes.starts.push(at);
            modes.answers.push(reach);
        }
    };
    let mut open: Vec<(u32, Reach)> = vec![(u32::MAX, Reach::RUNS)];
    for (start, end, _, reach) in intervals {
        if start >= end {
            continue;
        }
        while open.last().expect("the root").0 <= start {
            let (closed, _) = open.pop().expect("an interval");
            let outer = open.last().expect("the root").1;
            push(&mut modes, closed, outer);
        }
        push(&mut modes, start, reach);
        open.push((end, reach));
    }
    while open.len() > 1 {
        let (closed, _) = open.pop().expect("an interval");
        let outer = open.last().expect("the root").1;
        push(&mut modes, closed, outer);
    }
    modes
}

/// Whether the module reads its environment at all (see the module documentation).
pub fn reads_environment(program: &Program<'_>, scoping: &Scoping, imports: &Imports) -> bool {
    imports.iter().any(|(_, import)| environment_import(import))
        || scoping
            .root_unresolved_references()
            .keys()
            .any(|name| host_global(name))
        || program.source_text.contains("import.meta")
}

/// Whether an import is one [`reads_environment`] counts: `isServer` from one of Solid's
/// modules, or a namespace of one (its `isServer` member).
pub fn environment_import(import: &Import) -> bool {
    is_solid_module(&import.source) && (import.imported == "isServer" || import.is_namespace())
}

/// Whether a global's name is one [`reads_environment`] counts (`HOST_GLOBALS`: `window`,
/// `fetch`, `Symbol`, ...).
pub fn host_global(name: &str) -> bool {
    HOST_GLOBALS.binary_search(&name).is_ok()
}

/// Whether a read of the module is bound per build: `isServer` from [`IS_SERVER_MODULE`] (by
/// name or as a member of its namespace), or `window`/`document` as globals.
fn binds_per_build(scoping: &Scoping, imports: &Imports) -> bool {
    imports
        .iter()
        .any(|(_, import)| bound_is_server(import) || is_server_namespace(import))
        || ["window", "document"]
            .iter()
            .any(|name| scoping.root_unresolved_references().contains_key(*name))
}

fn bound_is_server(import: &Import) -> bool {
    !import.is_namespace() && import.imported == "isServer" && &*import.source == IS_SERVER_MODULE
}

fn is_server_namespace(import: &Import) -> bool {
    import.is_namespace() && &*import.source == IS_SERVER_MODULE
}

/// What one build binds ([`Outside`]), with the host's answers for the other imports (an
/// exported constant is the same in every build: its exporting module folded it with no
/// build bound), the flags of `import.meta.env` it attests and the premise on the server's
/// `document`.
struct Bound<'o> {
    server: bool,
    outside: Option<&'o dyn Outside>,
    env: MetaEnv,
    dom: ServerDom,
}

impl Outside for Bound<'_> {
    fn import(&self, import: &Import) -> Option<Value> {
        let outside = self.outside;
        if bound_is_server(import)
            || outside.is_some_and(|outside| outside.reexports_is_server(import))
        {
            return Some(Value::Known(Const::Bool(self.server)));
        }
        outside.and_then(|outside| outside.import(import))
    }

    fn global(&self, name: &str) -> Option<Global> {
        match name {
            "window" | "document" if !self.server => Some(Global::Object),
            "document" if self.dom == ServerDom::Absent => Some(Global::Absent),
            _ => None,
        }
    }

    fn meta_env(&self, name: &str) -> Option<Value> {
        let flag = match name {
            "SSR" if self.env.ssr => self.server,
            "DEV" => self.env.dev?,
            "PROD" => !self.env.dev?,
            _ => return None,
        };
        Some(Value::Known(Const::Bool(flag)))
    }

    fn member(&self, import: &Import, name: &str) -> Option<Value> {
        (is_server_namespace(import) && name == "isServer")
            .then_some(Value::Known(Const::Bool(self.server)))
    }
}

/// The constants a condition is folded by.
#[derive(Clone, Copy)]
enum Tables<'v> {
    /// The same in both builds.
    One(&'v Values),
    /// The client's, the server's.
    PerBuild(&'v [Values; 2]),
}

// ---------------------------------------------------------------------------------------------
// Where the environment goes.

/// What the environment walk found.
#[derive(Debug, Default)]
struct Environment {
    /// The conditions an environment read reaches.
    tests: FxHashSet<NodeId>,
    /// An environment read reaches something the facts do not follow.
    entangled: bool,
}

/// What an expression's value does where it is written.
#[derive(Clone, Copy)]
enum Role {
    /// Flows into the enclosing expression's value.
    Flows,
    /// Decides control flow only (a statement's test).
    Test(NodeId),
    /// Decides control flow and flows into the enclosing expression (`a` in `a && b`).
    TestAndFlows(NodeId),
    /// Initializes a `const`.
    Const(SymbolId),
    /// Thrown away (an expression statement).
    Discarded,
    /// Anything else: an argument, a property, a `let`, a return.
    Escapes,
}

struct Frame {
    /// The flow graph's node, made when something flows in.
    node: Option<u32>,
    role: Role,
    /// Its operands flow into its value (operators, members, wrappers).
    transparent: bool,
}

/// The environment walk: a graph from the environment (node 0) through expressions and
/// `const` bindings to the conditions and escapes they reach, searched once at the end.
struct Flow<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    /// The imports of another module's re-exported `isServer`.
    reexported: &'s FxHashSet<SymbolId>,
    frames: Vec<Frame>,
    next: Option<Role>,
    nodes: u32,
    edges: Vec<(u32, u32)>,
    consts: FxHashMap<SymbolId, u32>,
    tests: Vec<(u32, NodeId)>,
    escapes: Vec<u32>,
    entangled: bool,
    depth: usize,
    deeper: bool,
}

impl<'s> Flow<'s> {
    fn new(
        scoping: &'s Scoping,
        imports: &'s Imports,
        reexported: &'s FxHashSet<SymbolId>,
    ) -> Self {
        Flow {
            scoping,
            imports,
            reexported,
            frames: Vec::new(),
            next: None,
            nodes: 1,
            edges: Vec::new(),
            consts: FxHashMap::default(),
            tests: Vec::new(),
            escapes: Vec::new(),
            entangled: false,
            depth: 0,
            deeper: false,
        }
    }

    fn node(&mut self) -> u32 {
        self.nodes += 1;
        self.nodes - 1
    }

    /// The innermost expression's node; `None` outside every expression.
    fn frame_node(&mut self) -> Option<u32> {
        if self.frames.is_empty() {
            return None;
        }
        if self.frames.last().expect("a frame").node.is_none() {
            let node = self.node();
            self.frames.last_mut().expect("a frame").node = Some(node);
        }
        self.frames.last().expect("a frame").node
    }

    fn const_node(&mut self, symbol: SymbolId) -> u32 {
        if let Some(node) = self.consts.get(&symbol) {
            return *node;
        }
        let node = self.node();
        self.consts.insert(symbol, node);
        node
    }

    /// An environment read in the innermost expression.
    fn environment(&mut self) {
        match self.frame_node() {
            Some(node) => self.edges.push((0, node)),
            None => self.entangled = true,
        }
    }

    fn with_role(&mut self, role: Role, expression: &Expression<'_>) {
        self.next = Some(role);
        self.visit_expression(expression);
        self.next = None;
    }

    fn finish(self) -> Environment {
        let count = self.nodes as usize;
        let mut first = vec![0u32; count + 1];
        for (from, _) in &self.edges {
            first[*from as usize + 1] += 1;
        }
        for index in 0..count {
            first[index + 1] += first[index];
        }
        let mut targets = vec![0u32; self.edges.len()];
        let mut fill = first.clone();
        for (from, to) in &self.edges {
            targets[fill[*from as usize] as usize] = *to;
            fill[*from as usize] += 1;
        }
        let mut reached = vec![false; count];
        reached[0] = true;
        let mut work = vec![0u32];
        while let Some(node) = work.pop() {
            let range = first[node as usize] as usize..first[node as usize + 1] as usize;
            for &next in &targets[range] {
                if !reached[next as usize] {
                    reached[next as usize] = true;
                    work.push(next);
                }
            }
        }
        Environment {
            tests: self
                .tests
                .iter()
                .filter(|(node, _)| reached[*node as usize])
                .map(|(_, test)| *test)
                .collect(),
            entangled: self.entangled || self.escapes.iter().any(|node| reached[*node as usize]),
        }
    }

    fn descend(&mut self) -> bool {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.deeper = true;
        }
        !self.deeper
    }

    /// Pops the innermost expression's frame and sends what reached it where its role says.
    fn close_frame(&mut self) {
        let frame = self.frames.pop().expect("its frame");
        let Some(node) = frame.node else {
            return;
        };
        match frame.role {
            Role::Flows => match self.frame_node() {
                Some(parent) => self.edges.push((node, parent)),
                None => self.escapes.push(node),
            },
            Role::Test(test) => self.tests.push((node, test)),
            Role::TestAndFlows(test) => {
                self.tests.push((node, test));
                match self.frame_node() {
                    Some(parent) => self.edges.push((node, parent)),
                    None => self.escapes.push(node),
                }
            }
            Role::Const(symbol) => {
                let binding = self.const_node(symbol);
                self.edges.push((node, binding));
            }
            Role::Discarded => {}
            Role::Escapes => self.escapes.push(node),
        }
    }

    /// A chain of binary and logical operators, along its left operands, without recursing on
    /// its length: a frame per operator (each flows into the next; a logical operator's left
    /// operand is also its right operand's condition), the operands visited in order.
    fn chain<'a>(&mut self, root: &Expression<'a>, role: Role)
    where
        Self: Visit<'a>,
    {
        let mut spine = Vec::new();
        let mut current = root;
        let mut role = role;
        loop {
            let left = match current {
                Expression::BinaryExpression(binary) => &binary.left,
                Expression::LogicalExpression(logical) => &logical.left,
                _ => break,
            };
            solid_kernel::work::tick();
            self.frames.push(Frame {
                node: None,
                role,
                transparent: true,
            });
            role = match current {
                Expression::LogicalExpression(_) => test_and_flows(left),
                _ => Role::Flows,
            };
            spine.push(current);
            current = left;
        }
        self.next = Some(role);
        self.visit_expression(current);
        self.next = None;
        for link in spine.iter().rev() {
            match link {
                Expression::BinaryExpression(binary) => self.visit_expression(&binary.right),
                Expression::LogicalExpression(logical) => self.visit_expression(&logical.right),
                _ => {}
            }
            self.close_frame();
        }
    }
}

impl Flow<'_> {
    /// Whether the member `name` of `object` reads the environment: `import.meta.env`, or
    /// `isServer` of a Solid module's namespace.
    fn reads_environment(&self, object: &Expression<'_>, name: &str) -> bool {
        match object {
            Expression::ImportMeta(_) => name == "env",
            Expression::Identifier(identifier) => {
                name == "isServer"
                    && identifier
                        .reference_id
                        .get()
                        .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                        .and_then(|symbol| self.imports.get(symbol))
                        .is_some_and(|import| {
                            import.is_namespace() && is_solid_module(&import.source)
                        })
            }
            _ => false,
        }
    }
}

fn transparent(expression: &Expression<'_>) -> bool {
    matches!(
        expression,
        Expression::ParenthesizedExpression(_)
            | Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSInstantiationExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::SequenceExpression(_)
            | Expression::TemplateLiteral(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ChainExpression(_)
            | Expression::AwaitExpression(_)
    )
}

fn flow_stop(flow: &mut Flow<'_>) -> bool {
    flow.deeper
}

impl<'a> Visit<'a> for Flow<'_> {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
        self.descend();
    }

    fn leave_node(&mut self, _: AstKind<'a>) {
        self.depth -= 1;
    }

    crate::depth::pruned!(flow_stop);

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.deeper {
            return;
        }
        let role = self
            .next
            .take()
            .unwrap_or_else(|| match self.frames.last() {
                Some(frame) if frame.transparent => Role::Flows,
                _ => Role::Escapes,
            });
        if matches!(
            expression,
            Expression::BinaryExpression(_) | Expression::LogicalExpression(_)
        ) {
            self.chain(expression, role);
            return;
        }
        self.frames.push(Frame {
            node: None,
            role,
            transparent: transparent(expression),
        });
        walk::walk_expression(self, expression);
        self.close_frame();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        match self.scoping.get_reference(reference).symbol_id() {
            Some(symbol) => {
                if self.imports.is_solid(symbol, "isServer") || self.reexported.contains(&symbol) {
                    self.environment();
                } else if self.scoping.symbol_flags(symbol).is_const_variable() {
                    let binding = self.const_node(symbol);
                    match self.frame_node() {
                        Some(node) => self.edges.push((binding, node)),
                        None => self.escapes.push(binding),
                    }
                }
            }
            None => {
                if HOST_GLOBALS
                    .binary_search(&identifier.name.as_str())
                    .is_ok()
                {
                    self.environment();
                }
            }
        }
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if self.reads_environment(&member.object, &member.property.name) {
            self.environment();
        }
        if member.optional {
            if !self.descend() {
                self.depth -= 1;
                return;
            }
            self.with_role(test_and_flows(&member.object), &member.object);
            self.depth -= 1;
        } else {
            walk::walk_static_member_expression(self, member);
        }
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if let Some(name) = member.static_property_name()
            && let Some(name) = name.as_str()
            && self.reads_environment(&member.object, name)
        {
            self.environment();
        }
        if member.optional {
            if !self.descend() {
                self.depth -= 1;
                return;
            }
            self.with_role(test_and_flows(&member.object), &member.object);
            self.visit_expression(&member.expression);
            self.depth -= 1;
        } else {
            walk::walk_computed_member_expression(self, member);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if call.optional {
            if !self.descend() {
                self.depth -= 1;
                return;
            }
            self.with_role(test_and_flows(&call.callee), &call.callee);
            for argument in &call.arguments {
                self.visit_argument(argument);
            }
            self.depth -= 1;
        } else {
            walk::walk_call_expression(self, call);
        }
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.with_role(test_and_flows(&conditional.test), &conditional.test);
        self.visit_expression(&conditional.consequent);
        self.visit_expression(&conditional.alternate);
        self.depth -= 1;
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        self.with_role(Role::Discarded, &statement.expression);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.with_role(Role::Test(statement.test.node_id()), &statement.test);
        self.visit_statement(&statement.consequent);
        if let Some(alternate) = &statement.alternate {
            self.visit_statement(alternate);
        }
        self.depth -= 1;
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.with_role(Role::Test(statement.test.node_id()), &statement.test);
        self.visit_statement(&statement.body);
        self.depth -= 1;
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_statement(&statement.body);
        self.with_role(Role::Test(statement.test.node_id()), &statement.test);
        self.depth -= 1;
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        if let Some(init) = &statement.init {
            self.visit_for_statement_init(init);
        }
        if let Some(test) = &statement.test {
            self.with_role(Role::Test(test.node_id()), test);
        }
        if let Some(update) = &statement.update {
            self.with_role(Role::Discarded, update);
        }
        self.visit_statement(&statement.body);
        self.depth -= 1;
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.with_role(
            Role::Test(statement.discriminant.node_id()),
            &statement.discriminant,
        );
        for case in &statement.cases {
            if let Some(test) = &case.test {
                self.with_role(Role::Test(test.node_id()), test);
            }
            self.visit_statements(&case.consequent);
        }
        self.depth -= 1;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        for declarator in &declaration.declarations {
            self.visit_binding_pattern(&declarator.id);
            let Some(init) = &declarator.init else {
                continue;
            };
            match (&declarator.id, declaration.kind) {
                (BindingPattern::BindingIdentifier(id), VariableDeclarationKind::Const) => {
                    match id.symbol_id.get() {
                        Some(symbol) => self.with_role(Role::Const(symbol), init),
                        None => self.with_role(Role::Escapes, init),
                    }
                }
                _ => self.with_role(Role::Escapes, init),
            }
        }
        self.depth -= 1;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let frames = std::mem::take(&mut self.frames);
        walk::walk_function(self, function, flags);
        self.frames = frames;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        // A concise body's value is returned: it escapes, as from a `return`.
        let frames = std::mem::take(&mut self.frames);
        walk::walk_arrow_function_expression(self, arrow);
        self.frames = frames;
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        let frames = std::mem::take(&mut self.frames);
        walk::walk_class(self, class);
        self.frames = frames;
    }
}

/// The role of an operand that decides control flow and flows on.
fn test_and_flows(expression: &Expression<'_>) -> Role {
    Role::TestAndFlows(expression.node_id())
}

// ---------------------------------------------------------------------------------------------
// The reach walk.

/// Where a `break` or `continue` goes.
struct Target {
    labels: Vec<String>,
    kind: TargetKind,
    /// The reach of the `break`s that leave it, joined.
    breaks: Reach,
    /// The reach of the `continue`s that go on with it (a loop), joined.
    continues: Reach,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TargetKind {
    Loop,
    Switch,
    Label,
}

/// Whether an unreferenced function declaration's body provably never runs here.
struct Unreferenced {
    /// The scopes a direct `eval` sees: the scope of each unresolved `eval` reference and
    /// every scope around it (a direct `eval` may name any binding those declare). Found once,
    /// each scope entered once: a walk up from an `eval` stops at a scope already seen.
    seen: FxHashSet<ScopeId>,
    /// A classic script: its top-level declarations are global, a function declared in a
    /// block is also a `var` of the function around it (Annex B), and one may be labelled.
    /// No declaration of one is proven never called.
    script: bool,
}

impl Unreferenced {
    fn find(program: &Program<'_>, scoping: &Scoping) -> Self {
        let mut seen = FxHashSet::default();
        if let Some(references) = scoping.root_unresolved_references().get("eval") {
            for reference in references {
                let mut scope = Some(scoping.get_reference(*reference).scope_id());
                while let Some(current) = scope {
                    solid_kernel::work::tick();
                    if !seen.insert(current) {
                        break;
                    }
                    scope = scoping.scope_parent_id(current);
                }
            }
        }
        Unreferenced {
            seen,
            script: crate::script::is_script(program),
        }
    }
}

/// The jumps a `try` with a `finally` holds back while its block and handler are walked: each
/// leaves through the finalizer, which may not let it go on.
struct Finally {
    /// How many targets were open where the `try` starts: a jump to one of them leaves it.
    targets: usize,
    /// (the target's index, a `continue`, the jump's reach).
    jumps: Vec<(usize, bool, Reach)>,
}

/// A finalizer being walked ([`Walk::finalizers`]): what of its code ends it other than
/// normally (see the module documentation, "Overriding finalizers").
struct Finalizer {
    /// How many targets were open where it starts: a `break` or `continue` to one of them
    /// leaves it; one to a target opened in it does not.
    targets: usize,
    /// [`Walk::catching`] where it starts: a `throw` with more is caught in it.
    catching: u32,
    /// It may end other than normally in some build.
    abrupt: bool,
}

/// A class being defined ([`Walk::classes`]): the steps its definition runs where it is
/// written (see the module documentation, "Class definitions").
struct Defining {
    /// The reach where it is defined.
    start: Reach,
    /// [`Throws::nested`] around it: its definition's steps are read as the code around it.
    nested: u32,
    /// The reach after its fields' computed keys, each evaluated from `start`.
    keys: Reach,
    /// The reach after its static initializers and static blocks so far, in the order written.
    statics: Reach,
    /// Not `declare`d: TypeScript emits it.
    emitted: bool,
}

/// What ends a finalizer other than normally ([`Walk::abrupt`]).
#[derive(Clone, Copy)]
enum Abrupt {
    /// A `break` or `continue` to the target at this index (`None`: one the walk did not find).
    Jump(Option<usize>),
    /// A `return`.
    Return,
    /// A `throw`, or a certain throw: caught by a `try` with a `catch` opened in the finalizer.
    Throw,
    /// A loop that may never end (its exit is not certain).
    Unending,
}

/// The parts a JSX element of Solid's control flow, written with a literal condition, never
/// renders (see the module documentation, "Literal control flow"). The default: none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Control {
    /// Its children, as JSX children or a `children` attribute: `<Show when={falsy}>`, and
    /// `<Match when={falsy}>` written directly among a proven `Switch`'s children.
    children: bool,
    /// Its `fallback` attribute: `<Show when={truthy}>`.
    fallback: bool,
    /// A function literal written as its child (a JSX child's `{…}` or the `children`
    /// attribute) is never called: `<For each={[]}>`.
    callbacks: bool,
    /// A proven `Switch`: the `Match` elements written directly among its children are held.
    switch: bool,
    /// A local component's element (research D3): the binding its tag names, whose component
    /// [`Walk::unread`] answers for each attribute (its `children` are in `children`).
    local: Option<SymbolId>,
}

/// The start of the function literal a JSX child or attribute holds (`{(row) => …}`), through
/// parentheses.
fn function_start(expression: &JSXExpression<'_>) -> Option<u32> {
    match expression.as_expression()?.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.span.start),
        Expression::FunctionExpression(function) => Some(function.span.start),
        _ => None,
    }
}

/// What a condition decides of its operand's value.
#[derive(Clone, Copy)]
enum Want {
    Truthy(bool),
    Nullish(bool),
}

struct Walk<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    tables: Tables<'s>,
    environment: &'s Environment,
    unreferenced: &'s Unreferenced,
    source: &'s str,
    comments: &'s [oxc_ast::Comment],
    /// Certain throws ([`Modes::find_dead`]); `None`: not read.
    throws: Option<Throws<'s>>,
    /// With `throws` and `control`: the native elements of a template one of whose inserts
    /// certainly throws ([`Modes::unmounted`]), and the start of every native element a
    /// template's scan has met (each template is scanned once, from its root).
    unmounted: Vec<(u32, u32, [bool; 2])>,
    scanned: FxHashSet<u32>,
    /// The function the walk meets next is an exported declaration.
    exporting: bool,
    /// The reach where the walk is.
    reach: Reach,
    /// The reach the innermost recorded interval answers.
    scope: Reach,
    /// (start, end, order recorded, reach).
    intervals: Vec<(u32, u32, u32, Reach)>,
    targets: Vec<Target>,
    /// The `try` statements with a `finally` whose block or handler the walk is in.
    finals: Vec<Finally>,
    /// The outermost target a jump left for since the walk entered the current function or
    /// `for … in`/`of` body (its index in `targets` plus one; 0 for a `return` or a `throw`,
    /// which leave them all); `u32::MAX` when none did.
    outward: u32,
    /// The reach of the function declarations of the statement list the walk enters next,
    /// when it is not the list's own start: a `switch` case's are created with the `switch`.
    hoist: Option<Reach>,
    /// Labels written on the loop or `switch` the walk enters next.
    pending: Vec<String>,
    /// In an optional chain, past a `?.`: the condition its object is not nullish.
    optional: Option<Reach>,
    /// The reach and the recorded answer around each component element the walk is in.
    components: Vec<(Reach, Reach)>,
    /// For each JSX element entered, its tag's span when it is a void element's (#282).
    voids: Vec<Option<Span>>,
    /// The `children` attributes (by node) of the native elements entered that no build renders
    /// (#355, `crate::jsx::unrendered_children_attributes`), and the components' `ref`s every
    /// build drops (`crate::jsx::dropped_component_refs`). By node, not span: a lowered
    /// element (TSRX) may have attributes with an empty span.
    unrendered: FxHashSet<NodeId>,
    /// The `ref` attributes (by node) of the native elements entered that the server build
    /// drops (`crate::jsx::server_dropped_refs`: beside a spread, calling nothing).
    server_dropped: FxHashSet<NodeId>,
    /// Which of Solid's components a JSX element renders, proven ([`Modes::find_with_control`]);
    /// `None`: literal control flow is not read.
    control: Option<&'s dyn Fn(NodeId) -> Option<SolidComponent>>,
    /// With `control`: the module's JSX facts, whose dynamic test decides which of a
    /// component's props the transform puts behind a getter ([`Walk::deferred`]).
    jsx: Option<&'s JsxFacts>,
    /// [`LiteralControl::marker_attested`].
    marker_attested: bool,
    /// With `control`: for each JSX element and fragment the walk is in, the parts it never
    /// renders ([`Control`]).
    parts: Vec<Control>,
    /// The JSX element the walk enters next is written directly among a proven `Switch`'s
    /// children.
    held: bool,
    /// The start of the function literal the walk enters next when it is never called (a
    /// `<For each={[]}>`'s child, an empty array's callback).
    uncalled: Option<u32>,
    /// With `control`: whether the component a tag's binding holds never reads a prop
    /// ([`Dead::unread`]).
    unread: Option<Unread<'s>>,
    /// Whether `Array.prototype` is intact ([`Dead::arrays`]); its answer, once asked, in
    /// `intact`.
    arrays: Option<&'s dyn Fn() -> bool>,
    intact: Option<bool>,
    /// Each function's start and its body's ([`Modes::in_body`]).
    heads: Vec<(u32, u32)>,
    /// The functions the host's server-function pass extracts, sorted
    /// ([`Modes::find_extracted`]).
    extracted: &'s [NodeId],
    entangled: bool,
    /// How many times control flow was cut short so far in the current function: a jump, or a
    /// statement that ends with less reach than it starts with. A branch that adds none ends
    /// whenever it starts.
    cuts: u32,
    depth: usize,
    deeper: bool,
    /// The scope of the function (or the program) whose own code the walk is in.
    home: ScopeId,
    /// [`Modes::overriding`].
    overriding: Vec<u32>,
    /// The finalizers the walk is in, in the current function's own code, innermost last:
    /// whether each may end other than normally ([`Walk::abrupt`]).
    finalizers: Vec<Finalizer>,
    /// How many `try` blocks with a `catch` the walk is in, in the current function's own
    /// code: a `throw` there is caught ([`Finalizer::catching`]).
    catching: u32,
    /// The classes whose definition the walk is in, innermost last ([`Defining`]).
    classes: Vec<Defining>,
}

fn walk_stop(walk: &mut Walk<'_>) -> bool {
    walk.deeper
}

/// Literal truthiness: what folds without the constants (a classic script, `eval`).
/// Identifiers are not answered (`undefined` and `NaN` may be shadowed).
fn literal_truthiness(expression: &Expression<'_>) -> Option<bool> {
    match expression {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NullLiteral(_) => Some(false),
        Expression::NumericLiteral(literal) => {
            Some(literal.value != 0.0 && !literal.value.is_nan())
        }
        Expression::BigIntLiteral(literal) => Some(!literal.is_zero()),
        Expression::StringLiteral(literal) => Some(!literal.value.is_empty()),
        // The cooked value, not the raw text: `` `\<newline>` `` is a line continuation, the
        // empty string.
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
            template.quasis.iter().try_fold(false, |truthy, quasi| {
                Some(truthy || !quasi.value.cooked.as_ref()?.is_empty())
            })
        }
        // Objects, whatever they hold.
        Expression::RegExpLiteral(_)
        | Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_) => Some(true),
        Expression::UnaryExpression(unary) => match unary.operator {
            UnaryOperator::Void => Some(false),
            UnaryOperator::LogicalNot => literal_truthiness(&unary.argument).map(|value| !value),
            _ => None,
        },
        Expression::ParenthesizedExpression(parenthesized) => {
            literal_truthiness(&parenthesized.expression)
        }
        _ => None,
    }
}

/// Whether a literal test is `null` or `undefined`.
fn literal_nullish(expression: &Expression<'_>) -> Option<bool> {
    match expression {
        Expression::NullLiteral(_) => Some(true),
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Void => Some(true),
        Expression::ParenthesizedExpression(parenthesized) => {
            literal_nullish(&parenthesized.expression)
        }
        other => literal_truthiness(other).map(|_| false),
    }
}

/// What every candidate of `value` decides, when they agree.
fn decide(value: &Value, test: impl Fn(&Const) -> bool) -> Option<bool> {
    let candidates = value.candidates()?;
    let first = test(candidates.first()?);
    candidates
        .iter()
        .all(|candidate| test(candidate) == first)
        .then_some(first)
}

/// Whether `a === b` for every pair of candidates, when they agree.
fn strictly_equal(a: &Value, b: &Value) -> Option<bool> {
    let (a, b) = (a.candidates()?, b.candidates()?);
    let mut answer = None;
    for left in a {
        for right in b {
            let equal = left.strictly_equals(right);
            if answer.is_some_and(|answer| answer != equal) {
                return None;
            }
            answer = Some(equal);
        }
    }
    answer
}

impl Walk<'_> {
    fn values(&self, mode: Mode) -> &Values {
        match self.tables {
            Tables::One(values) => values,
            Tables::PerBuild(tables) => &tables[mode as usize],
        }
    }

    /// An undecided condition's answer.
    fn undecided(&self, test: &Expression<'_>) -> Run {
        let span = test.span();
        Run::Unknown(if self.environment.tests.contains(&test.node_id()) {
            Why::Environment(span)
        } else {
            Why::Data(span)
        })
    }

    /// Where `test` deciding `want` lets code run, in each build.
    fn condition(&self, test: &Expression<'_>, want: Want) -> Reach {
        let one = |mode: Mode| {
            let values = self.values(mode);
            let value = values.of(self.scoping, test);
            // A fold through a built-in a program may replace is no proof: only what the
            // test's own text decides stands.
            let proven = !values.relies_on_builtins(test);
            let decided = match want {
                Want::Truthy(truthy) => value
                    .truthy()
                    .filter(|_| proven)
                    .or_else(|| literal_truthiness(test))
                    .map(|value| value == truthy),
                Want::Nullish(nullish) => decide(&value, Const::nullish)
                    .filter(|_| proven)
                    .or_else(|| literal_nullish(test))
                    .map(|value| value == nullish),
            };
            match decided {
                Some(true) => Run::Runs,
                Some(false) => Run::Never,
                None if !proven => Run::Unknown(Why::Builtins(test.span())),
                None => self.undecided(test),
            }
        };
        let client = one(Mode::Client);
        let server = match self.tables {
            Tables::One(_) => client,
            Tables::PerBuild(_) => one(Mode::Server),
        };
        Reach { client, server }
    }

    /// Whether a `switch` case's test equals the discriminant, in each build.
    fn matches(&self, discriminant: &Expression<'_>, test: &Expression<'_>) -> Reach {
        let one = |mode: Mode| {
            let values = self.values(mode);
            let equal = strictly_equal(
                &values.of(self.scoping, discriminant),
                &values.of(self.scoping, test),
            );
            // As for a condition: a fold through a built-in is no proof.
            let unproven = [discriminant, test]
                .into_iter()
                .find(|side| values.relies_on_builtins(side));
            if let Some(side) = unproven {
                return Run::Unknown(Why::Builtins(side.span()));
            }
            match equal {
                Some(true) => Run::Runs,
                Some(false) => Run::Never,
                None => match self.undecided(discriminant) {
                    Run::Unknown(Why::Data(_)) => self.undecided(test),
                    environment => environment,
                },
            }
        };
        let client = one(Mode::Client);
        let server = match self.tables {
            Tables::One(_) => client,
            Tables::PerBuild(_) => one(Mode::Server),
        };
        Reach { client, server }
    }

    /// Runs `walk` with the reach `reach` over `span`, recording it when it differs from the
    /// enclosing answer; the reach where `walk` ends.
    fn with_reach(&mut self, span: Span, reach: Reach, walk: impl FnOnce(&mut Self)) -> Reach {
        let scope = self.scope;
        self.reach = reach;
        if reach != scope {
            let order = self.intervals.len() as u32;
            self.intervals.push((span.start, span.end, order, reach));
            self.scope = reach;
        }
        walk(self);
        self.scope = scope;
        self.reach
    }

    /// An expression evaluated only under `condition`: the walk's reach is unchanged after.
    fn arm(&mut self, expression: &Expression<'_>, condition: Reach) {
        let reach = self.reach;
        self.with_reach(expression.span(), reach.and(condition), |walk| {
            walk.visit_expression(expression);
        });
        self.reach = reach;
    }

    /// Whether `lowerShow` may rewrite an element of tag `name` into `when ? children :
    /// fallback` (`crate::show`: an import of `Show`, here from any module since the
    /// configured runtime's is the host's, or an unresolved `Show`, a built-in).
    fn may_lower(&self, name: &JSXElementName<'_>) -> bool {
        let JSXElementName::IdentifierReference(identifier) = name else {
            return false;
        };
        match identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        {
            Some(symbol) => self
                .imports
                .get(symbol)
                .is_some_and(|import| import.imported == "Show"),
            None => identifier.name == "Show",
        }
    }

    /// A write (an assignment, an update, a `delete`, a `var` initialized), where the builds
    /// may differ: the module is entangled.
    fn effect(&mut self) {
        if self.reach.depends_on_build() {
            self.entangled = true;
        }
    }

    fn descend(&mut self) -> bool {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.deeper = true;
        }
        !self.deeper
    }

    /// Control flow goes on only under `condition` (a loop's exit): a cut unless it always
    /// does. (Comparing reaches cannot tell: `and` keeps the first of two unknown reasons.)
    fn cut_by(&mut self, condition: Reach) {
        if condition != Reach::RUNS {
            self.cuts += 1;
            self.abrupt(Abrupt::Unending);
        }
    }

    /// A `while` or `for` loop's exit `condition` where it starts: [`Walk::cut_by`], unless its
    /// body breaks `direct`ly ([`breaks_directly`]), where only a `continue` of its own may
    /// begin another pass and the loop may not end ([`Walk::continued`]).
    fn loop_exit(&mut self, condition: Reach, direct: bool) {
        if !direct {
            self.cut_by(condition);
        } else if condition != Reach::RUNS {
            self.cuts += 1;
        }
    }

    /// After a loop whose body breaks `direct`ly ([`Walk::loop_exit`]), from `start` with the
    /// exit `condition`: a `continue` of its own that may run begins another pass, and the loop
    /// may never end.
    fn continued(&mut self, target: &Target, start: Reach, condition: Reach, direct: bool) {
        if direct && condition != Reach::RUNS && target.continues != Reach::NEVER {
            let reach = std::mem::replace(&mut self.reach, start);
            self.abrupt(Abrupt::Unending);
            self.reach = reach;
        }
    }

    /// Records, where the walk's reach may run, `what` in each finalizer it ends other than
    /// normally ([`Walk::finalizers`]). Code proven never to run ends none.
    fn abrupt(&mut self, what: Abrupt) {
        if self.reach == Reach::NEVER {
            return;
        }
        let catching = self.catching;
        for finalizer in &mut self.finalizers {
            finalizer.abrupt |= match what {
                Abrupt::Jump(target) => target.is_none_or(|index| index < finalizer.targets),
                Abrupt::Return | Abrupt::Unending => true,
                Abrupt::Throw => catching == finalizer.catching,
            };
        }
    }

    /// Records a `break` or `continue` at the walk's reach, which then never goes on.
    fn jump(&mut self, label: Option<&LabelIdentifier<'_>>, is_continue: bool) {
        let reach = self.reach;
        let target = self.targets.iter().rposition(|target| match label {
            Some(label) => target.labels.iter().any(|name| name == label.name.as_str()),
            None => {
                target.kind == TargetKind::Loop
                    || (!is_continue && target.kind == TargetKind::Switch)
            }
        });
        self.cuts += 1;
        self.abrupt(Abrupt::Jump(target));
        self.outward = self.outward.min(target.map_or(0, |index| index as u32 + 1));
        if let Some(target) = target {
            self.route(target, is_continue, reach);
        }
        self.reach = Reach::NEVER;
    }

    /// Sends a jump to the target at `index`: through the innermost `try` with a `finally` it
    /// leaves, held until that finalizer is walked; else to the target.
    fn route(&mut self, index: usize, is_continue: bool, reach: Reach) {
        if let Some(held) = self.finals.last_mut()
            && index < held.targets
        {
            held.jumps.push((index, is_continue, reach));
            return;
        }
        let target = &mut self.targets[index];
        if is_continue {
            target.continues = target.continues.or(reach);
        } else {
            target.breaks = target.breaks.or(reach);
        }
    }

    /// A `return` or a `throw`: control leaves every target, and never goes on.
    fn leave(&mut self) {
        self.cuts += 1;
        self.outward = 0;
        self.reach = Reach::NEVER;
    }

    fn push_target(&mut self, kind: TargetKind) {
        let labels = std::mem::take(&mut self.pending);
        self.targets.push(Target {
            labels,
            kind,
            breaks: Reach::NEVER,
            continues: Reach::NEVER,
        });
    }

    fn pop_target(&mut self) -> Target {
        self.targets.pop().expect("a target")
    }

    /// A function's own walk: its body starts at `start`; nothing around it changes. In the
    /// first walk of certain throws, records at `head` (the function's start) the builds in
    /// which its own code never completes normally, unless it is `deferred` (`async`, a
    /// generator: a call returns its promise or iterator; a body a directive may move; a
    /// function never called).
    fn function(
        &mut self,
        start: Reach,
        span: Span,
        (head, deferred, scope): (u32, bool, Option<ScopeId>),
        walk: impl FnOnce(&mut Self),
    ) {
        let home = self.home;
        if let Some(scope) = scope {
            self.home = scope;
        }
        let saved = self.throws.as_mut().map(|throws| {
            (
                std::mem::take(&mut throws.returned),
                std::mem::take(&mut throws.nested),
            )
        });
        let reach = self.reach;
        let targets = std::mem::take(&mut self.targets);
        let finals = std::mem::take(&mut self.finals);
        let pending = std::mem::take(&mut self.pending);
        let optional = self.optional.take();
        let hoist = self.hoist.take();
        let outward = std::mem::replace(&mut self.outward, u32::MAX);
        let finalizers = std::mem::take(&mut self.finalizers);
        let catching = std::mem::take(&mut self.catching);
        let cuts = self.cuts;
        let end = self.with_reach(span, start, walk);
        if let (Some(throws), Some((returned, nested))) = (&mut self.throws, saved) {
            let never = |index: usize, run: Run| run == Run::Never && !throws.returned[index];
            if throws.first && !deferred {
                let ends = [never(0, end.client), never(1, end.server)];
                throws.ends.insert(head, ends);
            }
            throws.returned = returned;
            throws.nested = nested;
        }
        self.cuts = cuts;
        self.catching = catching;
        self.finalizers = finalizers;
        self.outward = outward;
        self.hoist = hoist;
        self.optional = optional;
        self.pending = pending;
        self.finals = finals;
        self.targets = targets;
        self.reach = reach;
        self.home = home;
    }

    /// The reach a function's parameters and body start with, `start` where it is created: for
    /// a function the host's pass extracts ([`Walk::extracted`]), never in the client build
    /// (its reference fetches), and in the server build wherever either build creates it (the
    /// server runs the body whenever a reference from either build is called; registering it
    /// runs nothing: ruling R). `start` for any other function.
    fn extracted_start(&self, node: NodeId, start: Reach) -> Reach {
        if self.extracted.binary_search(&node).is_err() {
            return start;
        }
        Reach {
            client: Run::Never,
            server: start.server.or(start.client),
        }
    }

    /// Whether `function` is a declaration whose body provably never runs: nothing references
    /// its name (not even itself or a type), it is not exported, no direct `eval` sees it, and
    /// the module is no classic script (see [`Unreferenced`]).
    fn never_called(&self, function: &Function<'_>) -> bool {
        if !function.is_declaration() || self.unreferenced.script {
            return false;
        }
        let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get()) else {
            return false;
        };
        // An unresolved reference of its name is one the scoping did not bind (`import D = C`
        // leaves `C` unresolved): it may be this declaration.
        let name = self.scoping.symbol_name(symbol);
        self.scoping.get_resolved_reference_ids(symbol).is_empty()
            && !self.scoping.root_unresolved_references().contains_key(name)
            && !self
                .unreferenced
                .seen
                .contains(&self.scoping.symbol_scope_id(symbol))
    }

    /// Runs `walk` over `span`, which never runs in either build; the walk's reach is
    /// unchanged after.
    fn never(&mut self, span: Span, walk: impl FnOnce(&mut Self)) {
        let reach = self.reach;
        self.with_reach(span, Reach::NEVER, walk);
        self.reach = reach;
    }

    /// The truthiness of a literal: [`literal_truthiness`], and `undefined` where no binding
    /// declares it in a module (in a classic script, a `with` could).
    fn literal_truth(&self, expression: &Expression<'_>) -> Option<bool> {
        literal_truthiness(expression).or_else(|| match expression.without_parentheses() {
            Expression::Identifier(identifier)
                if identifier.name == "undefined"
                    && !self.unreferenced.script
                    && identifier.reference_id.get().is_some_and(|reference| {
                        self.scoping.get_reference(reference).symbol_id().is_none()
                    }) =>
            {
                Some(false)
            }
            _ => None,
        })
    }

    /// The truthiness of the literal an element's only `when` attribute holds (`<Show when>`:
    /// `true`); `None` for any other value, or with no `when`, a second one or a spread.
    fn literal_when(&self, attributes: &[JSXAttributeItem<'_>]) -> Option<bool> {
        let mut found = None;
        for item in attributes {
            let JSXAttributeItem::Attribute(attribute) = item else {
                return None;
            };
            if !matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "when")
            {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(match &attribute.value {
                None => Some(true),
                Some(JSXAttributeValue::StringLiteral(literal)) => Some(!literal.value.is_empty()),
                Some(JSXAttributeValue::ExpressionContainer(container)) => container
                    .expression
                    .as_expression()
                    .and_then(|expression| self.literal_truth(expression)),
                Some(_) => None,
            });
        }
        found.flatten()
    }

    /// Whether Solid's transform puts `expression`, a component's prop (or its only child), behind
    /// a getter, so that it runs only when the component reads the prop: the compiler's own test
    /// (Babel's `isDynamic` with `checkMember` and `checkTags`, the static marker honored; for a
    /// spread child, without tags or marker), as the render plans read it
    /// (`solid_plan::component`). A value that is not dynamic (a literal, an identifier, an
    /// assignment, `new`, a function literal) is evaluated where the props object is built,
    /// whatever the component does with it.
    /// Unless the host attests the build's marker ([`LiteralControl::marker_attested`]), an
    /// expression any comment precedes is taken as passed as it is, whatever marker the facts
    /// were given: the compiler's may differ from the check's ([`Walk::marked`]).
    fn deferred(&self, expression: &Expression<'_>, spread: bool) -> bool {
        (self.marker_attested || !self.marked(expression.span().start))
            && self
                .jsx
                .and_then(|jsx| jsx.get(expression.node_id()))
                .is_some_and(|dynamic| dynamic.is_dynamic(!spread, !spread))
    }

    /// Whether a run of comments is right before `position` (only whitespace, `(` or a spread's
    /// `...` between): the compiler reads the first of the run, trimmed, as the static marker
    /// (`Module::is_marked`). Its marker is a free string (`staticMarker`): this reading takes
    /// any comment for it, so it holds under every marker, attested or not
    /// (`RenderConfig::static_marker`); [`Walk::deferred`] reads it only where the marker is
    /// not attested.
    fn marked(&self, position: u32) -> bool {
        let trivia = |c: char| c.is_whitespace() || matches!(c, '(' | '.' | '\u{feff}');
        let index = self
            .comments
            .partition_point(|comment| comment.span.end <= position);
        index > 0
            && self.source[self.comments[index - 1].span.end as usize..position as usize]
                .chars()
                .all(trivia)
    }

    /// Whether the transform puts a component's JSX children behind its `children` getter (DOM
    /// and SSR, `solid_emit_dom`'s and `solid_emit_ssr`'s `children`): always for two kept
    /// children or more (an array in a getter), and for one that is an element or a fragment;
    /// for one expression or spread, when it is dynamic ([`Walk::deferred`]); never for text.
    fn children_deferred(&self, children: &[JSXChild<'_>]) -> bool {
        let mut kept = children.iter().filter(|child| component_child_kept(child));
        match (kept.next(), kept.next()) {
            (None, _) => false,
            (Some(_), Some(_)) => true,
            (Some(only), None) => match only {
                JSXChild::Element(_) | JSXChild::Fragment(_) => true,
                JSXChild::ExpressionContainer(container) => container
                    .expression
                    .as_expression()
                    .is_some_and(|expression| self.deferred(expression, false)),
                JSXChild::Spread(spread) => self.deferred(&spread.expression, true),
                JSXChild::Text(_) => false,
            },
        }
    }

    /// What the element of a local component never reads (research D3, [`Dead::unread`]): its
    /// tag a plain identifier naming a binding, with no spread attribute (checked by the
    /// caller). Its `children` here, each other attribute where the walk meets it.
    fn local_control(&self, element: &JSXElement<'_>) -> Control {
        let Some(unread) = self.unread else {
            return Control::default();
        };
        let name = &element.opening_element.name;
        let JSXElementName::IdentifierReference(identifier) = name else {
            return Control::default();
        };
        let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .filter(|_| is_component_tag(name))
        else {
            return Control::default();
        };
        Control {
            children: unread(symbol, "children"),
            local: Some(symbol),
            ..Control::default()
        }
    }

    /// Whether `call` is a method of an empty array literal that never calls its function
    /// argument there (research D4, [`PER_ELEMENT`]; `reduce` and `reduceRight` given an
    /// initial value), given `Array.prototype` intact: the start of that argument, a function
    /// literal.
    fn empty_callback(&mut self, call: &CallExpression<'_>) -> Option<u32> {
        let arrays = self.arrays?;
        let Expression::StaticMemberExpression(member) = call.callee.get_inner_expression() else {
            return None;
        };
        let Expression::ArrayExpression(array) = member.object.get_inner_expression() else {
            return None;
        };
        let name = member.property.name.as_str();
        let initial = matches!(name, "reduce" | "reduceRight");
        if !array.elements.is_empty() || !(initial || PER_ELEMENT.contains(&name)) {
            return None;
        }
        // Without an initial value, `reduce` throws on an empty array: not read.
        if initial
            && !call
                .arguments
                .get(1)
                .is_some_and(|argument| argument.as_expression().is_some())
        {
            return None;
        }
        let start = match call
            .arguments
            .first()?
            .as_expression()?
            .without_parentheses()
        {
            Expression::ArrowFunctionExpression(arrow) => arrow.span.start,
            Expression::FunctionExpression(function) => function.span.start,
            _ => return None,
        };
        let intact = *self.intact.get_or_insert_with(arrays);
        intact.then_some(start)
    }

    /// Whether an element's only `each` attribute is an empty array literal (`each={[]}`).
    fn empty_each(attributes: &[JSXAttributeItem<'_>]) -> bool {
        let mut each = attributes.iter().filter_map(|item| match item {
            JSXAttributeItem::Attribute(attribute)
                if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "each") =>
            {
                Some(attribute)
            }
            _ => None,
        });
        let (Some(attribute), None) = (each.next(), each.next()) else {
            return false;
        };
        matches!(
            &attribute.value,
            Some(JSXAttributeValue::ExpressionContainer(container))
                if matches!(
                    container.expression.as_expression().map(Expression::without_parentheses),
                    Some(Expression::ArrayExpression(array)) if array.elements.is_empty()
                )
        )
    }

    /// What `element` never renders ([`Control`]): `held` when it is written directly among a
    /// proven `Switch`'s children. Only for a proven component of Solid's ([`Walk::control`])
    /// with no spread attribute (a spread may override any prop).
    fn control_of(&self, element: &JSXElement<'_>, held: bool) -> Control {
        let attributes = &element.opening_element.attributes;
        if attributes
            .iter()
            .any(|item| matches!(item, JSXAttributeItem::SpreadAttribute(_)))
        {
            return Control::default();
        }
        let Some(component) = self.control.and_then(|control| control(element.node_id())) else {
            return self.local_control(element);
        };
        match component {
            SolidComponent::Show => match self.literal_when(attributes) {
                Some(false) => Control {
                    children: true,
                    ..Control::default()
                },
                Some(true) => Control {
                    fallback: true,
                    ..Control::default()
                },
                None => Control::default(),
            },
            SolidComponent::Match if held && self.literal_when(attributes) == Some(false) => {
                Control {
                    children: true,
                    ..Control::default()
                }
            }
            SolidComponent::For if Self::empty_each(attributes) => Control {
                callbacks: true,
                ..Control::default()
            },
            // Its JSX children are its `children` only without a `children` attribute.
            SolidComponent::Switch
                if !attributes.iter().any(|item| {
                    matches!(item, JSXAttributeItem::Attribute(attribute)
                        if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "children"))
                }) =>
            {
                Control {
                    switch: true,
                    ..Control::default()
                }
            }
            _ => Control::default(),
        }
    }
}

/// Whether a function's body holds a directive but `"use strict"` (`"use server"`, the host's
/// own): a pass may move the body elsewhere and leave a stub that does not throw.
fn crossing(body: Option<&FunctionBody<'_>>) -> bool {
    body.is_some_and(|body| {
        body.directives
            .iter()
            .any(|entry| entry.directive != "use strict")
    })
}

/// Whether a native element of a template may hand its nodes to code before the template is
/// dropped, or run code while it is detached ("Unmounted templates"): a custom element (its
/// constructor runs at the clone) or an `is` attribute, a spread, a `ref`, a `use:` directive,
/// an event handler of any spelling (a detached image still loads and fires `error`), and
/// markup written as HTML (`innerHTML`, which may hold an inline handler).
pub fn hands_out(element: &JSXElement<'_>) -> bool {
    let custom = match &element.opening_element.name {
        JSXElementName::Identifier(name) => name.name.contains('-'),
        JSXElementName::NamespacedName(_) => false,
        _ => true,
    };
    custom
        || element
            .opening_element
            .attributes
            .iter()
            .any(|attribute| match attribute {
                JSXAttributeItem::SpreadAttribute(_) => true,
                JSXAttributeItem::Attribute(attribute) => {
                    let (namespace, name) = match &attribute.name {
                        JSXAttributeName::Identifier(name) => ("", name.name.as_str()),
                        JSXAttributeName::NamespacedName(name) => {
                            (name.namespace.name.as_str(), name.name.name.as_str())
                        }
                    };
                    let lower = |text: &str, prefix: &str| {
                        text.get(..prefix.len())
                            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
                    };
                    namespace == "use"
                        || lower(namespace, "on")
                        || lower(name, "on")
                        || name == "ref"
                        || name.eq_ignore_ascii_case("is")
                        || name.eq_ignore_ascii_case("innerHTML")
                        || name.eq_ignore_ascii_case("outerHTML")
                }
            })
}

/// Whether no throw is read in `kind` ([`Throws::nested`]): JSX (the transform moves its parts
/// into getters and effects), and a destructuring pattern (evaluated after the value it
/// destructures, though written first).
fn nests(kind: AstKind<'_>) -> bool {
    matches!(
        kind,
        AstKind::JSXElement(_)
            | AstKind::JSXFragment(_)
            | AstKind::ObjectPattern(_)
            | AstKind::ArrayPattern(_)
            | AstKind::ObjectAssignmentTarget(_)
            | AstKind::ArrayAssignmentTarget(_)
    )
}

/// Whether a loop's `body` is a `break`, or a block with one among its own statements: each pass
/// that goes on reaches it and leaves the loop (no statement before it jumps forward past it),
/// so only a `continue` of the loop begins another pass.
fn breaks_directly(body: &Statement<'_>) -> bool {
    match body {
        Statement::BreakStatement(_) => true,
        Statement::BlockStatement(block) => block
            .body
            .iter()
            .any(|statement| matches!(statement, Statement::BreakStatement(_))),
        _ => false,
    }
}

/// Whether a statement is a loop or a `switch`, through labels: its labels go on its target.
fn loop_like(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::LabeledStatement(labeled) => loop_like(&labeled.body),
        Statement::WhileStatement(_)
        | Statement::DoWhileStatement(_)
        | Statement::ForStatement(_)
        | Statement::ForInStatement(_)
        | Statement::ForOfStatement(_)
        | Statement::SwitchStatement(_) => true,
        _ => false,
    }
}

/// Whether a statement is a function declaration, hoisted to its list's start (a labelled one
/// too, which a classic script allows).
fn hoisted(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) => true,
        Statement::LabeledStatement(labeled) => hoisted(&labeled.body),
        Statement::ExportDeclaration(export) => {
            matches!(export.declaration, Declaration::FunctionDeclaration(_))
        }
        Statement::ExportDefaultDeclaration(export) => matches!(
            export.declaration,
            ExportDefaultDeclarationKind::FunctionDeclaration(_)
        ),
        _ => false,
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        self.descend();
        if nests(kind) {
            self.nest(1);
        }
        if self.control.is_some() {
            match kind {
                AstKind::JSXElement(element) => {
                    self.scan_template(element);
                    let held = std::mem::take(&mut self.held);
                    let control = self.control_of(element, held);
                    self.parts.push(control);
                }
                AstKind::JSXFragment(_) => self.parts.push(Control::default()),
                _ => {}
            }
        }
        if let AstKind::JSXElement(element) = kind {
            for attribute in crate::jsx::unrendered_children_attributes(element)
                .chain(crate::jsx::dropped_component_refs(element))
            {
                solid_kernel::work::tick();
                self.unrendered.insert(attribute.node_id());
            }
            for attribute in crate::jsx::server_dropped_refs(element) {
                solid_kernel::work::tick();
                self.server_dropped.insert(attribute.node_id());
            }
        }
        match kind {
            AstKind::JSXElement(element) => {
                self.voids.push(match &element.opening_element.name {
                    JSXElementName::Identifier(tag) if solid_html::is_void_element(&tag.name) => {
                        Some(tag.span)
                    }
                    _ => None,
                });
            }
            AstKind::JSXFragment(_) => self.voids.push(None),
            _ => {}
        }
        // A component's props and children run when the component reads them.
        if let AstKind::JSXElement(element) = kind
            && is_component_tag(&element.opening_element.name)
        {
            let saved = (self.reach, self.scope);
            let tag = element.opening_element.name.span();
            // A `<Show>` `lowerShow` may rewrite is a ternary on `when` in the output, which a
            // build may fold: data, as written.
            let data = if self.may_lower(&element.opening_element.name) {
                Run::Unknown(Why::Data(tag))
            } else {
                Run::Unknown(Why::Component {
                    tag,
                    entangled: false,
                })
            };
            let reach = self.reach.and(Reach {
                client: data,
                server: data,
            });
            if reach != self.scope {
                let order = self.intervals.len() as u32;
                let start = element.opening_element.name.span().end;
                self.intervals.push((start, element.span.end, order, reach));
                self.scope = reach;
            }
            self.reach = reach;
            self.components.push(saved);
        }
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        self.depth -= 1;
        if nests(kind) {
            self.nest(-1);
        }
        if self.control.is_some()
            && matches!(kind, AstKind::JSXElement(_) | AstKind::JSXFragment(_))
        {
            self.parts.pop();
        }
        if matches!(kind, AstKind::JSXElement(_) | AstKind::JSXFragment(_)) {
            self.voids.pop();
        }
        if let AstKind::JSXElement(element) = kind
            && is_component_tag(&element.opening_element.name)
            && let Some((reach, scope)) = self.components.pop()
        {
            self.reach = reach;
            self.scope = scope;
        }
    }

    crate::depth::pruned!(walk_stop);

    /// Literal control flow ([`Control`]): children never read (behind the `children` getter;
    /// a function literal the transform passes as it is: created, never called), `Match`
    /// elements held, the function literals a `<For each={[]}>` never calls.
    fn visit_jsx_children(&mut self, children: &oxc_allocator::Vec<'a, JSXChild<'a>>) {
        // A void element's children (`<br>{x}</br>`): the DOM and SSR transforms drop them
        // unevaluated (#282), the universal one keeps them, and these facts do not know the
        // output: whether they run is the build's, never a `Runs`.
        if let Some(Some(tag)) = self.voids.last().copied()
            && let (Some(first), Some(last)) = (children.first(), children.last())
        {
            let reach = self.reach;
            let unknown = Run::Unknown(Why::Environment(tag));
            let built = |run: Run| if run == Run::Never { run } else { unknown };
            let dropped = Reach {
                client: built(reach.client),
                server: built(reach.server),
            };
            let span = Span::new(first.span().start, last.span().end);
            self.voids.push(None);
            self.with_reach(span, dropped, |walk| walk.visit_jsx_children(children));
            self.voids.pop();
            self.reach = reach;
            return;
        }
        let control = self.parts.last().copied().unwrap_or_default();
        if control.children
            && self.children_deferred(children)
            && let (Some(first), Some(last)) = (children.first(), children.last())
        {
            let span = Span::new(first.span().start, last.span().end);
            self.never(span, |walk| walk::walk_jsx_children(walk, children));
            return;
        }
        // Children never read but passed as they are: a function literal among them is created
        // and never called; anything else runs.
        let callbacks = control.callbacks || control.children;
        if !callbacks && !control.switch && self.throws.is_none() {
            walk::walk_jsx_children(self, children);
            return;
        }
        // The builds in which a component tag before has certainly thrown: the transform
        // builds the elements of one list in order, each component element where it is
        // built, so no later component element of the list is built (research D2).
        let mut thrown = [false; 2];
        for child in children {
            let reach = self.reach;
            let component = matches!(child, JSXChild::Element(element)
                if is_component_tag(&element.opening_element.name));
            if component && thrown.contains(&true) {
                let never = |dead: bool, run: Run| if dead { Run::Never } else { run };
                let dead = Reach {
                    client: never(thrown[0], reach.client),
                    server: never(thrown[1], reach.server),
                };
                self.with_reach(child.span(), dead, |walk| walk.visit_jsx_child(child));
                self.reach = reach;
                continue;
            }
            self.held = control.switch && matches!(child, JSXChild::Element(_));
            self.uncalled = match child {
                JSXChild::ExpressionContainer(container) if callbacks => {
                    function_start(&container.expression)
                }
                _ => None,
            };
            self.visit_jsx_child(child);
            self.held = false;
            self.uncalled = None;
            if let JSXChild::Element(element) = child {
                let [client, server] = self.tag_throws(element);
                thrown = [thrown[0] || client, thrown[1] || server];
            }
        }
    }

    /// Literal control flow ([`Control`]): a `children` or `fallback` attribute never read
    /// (behind a getter; a function literal passed as it is: created, never called), a function
    /// literal a `<For each={[]}>` never calls.
    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        // A native element's `children` attribute no build renders (#355), or a component's
        // `ref` that is no ref target: the compiler drops its value unevaluated. Never, where Solid's transform is proven to compile the module
        // (literal control flow read); otherwise the build's, never a `Runs`.
        if let Some(value) = &attribute.value
            && self.unrendered.contains(&attribute.node_id())
            && !value.span().is_empty()
        {
            let reach = self.reach;
            if self.control.is_some() {
                self.never(value.span(), |walk| {
                    walk::walk_jsx_attribute(walk, attribute)
                });
            } else {
                let unknown = Run::Unknown(Why::Environment(attribute.name.span()));
                let built = |run: Run| if run == Run::Never { run } else { unknown };
                let dropped = Reach {
                    client: built(reach.client),
                    server: built(reach.server),
                };
                self.with_reach(value.span(), dropped, |walk| {
                    walk::walk_jsx_attribute(walk, attribute);
                });
            }
            self.reach = reach;
            return;
        }
        // A native element's `ref` beside a spread that calls nothing: the server build drops
        // it unevaluated, the client builds apply it. Never there, where Solid's transform is
        // proven to compile the module; otherwise the build's, never a `Runs`.
        if let Some(value) = &attribute.value
            && self.server_dropped.contains(&attribute.node_id())
            && !value.span().is_empty()
        {
            let reach = self.reach;
            let server = if self.control.is_some() || reach.server == Run::Never {
                Run::Never
            } else {
                Run::Unknown(Why::Environment(attribute.name.span()))
            };
            let dropped = Reach {
                client: reach.client,
                server,
            };
            self.with_reach(value.span(), dropped, |walk| {
                walk::walk_jsx_attribute(walk, attribute);
            });
            self.reach = reach;
            return;
        }
        let control = self.parts.last().copied().unwrap_or_default();
        let name = match &attribute.name {
            JSXAttributeName::Identifier(name) => name.name.as_str(),
            JSXAttributeName::NamespacedName(_) => "",
        };
        let unread = (control.children && name == "children")
            || (control.fallback && name == "fallback")
            || control.local.is_some_and(|symbol| {
                // Namespaced (`""`), and `ref`, which the transform applies where the element
                // is built: never read here.
                !matches!(name, "" | "children" | "ref")
                    && self.unread.is_some_and(|unread| unread(symbol, name))
            });
        let deferred = match &attribute.value {
            Some(JSXAttributeValue::ExpressionContainer(container)) => container
                .expression
                .as_expression()
                .is_some_and(|expression| self.deferred(expression, false)),
            Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)) => true,
            Some(JSXAttributeValue::StringLiteral(_)) | None => false,
        };
        match &attribute.value {
            Some(value) if unread && deferred => {
                self.never(value.span(), |walk| {
                    walk::walk_jsx_attribute(walk, attribute)
                });
            }
            Some(JSXAttributeValue::ExpressionContainer(container))
                if unread || (control.callbacks && name == "children") =>
            {
                self.uncalled = function_start(&container.expression);
                walk::walk_jsx_attribute(self, attribute);
                self.uncalled = None;
            }
            _ => walk::walk_jsx_attribute(self, attribute),
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.deeper {
            return;
        }
        if matches!(
            expression,
            Expression::BinaryExpression(_) | Expression::LogicalExpression(_)
        ) {
            self.chain(expression);
        } else {
            walk::walk_expression(self, expression);
        }
        if self
            .throws
            .as_ref()
            .is_some_and(|throws| throws.nested == 0)
        {
            let [client, server] = self.throws_at(expression);
            self.thrown(client, server);
        }
    }

    /// In order: after a statement that completes abruptly in a build, the rest of the list
    /// never runs there, except the hoisted function declarations.
    fn visit_statements(&mut self, statements: &oxc_allocator::Vec<'a, Statement<'a>>) {
        let mut current = self.reach;
        let start = self.hoist.take().unwrap_or(current);
        for statement in statements {
            if self.deeper {
                return;
            }
            if hoisted(statement) {
                self.with_reach(statement.span(), start, |walk| {
                    walk.visit_statement(statement);
                });
            } else {
                let end = self.with_reach(statement.span(), current, |walk| {
                    walk.visit_statement(statement);
                });
                if end != current {
                    self.cuts += 1;
                }
                current = end;
            }
        }
        self.reach = current;
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        walk::walk_return_statement(self, statement);
        if let Some(throws) = &mut self.throws {
            throws.returned[0] |= self.reach.client != Run::Never;
            throws.returned[1] |= self.reach.server != Run::Never;
        }
        self.abrupt(Abrupt::Return);
        self.leave();
    }

    fn visit_throw_statement(&mut self, statement: &ThrowStatement<'a>) {
        walk::walk_throw_statement(self, statement);
        self.abrupt(Abrupt::Throw);
        self.leave();
    }

    fn visit_break_statement(&mut self, statement: &BreakStatement<'a>) {
        self.jump(statement.label.as_ref(), false);
    }

    fn visit_continue_statement(&mut self, statement: &ContinueStatement<'a>) {
        self.jump(statement.label.as_ref(), true);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_expression(&statement.test);
        let start = self.reach;
        let then = start.and(self.condition(&statement.test, Want::Truthy(true)));
        let otherwise = start.and(self.condition(&statement.test, Want::Truthy(false)));
        let cuts = self.cuts;
        let then_end = self.with_reach(statement.consequent.span(), then, |walk| {
            walk.visit_statement(&statement.consequent);
        });
        let otherwise_end = match &statement.alternate {
            Some(alternate) => self.with_reach(alternate.span(), otherwise, |walk| {
                walk.visit_statement(alternate);
            }),
            None => otherwise,
        };
        // Neither branch cut anything short: whichever runs, control goes on after the `if`
        // (the join of two complementary undecided conditions would lose that).
        self.reach = if self.cuts == cuts && then_end == then && otherwise_end == otherwise {
            start
        } else {
            then_end.or(otherwise_end)
        };
        self.depth -= 1;
    }

    fn visit_labeled_statement(&mut self, statement: &LabeledStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        let label = statement.label.name.to_string();
        if loop_like(&statement.body) {
            self.pending.push(label);
            self.visit_statement(&statement.body);
        } else {
            self.pending.push(label);
            self.push_target(TargetKind::Label);
            self.visit_statement(&statement.body);
            let target = self.pop_target();
            self.reach = self.reach.or(target.breaks);
        }
        self.depth -= 1;
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.push_target(TargetKind::Loop);
        let start = self.reach;
        self.visit_expression(&statement.test);
        let body = start.and(self.condition(&statement.test, Want::Truthy(true)));
        let leaves = self.condition(&statement.test, Want::Truthy(false));
        let direct = breaks_directly(&statement.body);
        self.loop_exit(leaves, direct);
        let exit = start.and(leaves);
        self.with_reach(statement.body.span(), body, |walk| {
            walk.visit_statement(&statement.body);
        });
        let target = self.pop_target();
        self.continued(&target, start, leaves, direct);
        self.reach = exit.or(target.breaks);
        self.depth -= 1;
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.push_target(TargetKind::Loop);
        let start = self.reach;
        self.with_reach(statement.body.span(), start, |walk| {
            walk.visit_statement(&statement.body);
        });
        let tested = self
            .reach
            .or(self.targets.last().expect("the loop").continues);
        self.with_reach(statement.test.span(), tested, |walk| {
            walk.visit_expression(&statement.test);
        });
        let leaves = self.condition(&statement.test, Want::Truthy(false));
        self.cut_by(leaves);
        let exit = tested.and(leaves);
        let target = self.pop_target();
        self.reach = exit.or(target.breaks);
        self.depth -= 1;
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        if let Some(init) = &statement.init {
            self.visit_for_statement_init(init);
        }
        self.pending = pending;
        self.push_target(TargetKind::Loop);
        let start = self.reach;
        let direct = breaks_directly(&statement.body);
        let (body, exit, leaves) = match &statement.test {
            Some(test) => {
                self.visit_expression(test);
                let leaves = self.condition(test, Want::Truthy(false));
                self.loop_exit(leaves, direct);
                (
                    start.and(self.condition(test, Want::Truthy(true))),
                    start.and(leaves),
                    leaves,
                )
            }
            None => {
                self.loop_exit(Reach::NEVER, direct);
                (start, Reach::NEVER, Reach::NEVER)
            }
        };
        let body_end = self.with_reach(statement.body.span(), body, |walk| {
            walk.visit_statement(&statement.body);
        });
        if let Some(update) = &statement.update {
            let updated = body_end.or(self.targets.last().expect("the loop").continues);
            self.with_reach(update.span(), updated, |walk| {
                walk.visit_expression(update);
            });
        }
        let target = self.pop_target();
        self.continued(&target, start, leaves, direct);
        self.reach = exit.or(target.breaks);
        self.depth -= 1;
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        // Its target is evaluated for each item, after the items.
        self.nest(1);
        self.visit_for_statement_left(&statement.left);
        self.nest(-1);
        self.visit_expression(&statement.right);
        self.pending = pending;
        self.each(statement.right.span(), &statement.body);
        self.depth -= 1;
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        // Its target is evaluated for each item, after the items.
        self.nest(1);
        self.visit_for_statement_left(&statement.left);
        self.nest(-1);
        self.visit_expression(&statement.right);
        self.pending = pending;
        self.each(statement.right.span(), &statement.body);
        self.depth -= 1;
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_expression(&statement.discriminant);
        // Its end is a join of its cases' ends: counted as cut short.
        self.cuts += 1;
        self.push_target(TargetKind::Switch);
        let start = self.reach;
        // The reach where each case's test is evaluated: no earlier case matched.
        let mut unmatched = start;
        let mut entries: Vec<Reach> = Vec::with_capacity(statement.cases.len());
        for case in &statement.cases {
            match &case.test {
                Some(test) => {
                    self.with_reach(test.span(), unmatched, |walk| walk.visit_expression(test));
                    self.reach = start;
                    let matched = self.matches(&statement.discriminant, test);
                    entries.push(unmatched.and(matched));
                    unmatched = unmatched.and(Reach {
                        client: negate(matched.client),
                        server: negate(matched.server),
                    });
                }
                None => entries.push(Reach::NEVER),
            }
        }
        // `default` is entered when no case matched.
        let has_default = statement.cases.iter().any(|case| case.test.is_none());
        for (entry, case) in entries.iter_mut().zip(&statement.cases) {
            if case.test.is_none() {
                *entry = unmatched;
            }
        }
        let mut fallthrough = Reach::NEVER;
        for (case, entry) in statement.cases.iter().zip(entries) {
            let reach = entry.or(fallthrough);
            // The case's statements only: its test has its own reach (above), whatever the
            // case's is. Its function declarations are created with the `switch`'s scope,
            // whichever case is entered.
            let Some(first) = case.consequent.first() else {
                fallthrough = reach;
                continue;
            };
            let body = Span::new(first.span().start, case.span.end);
            fallthrough = self.with_reach(body, reach, |walk| {
                walk.hoist = Some(start);
                walk.visit_statements(&case.consequent);
            });
        }
        let target = self.pop_target();
        let mut end = fallthrough.or(target.breaks);
        if !has_default {
            end = end.or(unmatched);
        }
        self.reach = end;
        self.depth -= 1;
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        let start = self.reach;
        // A jump out of the block or the handler leaves through the finalizer.
        if statement.finalizer.is_some() {
            self.finals.push(Finally {
                targets: self.targets.len(),
                jumps: Vec::new(),
            });
        }
        // A `throw` in the block is caught, unless binding the thrown value to the handler's
        // pattern may throw again (`catch ({ a })` of `null`).
        let catches = statement.handler.as_ref().is_some_and(|handler| {
            handler
                .param
                .as_ref()
                .is_none_or(|param| matches!(param.pattern, BindingPattern::BindingIdentifier(_)))
        });
        self.catching += u32::from(catches);
        let block_end = self.with_reach(statement.block.span, start, |walk| {
            walk.visit_block_statement(&statement.block);
        });
        self.catching -= u32::from(catches);
        let mut end = block_end;
        if let Some(handler) = &statement.handler {
            // Runs when something in the block throws: runtime data.
            let thrown = start.and(Reach {
                client: Run::Unknown(Why::Data(statement.block.span)),
                server: Run::Unknown(Why::Data(statement.block.span)),
            });
            let handler_end = self.with_reach(handler.span, thrown, |walk| {
                walk.visit_catch_clause(handler);
            });
            end = end.or(handler_end);
        }
        if let Some(finalizer) = &statement.finalizer {
            let held = self.finals.pop().expect("its frame");
            // Runs however the block and the handler end: its own jumps, `return`s and
            // `throw`s override theirs.
            let cuts = self.cuts;
            self.finalizers.push(Finalizer {
                targets: self.targets.len(),
                catching: self.catching,
                abrupt: false,
            });
            let finally_end = self.with_reach(finalizer.span, start, |walk| {
                walk.visit_block_statement(finalizer);
            });
            // Its own `return`s, `throw`s it does not catch, jumps out of it and loops that
            // may not end: these override how the block and the handler end. (Not every cut:
            // a `break` of its own loop, a dead `return`, a `throw` it catches end it
            // normally.)
            if self.finalizers.pop().expect("its frame").abrupt {
                self.overriding.push(statement.span.start);
            }
            // What ends the block or the handler goes on only where the finalizer ends
            // normally: all of it, when the finalizer cuts nothing short.
            if self.cuts != cuts || finally_end != start {
                end = end.and(finally_end);
                for (index, is_continue, reach) in held.jumps {
                    self.route(index, is_continue, reach.and(finally_end));
                }
            } else {
                for (index, is_continue, reach) in held.jumps {
                    self.route(index, is_continue, reach);
                }
            }
        }
        self.reach = end;
        self.depth -= 1;
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_expression(&conditional.test);
        let then = self.condition(&conditional.test, Want::Truthy(true));
        let otherwise = self.condition(&conditional.test, Want::Truthy(false));
        self.arm(&conditional.consequent, then);
        self.arm(&conditional.alternate, otherwise);
        self.depth -= 1;
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        self.effect();
        if !assignment.operator.is_logical() {
            walk::walk_assignment_expression(self, assignment);
            return;
        }
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        // `a ||= b`: `b` runs on the target's value, runtime data.
        self.visit_assignment_target(&assignment.left);
        let data = Run::Unknown(Why::Data(assignment.left.span()));
        self.arm(
            &assignment.right,
            Reach {
                client: data,
                server: data,
            },
        );
        self.depth -= 1;
    }

    fn visit_chain_expression(&mut self, chain: &ChainExpression<'a>) {
        let optional = self.optional.take();
        walk::walk_chain_expression(self, chain);
        self.optional = optional;
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        walk::walk_static_member_expression(self, member);
        if member.optional {
            self.optional_point(&member.object);
        }
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_expression(&member.object);
        if member.optional {
            self.optional_point(&member.object);
        }
        self.chained(&member.expression);
        self.depth -= 1;
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_expression(&call.callee);
        if call.optional {
            self.optional_point(&call.callee);
        }
        // A method of `console`: a build dropping `console` deletes the call, arguments and
        // all ([`Throws::consoling`]).
        let consoling = is_console_method(&call.callee);
        if consoling && let Some(throws) = &mut self.throws {
            throws.consoling += 1;
        }
        // An empty array's callback (research D4): created where it is written, never called.
        let uncalled = self.empty_callback(call);
        for (index, argument) in call.arguments.iter().enumerate() {
            let first = index == 0 && uncalled.is_some();
            if first {
                self.uncalled = uncalled;
            }
            match argument {
                Argument::SpreadElement(spread) => self.chained(&spread.argument),
                other => {
                    if let Some(expression) = other.as_expression() {
                        self.chained(expression);
                    }
                }
            }
            if first {
                self.uncalled = None;
            }
        }
        if consoling && let Some(throws) = &mut self.throws {
            throws.consoling -= 1;
        }
        self.depth -= 1;
    }

    fn visit_formal_parameter(&mut self, parameter: &FormalParameter<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_decorators(&parameter.decorators);
        self.visit_binding_pattern(&parameter.pattern);
        if let Some(initializer) = &parameter.initializer {
            self.default(parameter.pattern.span(), initializer);
        }
        self.depth -= 1;
    }

    fn visit_assignment_pattern(&mut self, pattern: &AssignmentPattern<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_binding_pattern(&pattern.left);
        self.default(pattern.left.span(), &pattern.right);
        self.depth -= 1;
    }

    fn visit_assignment_target_with_default(&mut self, target: &AssignmentTargetWithDefault<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_assignment_target(&target.binding);
        self.default(target.binding.span(), &target.init);
        self.depth -= 1;
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_identifier_reference(&property.binding);
        if let Some(init) = &property.init {
            self.default(property.binding.span, init);
        }
        self.depth -= 1;
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        self.exporting = true;
        walk::walk_export_declaration(self, export);
        self.exporting = false;
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        self.exporting = true;
        walk::walk_export_default_declaration(self, export);
        self.exporting = false;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let exported = std::mem::take(&mut self.exporting);
        let uncalled = self
            .uncalled
            .take_if(|start| *start == function.span.start)
            .is_some();
        let start = if uncalled || (!exported && self.never_called(function)) {
            Reach::NEVER
        } else {
            self.reach
        };
        let start = self.extracted_start(function.node_id(), start);
        let span = Span::new(function.params.span.start, function.span.end);
        self.heads.push((function.span.start, span.start));
        // Marked `/*#__NO_SIDE_EFFECTS__*/`: a bundler deletes an unused call (Rolldown, 2026-12-08).
        let deferred = function.r#async
            || function.generator
            || function.pure
            || crossing(function.body.as_deref());
        self.function(
            start,
            span,
            (function.span.start, deferred, function.scope_id.get()),
            |walk| {
                walk::walk_function(walk, function, flags);
            },
        );
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let start = self.reach;
        // Its own start is the expression's, created where it is written (`async x => …`: up
        // to the parameters).
        let body = arrow.params.span.start.max(arrow.span.start + 1);
        self.heads.push((arrow.span.start, body));
        // Never called (literal control flow): created where it is written, its parameters
        // and body never run.
        if self
            .uncalled
            .take_if(|start| *start == arrow.span.start)
            .is_some()
        {
            self.function(
                Reach::NEVER,
                Span::new(body, arrow.span.end),
                (arrow.span.start, true, arrow.scope_id.get()),
                |walk| walk::walk_arrow_function_expression(walk, arrow),
            );
            return;
        }
        // Extracted by the host's pass: its parameters and body start with their own reach,
        // its head keeps the creation's.
        if self.extracted.binary_search(&arrow.node_id()).is_ok() {
            self.function(
                self.extracted_start(arrow.node_id(), start),
                Span::new(body, arrow.span.end),
                (arrow.span.start, true, arrow.scope_id.get()),
                |walk| walk::walk_arrow_function_expression(walk, arrow),
            );
            return;
        }
        let body = match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => Some(&**body),
            _ => None,
        };
        let deferred = arrow.r#async || arrow.pure || crossing(body);
        self.function(
            start,
            arrow.span,
            (arrow.span.start, deferred, arrow.scope_id.get()),
            |walk| {
                walk::walk_arrow_function_expression(walk, arrow);
            },
        );
    }

    /// A class's definition (see the module documentation, "Class definitions"): its fields'
    /// computed keys, static initializers and static blocks run where it is written, read as
    /// the code around it; the rest of its code (instance initializers, decorators, its
    /// heritage, a method's key) is not read.
    fn visit_class(&mut self, class: &Class<'a>) {
        let optional = self.optional.take();
        let start = self.reach;
        let nested = self.throws.as_ref().map_or(0, |throws| throws.nested);
        self.classes.push(Defining {
            start,
            nested,
            keys: start,
            statics: start,
            emitted: !class.declare,
        });
        self.nest(1);
        walk::walk_class(self, class);
        self.nest(-1);
        let defining = self.classes.pop().expect("its frame");
        self.reach = defining.keys.and(defining.statics);
        self.optional = optional;
    }

    fn visit_static_block(&mut self, block: &StaticBlock<'a>) {
        self.defining(block.span, true, |walk| {
            walk::walk_static_block(walk, block)
        });
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        if !self.descend() {
            self.depth -= 1;
            return;
        }
        self.visit_decorators(&property.decorators);
        // A `declare`d or abstract field is not emitted, nor (Babel's TypeScript preset) one with
        // no initializer.
        let emitted = !property.declare
            && property.r#type == PropertyDefinitionType::PropertyDefinition
            && property.value.is_some();
        if emitted {
            self.defining(property.key.span(), false, |walk| {
                walk.visit_property_key(&property.key);
            });
        } else {
            self.visit_property_key(&property.key);
        }
        if let Some(annotation) = &property.type_annotation {
            self.visit_ts_type_annotation(annotation);
        }
        if let Some(value) = &property.value {
            if property.r#static && emitted {
                self.defining(value.span(), true, |walk| walk.visit_expression(value));
            } else {
                self.visit_expression(value);
            }
        }
        self.depth -= 1;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        self.late_variables(declaration);
        // A `var` outlives the block it is written in.
        if declaration.kind == VariableDeclarationKind::Var
            && declaration
                .declarations
                .iter()
                .any(|declarator| declarator.init.is_some())
        {
            self.effect();
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        self.effect();
        walk::walk_update_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator != UnaryOperator::Delete {
            walk::walk_unary_expression(self, it);
            return;
        }
        self.effect();
        // SWC's minifier deletes `delete u.x` of an object `const` (`Throws::deleting`).
        if let Some(throws) = &mut self.throws {
            throws.deleting += 1;
        }
        walk::walk_unary_expression(self, it);
        if let Some(throws) = &mut self.throws {
            throws.deleting -= 1;
        }
    }
}

/// Whether `callee` is a method of the global `console` (`console.log`, `console["warn"]`),
/// whose call a build told to drop `console` deletes ([`Throws::consoling`]). By name: a local
/// `console` only reads fewer steps.
fn is_console_method(callee: &Expression<'_>) -> bool {
    let object = match callee.get_inner_expression() {
        Expression::StaticMemberExpression(member) => &member.object,
        Expression::ComputedMemberExpression(member) => &member.object,
        _ => return false,
    };
    matches!(object.get_inner_expression(), Expression::Identifier(identifier) if identifier.name == "console")
}

/// A case's test not matching, from its matching.
fn negate(matched: Run) -> Run {
    match matched {
        Run::Runs => Run::Never,
        Run::Never => Run::Runs,
        unknown => unknown,
    }
}

impl Walk<'_> {
    /// A step of the innermost class's definition over `span` ([`Defining`]): one of its
    /// `statics` (from where the previous one ends), else a field's key (from where the class
    /// is defined; only a computed one runs code), its throws read as the code around the class but for a
    /// temporal dead zone (a class lowered to ES5 or a minifier's view of one is not held).
    /// The walk goes on from where the class is defined.
    fn defining(&mut self, span: Span, statics: bool, walk: impl FnOnce(&mut Self)) {
        let Some(class) = self.classes.last().filter(|class| class.emitted) else {
            walk(self);
            return;
        };
        let (start, nested) = (class.start, class.nested);
        let from = if statics { class.statics } else { start };
        let saved = self.throws.as_mut().map(|throws| {
            (
                std::mem::replace(&mut throws.nested, nested),
                std::mem::replace(&mut throws.tdz, false),
            )
        });
        let end = self.with_reach(span, from, walk);
        if let (Some(throws), Some((nested, tdz))) = (&mut self.throws, saved) {
            throws.nested = nested;
            throws.tdz = tdz;
        }
        let class = self.classes.last_mut().expect("its frame");
        if statics {
            class.statics = end;
        } else {
            class.keys = class.keys.and(end);
        }
        self.reach = start;
    }

    /// Enters (`1`) or leaves (`-1`) code whose throws are not read ([`Throws::nested`]).
    fn nest(&mut self, by: i32) {
        if let Some(throws) = &mut self.throws {
            throws.nested = throws.nested.wrapping_add_signed(by);
        }
    }

    /// A certain throw in the builds given: control never goes on there (as after `throw`).
    fn thrown(&mut self, client: bool, server: bool) {
        if !(client || server) {
            return;
        }
        if (client && self.reach.client != Run::Never)
            || (server && self.reach.server != Run::Never)
        {
            self.abrupt(Abrupt::Throw);
        }
        self.cuts += 1;
        self.outward = 0;
        if client {
            self.reach.client = Run::Never;
        }
        if server {
            self.reach.server = Run::Never;
        }
    }

    /// The builds in which `expression`'s own step, its operands evaluated, certainly throws
    /// (see the module documentation, "Certain throws").
    fn throws_at(&self, expression: &Expression<'_>) -> [bool; 2] {
        let thrown = self.throws_at_own(expression);
        let Some(throws) = &self.throws else {
            return thrown;
        };
        // In a `console` call's arguments: a build dropping `console` deletes the call.
        if throws.consoling > 0 && thrown.contains(&true) {
            let mut premised = throws.premised.get();
            premised.console = true;
            throws.premised.set(premised);
            if !throws.console_calls {
                return [false; 2];
            }
        }
        thrown
    }

    /// [`Walk::throws_at`], wherever the step is.
    fn throws_at_own(&self, expression: &Expression<'_>) -> [bool; 2] {
        let Some(throws) = &self.throws else {
            return [false; 2];
        };
        let symbol = |identifier: &IdentifierReference<'_>| {
            self.scoping
                .get_reference(identifier.reference_id.get()?)
                .symbol_id()
        };
        let both = |certain: bool| [certain; 2];
        match expression {
            Expression::StaticMemberExpression(member) if !member.optional => {
                both(self.member_throws(throws, &member.object))
            }
            Expression::ComputedMemberExpression(member) if !member.optional => {
                both(self.member_throws(throws, &member.object))
            }
            // Marked `/*#__PURE__*/`: terser and Rolldown delete it when its value is unused.
            Expression::CallExpression(call) if !call.optional && !call.pure && !throws.first => {
                let start = match call.callee.get_inner_expression() {
                    Expression::ArrowFunctionExpression(arrow) => Some(arrow.span.start),
                    Expression::FunctionExpression(function) => Some(function.span.start),
                    Expression::Identifier(identifier) => {
                        symbol(identifier).and_then(|symbol| (throws.bound)(symbol))
                    }
                    _ => None,
                };
                start
                    .and_then(|start| throws.ends.get(&start).copied())
                    .unwrap_or_default()
            }
            Expression::JSXElement(element) => self.tag_throws(element),
            _ => [false; 2],
        }
    }

    /// Whether a member read (not optional) of `object` certainly throws: `object` is the
    /// literal `null` or `undefined`, or a binding in its temporal dead zone
    /// ([`Walk::in_dead_zone`]), on the premise of [`Dead::nullish_reads`]. Records the kind
    /// in [`Throws::premised`].
    fn member_throws(&self, throws: &Throws<'_>, object: &Expression<'_>) -> bool {
        if !throws.nullish_reads {
            return false;
        }
        let mut premised = throws.premised.get();
        if self.nullish_literal(object) {
            premised.nullish = true;
        } else if self.in_dead_zone(throws, object) {
            premised.tdz = true;
        } else {
            return false;
        }
        throws.premised.set(premised);
        true
    }

    /// At the root of a template (a native element no scan has met), under Solid's transform
    /// with certain throws read: whether one of the template's inserts certainly throws in a
    /// build, and if so, its native elements as [`Modes::unmounted`] there, unless an element
    /// may hand its nodes to code (see the module documentation, "Unmounted templates").
    fn scan_template(&mut self, root: &JSXElement<'_>) {
        let Some(throws) = &self.throws else {
            return;
        };
        if throws.first
            || self.control.is_none()
            || is_component_tag(&root.opening_element.name)
            || self.scanned.contains(&root.span.start)
        {
            return;
        }
        let mut members = Vec::new();
        let mut pending = vec![root];
        let mut thrown = [false; 2];
        let mut escapes = false;
        while let Some(element) = pending.pop() {
            solid_kernel::work::tick();
            self.scanned.insert(element.span.start);
            members.push(element.span);
            escapes = escapes || hands_out(element);
            for child in &element.children {
                solid_kernel::work::tick();
                let builds = match child {
                    JSXChild::Element(child) if !is_component_tag(&child.opening_element.name) => {
                        pending.push(child);
                        continue;
                    }
                    JSXChild::Element(child) => self.tag_throws(child),
                    JSXChild::ExpressionContainer(container) => {
                        match container.expression.as_expression() {
                            Some(expression) => self.throws_at(expression.get_inner_expression()),
                            None => continue,
                        }
                    }
                    _ => continue,
                };
                thrown = [thrown[0] || builds[0], thrown[1] || builds[1]];
            }
        }
        if escapes || !thrown.contains(&true) {
            return;
        }
        self.unmounted.extend(
            members
                .into_iter()
                .map(|span| (span.start, span.end, thrown)),
        );
    }

    /// The builds in which building `element` certainly throws: a component tag (under Solid's
    /// transform, which calls the component where the element is built) naming a binding whose
    /// function never returns.
    fn tag_throws(&self, element: &JSXElement<'_>) -> [bool; 2] {
        let (Some(throws), Some(_)) = (&self.throws, self.control) else {
            return [false; 2];
        };
        let JSXElementName::IdentifierReference(identifier) = &element.opening_element.name else {
            return [false; 2];
        };
        if throws.first || !is_component_tag(&element.opening_element.name) {
            return [false; 2];
        }
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .and_then(|symbol| (throws.bound)(symbol))
            .and_then(|start| throws.ends.get(&start).copied())
            .unwrap_or_default()
    }

    /// Whether `expression` (through parentheses and TypeScript's wrappers) reads, in its
    /// temporal dead zone wherever it runs, a binding of [`Throws::late`]: written before the
    /// binding's name, in the own code of the function (or the program) whose scope holds it,
    /// no function between (a class's code is not read: [`Throws::nested`]), not in a `delete`'s
    /// operand ([`Throws::deleting`]). Each entry of that scope runs the read before the
    /// declaration: no jump goes back within one entry (no binding of a loop is recorded:
    /// [`Walk::in_loop`]), and a `switch`'s cases run in the order written.
    fn in_dead_zone(&self, throws: &Throws<'_>, expression: &Expression<'_>) -> bool {
        if throws.first || !throws.tdz || throws.deleting > 0 {
            return false;
        }
        let Expression::Identifier(identifier) = expression.get_inner_expression() else {
            return false;
        };
        // A node a lowering wrote (TSRX: an empty span) has no place in the order written.
        if identifier.span.is_empty() {
            return false;
        }
        let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        else {
            return false;
        };
        if !throws.late.contains(&symbol)
            || identifier.span.start >= self.scoping.symbol_span(symbol).start
        {
            return false;
        }
        // The function (or static block, or program) scope the binding's own scope is in.
        let mut scope = self.scoping.symbol_scope_id(symbol);
        loop {
            solid_kernel::work::tick();
            let flags = self.scoping.scope_flags(scope);
            // A namespace's exported binding is lowered to a property of its object, which an
            // earlier block of the same namespace may have set.
            if flags.contains(ScopeFlags::TsModuleBlock) {
                return false;
            }
            if flags
                .intersects(ScopeFlags::Function | ScopeFlags::ClassStaticBlock | ScopeFlags::Top)
            {
                break;
            }
            match self.scoping.scope_parent_id(scope) {
                Some(parent) => scope = parent,
                None => break,
            }
        }
        scope == self.home
    }

    /// Whether the walk is in a loop's body (or its test or update) in the current function's
    /// own code. A binding declared there is left out of [`Throws::late`]: a build that lowers
    /// `let`, `const` and classes to `var` (TypeScript's or Babel's ES5 output) declares one
    /// `var` for the whole function, which keeps the previous iteration's value, so a read
    /// the first iteration skips (`for (…) { if (i) { u.x; … } let u = {}; }`) finds it there.
    fn in_loop(&self) -> bool {
        self.targets
            .iter()
            .any(|target| target.kind == TargetKind::Loop)
    }

    /// Records the bindings `declaration` declares in [`Throws::late`] (the first walk only): a
    /// `let` or `const` name with no initializer, `null` or an object literal, not `declare`d,
    /// not in a loop ([`Walk::in_loop`]). Every other value some minifier folds into a read
    /// written before it and deletes the read (held 2026-12-08): Vite's default build a
    /// primitive (`w.length; const w = "abc"`), SWC's an array, a function or an arrow
    /// (`g.name; const g = () => 1`), and a class lowered to ES5 a function; terser's (Vite's
    /// `minify: "terser"`, default options) a class declaration's (`K.name; class K {}`).
    fn late_variables(&mut self, declaration: &VariableDeclaration<'_>) {
        if self.in_loop() {
            return;
        }
        let Some(throws) = self.throws.as_mut().filter(|throws| throws.first) else {
            return;
        };
        if declaration.declare
            || !matches!(
                declaration.kind,
                VariableDeclarationKind::Let | VariableDeclarationKind::Const
            )
        {
            return;
        }
        for declarator in &declaration.declarations {
            solid_kernel::work::tick();
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                continue;
            };
            let folds = declarator.init.as_ref().is_some_and(|init| {
                !matches!(
                    init.get_inner_expression(),
                    Expression::NullLiteral(_) | Expression::ObjectExpression(_)
                )
            });
            if let Some(symbol) = id.symbol_id.get()
                && !folds
                && !self.scoping.symbol_flags(symbol).intersects(LATE_EXCLUDES)
            {
                throws.late.insert(symbol);
            }
        }
    }

    /// Whether `expression` is the literal `null`, or `undefined` no binding declares
    /// (through parentheses and TypeScript's wrappers).
    fn nullish_literal(&self, expression: &Expression<'_>) -> bool {
        match expression.get_inner_expression() {
            Expression::NullLiteral(_) => true,
            inner @ Expression::Identifier(identifier) => {
                identifier.name == "undefined" && self.literal_truth(inner) == Some(false)
            }
            _ => false,
        }
    }

    /// A chain of binary and logical operators, along its left operands, without recursing on
    /// its length: the innermost left operand, then each right operand in order, a logical
    /// operator's under its left operand's condition.
    fn chain<'a>(&mut self, root: &Expression<'a>)
    where
        Self: Visit<'a>,
    {
        let mut operators = Vec::new();
        let mut current = root;
        loop {
            let left = match current {
                Expression::BinaryExpression(binary) => &binary.left,
                Expression::LogicalExpression(logical) => &logical.left,
                _ => break,
            };
            solid_kernel::work::tick();
            operators.push(current);
            current = left;
        }
        self.visit_expression(current);
        for operator in operators.into_iter().rev() {
            match operator {
                Expression::BinaryExpression(binary) => self.visit_expression(&binary.right),
                Expression::LogicalExpression(logical) => {
                    let want = match logical.operator {
                        LogicalOperator::And => Want::Truthy(true),
                        LogicalOperator::Or => Want::Truthy(false),
                        LogicalOperator::Coalesce => Want::Nullish(true),
                    };
                    let condition = self.condition(&logical.left, want);
                    self.arm(&logical.right, condition);
                }
                _ => {}
            }
        }
    }

    /// A `for … in`/`of` body: runs once per item, runtime data.
    fn each(&mut self, items: Span, body: &Statement<'_>) {
        let index = self.targets.len() as u32;
        self.push_target(TargetKind::Loop);
        let start = self.reach;
        let data = Run::Unknown(Why::Data(items));
        let entry = start.and(Reach {
            client: data,
            server: data,
        });
        let outward = std::mem::replace(&mut self.outward, u32::MAX);
        self.with_reach(body.span(), entry, |walk| walk.visit_statement(body));
        let left = self.outward <= index;
        self.outward = outward.min(self.outward);
        let target = self.pop_target();
        // Control goes on after the loop however many items there are, unless the body left
        // for somewhere else (a `return`, a `throw`, a jump past the loop): then only when no
        // item made it, or through a `break`.
        self.reach = if left { entry.or(target.breaks) } else { start };
    }

    /// Past a `?.` on `object`: what follows in the chain runs when it is not nullish.
    fn optional_point(&mut self, object: &Expression<'_>) {
        let condition = self.condition(object, Want::Nullish(false));
        self.optional = Some(match self.optional {
            Some(previous) => previous.and(condition),
            None => condition,
        });
    }

    /// An expression evaluated after the chain's `?.`s so far.
    fn chained(&mut self, expression: &Expression<'_>) {
        match self.optional {
            Some(condition) => self.arm(expression, condition),
            None => self.visit_expression(expression),
        }
    }

    /// A default, evaluated when the value at `target` is `undefined`: runtime data.
    fn default(&mut self, target: Span, value: &Expression<'_>) {
        let data = Run::Unknown(Why::Data(target));
        self.arm(
            value,
            Reach {
                client: data,
                server: data,
            },
        );
    }
}
