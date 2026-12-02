//! `solid/no-unused-signal`: a signal or optimistic value that is never written (its value never
//! changes: a plain value would do), or a signal, optimistic value or store that is never read
//! (writing it has no effect), from eslint-plugin-solid's rule of the same name.
//!
//! Decided from the facts layer's signal tuples (`solid_semantic::signal_tuples`): a `const`
//! array pattern destructuring `createSignal`, `createOptimistic` or `createStore` imported from
//! Solid, whose two halves the scopes resolve every reference of.
//!
//! - **Never written**, a signal or optimistic value only: the setter is not destructured, or
//!   nothing references it, while the getter is read. A store never is: its proxy is its state,
//!   and `createStore(state)` (or `createStore(state.child)`) returns a setter that writes it,
//!   wherever the proxy goes (passed to a child, exported), so nothing in the module settles it.
//!   Not when the first argument is a function or may be one (Solid 2's writable memo,
//!   `createSignal(() => ...)`; a logical assignment `f ??= ...` may be one) or the options hold
//!   one (`equals`, `unobserved`). Fixed to a constant accessor (`const count = () => 0`,
//!   eslint-plugin-solid's suggestion) for a signal whose initial value is a literal written in
//!   place (or, in JavaScript, absent), with no options and no type arguments, no type
//!   annotation on the declarator, and every reference of the getter a call with no argument
//!   (so each still gets the same value, and nothing receives the getter where a signal's
//!   accessor and a plain function differ).
//! - **Never read**: the setter is referenced, every reference of it is a call whose result is
//!   dropped and whose arguments cannot let the value out (no updater that does more than
//!   compute the next value or mutate its draft, no value that may be a function, which Solid
//!   would call with the previous value), and the getter is not destructured or every reference
//!   of it is an own read (its value written back into its own state, in code that does not
//!   track: `setCount(count() + 1)` in an event handler, or at the module's top level outside a
//!   JSX expression container or a class field initializer). A setter nothing references is no
//!   write anyone makes: not reported (and TypeScript's TS6133 where it checks the file). The
//!   same conditions on the first argument and the options (computing a derived value runs its
//!   function), and not where the dev tools may read the state (a signal named in its options, a
//!   module reading Solid's dev registry: `getOwner().sourceMap`, `DEV`). No fix: removing the
//!   writes may remove the effects of evaluating their arguments.
//! - **Exported** declarations (`export const [a, setA] = ...`) are never reported: another
//!   module may read or write them. A setter that leaves the module (exported by name, passed,
//!   stored, returned) is not contained, so its tuple is never "never read"; a getter that
//!   leaves it is a read, so its tuple is never "never read" either. A getter that leaves it
//!   does not make a signal written: only its setter can write a signal, and only the module
//!   holds that.
//!
//! **Never duplicating TypeScript** (D12): TS6133 reports a destructured binding nothing
//! references, unless its name starts with `_` (an error under `noUnusedLocals`, the editor's
//! unused-binding hint otherwise). A case whose reported half is such a binding (`const [count,
//! setCount] = createSignal(0)`, `setCount` never referenced) is left to TypeScript wherever it
//! checks the file, as `solid_semantic::pragmas::type_checked` reads it: never reported in a
//! TypeScript dialect or under `// @ts-check`, always under `// @ts-nocheck`, and in JavaScript
//! with no pragma unless the host says it is under `checkJs` (`AnalysisOptions::checks_js`:
//! `solid_project`'s store, the Vite plugin; `false` where the host does not know). The rule
//! reads no `tsconfig.json` option. What TypeScript cannot see is reported directly: a half that
//! is not destructured (`const [count] = createSignal(0)`, `const [, setCount] = ...`), a
//! binding named `_...`, and a getter referenced only by its own writes.

use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::signal_tuples::{Binding, Initial, SignalTuple, SignalTuples, TupleKind};

use crate::{Check, CheckCx, Needs};

pub struct NoUnusedSignal;

impl Check for NoUnusedSignal {
    fn rule(&self) -> &'static str {
        "solid/no-unused-signal"
    }

    fn description(&self) -> &'static str {
        "a signal or optimistic value never written (use a plain value), or a signal, store or optimistic value never read (dead state)"
    }

    fn needs(&self) -> Needs {
        Needs::JSX
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        if !cx
            .imports()
            .imports_solid(&["createSignal", "createOptimistic", "createStore"])
        {
            return;
        }
        let tuples =
            SignalTuples::find(&cx.module.program, &cx.facts.scoping, cx.imports(), &|| {
                cx.origins()
            });
        for tuple in tuples.iter() {
            check(cx, tuple);
        }
    }
}

fn check(cx: &mut CheckCx<'_, '_>, tuple: &SignalTuple) {
    if tuple.exported
        || !matches!(tuple.initial, Initial::Absent | Initial::Value)
        || !tuple.inert_options
    {
        return;
    }
    let noun = tuple.kind.noun();
    if tuple.never_read() {
        // Only when something writes it: a setter nothing references (or none) is no dead
        // state anyone wrote, and TypeScript reports that binding (TS6133) where it checks.
        if tuple
            .setter
            .as_ref()
            .is_none_or(|setter| setter.binding.references == 0)
        {
            return;
        }
        let getter = tuple.getter.as_ref();
        let span = getter.map_or(tuple.pattern, |getter| getter.binding.span);
        let message = format!(
            "This {noun} is never read, so writing it has no effect: remove it, or read the value where the state should be used"
        );
        report(
            cx,
            Span::new(span.start, span.end),
            message,
            Vec::new(),
            getter
                .map(|getter| &getter.binding)
                .filter(|binding| typescript_sees(binding)),
        );
        return;
    }
    // A store is never reported never written: its proxy is its state, and another
    // `createStore` over it (or over one of its members), in this module or any it reaches,
    // writes it.
    if tuple.kind == TupleKind::Store {
        return;
    }
    let Some(getter) = &tuple.getter else {
        return;
    };
    if !tuple.never_written() || getter.reads == 0 {
        return;
    }
    let setter = tuple.setter.as_ref().map(|setter| &setter.binding);
    let span = setter.map_or(tuple.pattern, |setter| setter.span);
    let message = format!(
        "This {noun} is never written, so its value never changes: use a plain value, or `createMemo` if it should derive from reactive state"
    );
    let suggestions = constant_accessor(cx, tuple).into_iter().collect();
    report(
        cx,
        Span::new(span.start, span.end),
        message,
        suggestions,
        setter.filter(|binding| typescript_sees(binding)),
    );
}

/// Whether TypeScript reports the binding unused (TS6133) where it checks the file: no
/// reference, not named `_...`.
fn typescript_sees(binding: &Binding) -> bool {
    binding.references == 0 && !binding.name.starts_with('_')
}

/// Reports, unless `unused` is a binding TypeScript reports unused in a file it checks (D12):
/// a TypeScript dialect, `// @ts-check`, or JavaScript with no pragma under the host's `checkJs`
/// (`AnalysisOptions::checks_js`), as `solid_semantic::pragmas::type_checked` decides.
fn report(
    cx: &mut CheckCx<'_, '_>,
    span: Span,
    message: String,
    suggestions: Vec<Suggestion>,
    unused: Option<&Binding>,
) {
    if unused.is_some()
        && solid_semantic::pragmas::type_checked(&cx.module.program, cx.options.checks_js)
    {
        return;
    }
    cx.report(span, message, suggestions);
}

/// `const count = () => 0` for `const [count] = createSignal(0)` (see the module
/// documentation for when).
fn constant_accessor(cx: &CheckCx<'_, '_>, tuple: &SignalTuple) -> Option<Suggestion> {
    let getter = tuple.getter.as_ref()?;
    if tuple.kind != TupleKind::Signal
        || tuple.typed
        || tuple.has_options
        || !getter.calls_only
        || tuple
            .setter
            .as_ref()
            .is_some_and(|setter| setter.binding.references > 0)
    {
        return None;
    }
    let value = match tuple.argument {
        None if !cx.module.program.source_type.is_typescript() => "undefined",
        None => return None,
        Some(span) if tuple.literal => &cx.source()[span.start as usize..span.end as usize],
        Some(_) => return None,
    };
    let declarator = tuple.declarator;
    Some(Suggestion::new(
        "Replace with a constant accessor",
        vec![Edit::new(
            Span::new(declarator.start, declarator.end),
            format!("{} = () => {value}", getter.binding.name),
        )],
    ))
}
