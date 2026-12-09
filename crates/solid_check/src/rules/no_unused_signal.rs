//! `solid/no-unused-signal`: a signal that is never written (its value never changes: a plain
//! value would do) or never read (writing it has no effect), from eslint-plugin-solid's rule of
//! the same name, narrowed to what the facts settle exactly.
//!
//! Decided from the facts layer's signal tuples (`solid_semantic::signal_tuples`), built on the
//! call-graph facts (`solid_semantic::calls`, `CheckCx::calls`): a proven `createSignal` call
//! (Solid 2's own, by its import binding) destructured in the standard `const` shape, with no
//! argument or a primitive literal one (a string, number, bigint, boolean, `null` or a template
//! with no expression) and no options; every value use of each half as the call graph
//! classifies it. Stores, optimistic values, other initial values and options are never
//! reported. The call-graph facts are built only in a module where a light pre-check
//! (`SignalTuples::may_report`, a necessary condition of a report) leaves a tuple possible.
//!
//! - **Never written**: the setter is not destructured, or has no value use (a type-only
//!   reference writes nothing), while the getter is read.
//! - **Never read**: the setter has a value use, every one of them is a call whose result is
//!   dropped and whose arguments cannot let the value out (a value that is never a function, or
//!   an updater computing a primitive from its parameter), and the getter is not destructured or
//!   has no value use. Every use of the getter is a read, `setCount(count() + 1)` included: no
//!   code is provably untracked (an event handler may be dispatched from a computation, and a
//!   module first evaluated synchronously inside one runs its body in its tracking scope). An
//!   updater's parameter counts as inert only while every value written is a non-bigint
//!   primitive. A setter nothing references is no write anyone makes: not reported (and
//!   TypeScript's TS6133 where it checks the file).
//! - Neither in a module that imports Solid's `DEV` or `getOwner`, binds a Solid module as a
//!   whole (a namespace or default import, a dynamic `import()` or `require` that may load
//!   one), or reads an owner's `sourceMap`: the dev tools may read and write any signal of an
//!   owner, and an owner handle passed to another module reaches them.
//! - **Exported** declarations (`export const [a, setA] = ...`) are never reported: another
//!   module may read or write them. A setter that leaves the module (exported by name, passed,
//!   stored, returned) is not contained, so its tuple is never "never read"; a getter that
//!   leaves it is a read, so its tuple is never "never read" either. A getter that leaves it
//!   does not make a signal written: only its setter can write a signal, and only the module
//!   holds that.
//!
//! **No fix**: the plugin's constant accessor (`const count = () => 0`) is not offered.
//!
//! **Never duplicating TypeScript** (D12): TS6133 reports a destructured binding nothing
//! references, unless its name starts with `_` (an error under `noUnusedLocals`, the editor's
//! unused-binding hint otherwise). A case whose reported half is such a binding (`const [count,
//! setCount] = createSignal(0)`, `setCount` never referenced) is left to TypeScript wherever it
//! may check the file, as the coverage fact reads it (`TypeScope::may_be_checked`): never
//! reported in a TypeScript dialect or under `// @ts-check`, always under `// @ts-nocheck`, and
//! in JavaScript with no pragma only where the host knows no checking program holds the file
//! (`solid_project`'s store, the Vite plugin's `checkJs`; a host that cannot tell counts as
//! checking, D12). The rule reads no `tsconfig.json` option. What TypeScript cannot see is reported directly: a half that
//! is not destructured (`const [count] = createSignal(0)`, `const [, setCount] = ...`), a
//! binding named `_...`.

use solid_kernel::Span;
use solid_semantic::signal_tuples::{Binding, SignalTuple, SignalTuples};

use crate::{Check, CheckCx, Needs};

pub struct NoUnusedSignal;

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoUnusedSignal, crate::Presets::v2(1, 2));

impl Check for NoUnusedSignal {
    fn rule(&self) -> &'static str {
        "solid/no-unused-signal"
    }

    fn description(&self) -> &'static str {
        "a signal never written (use a plain value) or never read (dead state)"
    }

    /// Review 3 F1: Solid's signals and their reads, whoever compiles the JSX.
    fn premise_outside_jsx(&self) -> bool {
        true
    }

    fn needs(&self) -> Needs {
        Needs::JSX | Needs::COVERAGE
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // The call-graph facts are built only where a tuple may be reported.
        if !SignalTuples::may_report(&cx.module.program, &cx.facts.scoping, cx.imports()) {
            return;
        }
        let tuples = SignalTuples::find(
            &cx.module.program,
            &cx.facts.scoping,
            cx.imports(),
            cx.calls(),
            &|| cx.origins(),
        );
        for tuple in tuples.iter() {
            check(cx, tuple);
        }
    }
}

fn check(cx: &mut CheckCx<'_, '_>, tuple: &SignalTuple) {
    if tuple.exported {
        return;
    }
    if tuple.never_read() {
        // Only when something writes it: a setter nothing references (or none) is no dead
        // state anyone wrote, and TypeScript reports that binding (TS6133) where it checks.
        if tuple
            .setter
            .as_ref()
            .is_none_or(|setter| setter.binding.uses == 0)
        {
            return;
        }
        let getter = tuple.getter.as_ref();
        let span = getter.map_or(tuple.pattern, |getter| getter.span);
        report(
            cx,
            Span::new(span.start, span.end),
            "This signal is never read, so writing it has no effect: remove it, or read the value where the state should be used",
            getter.filter(|binding| typescript_sees(binding)),
        );
        return;
    }
    if !tuple.never_written() || tuple.getter.as_ref().is_none_or(|getter| getter.uses == 0) {
        return;
    }
    let setter = tuple.setter.as_ref().map(|setter| &setter.binding);
    let span = setter.map_or(tuple.pattern, |setter| setter.span);
    report(
        cx,
        Span::new(span.start, span.end),
        "This signal is never written, so its value never changes: use a plain value, or `createMemo` if it should derive from reactive state",
        setter.filter(|binding| typescript_sees(binding)),
    );
}

/// Whether TypeScript reports the binding unused (TS6133) where it checks the file: no
/// reference, not named `_...`.
fn typescript_sees(binding: &Binding) -> bool {
    binding.references == 0 && !binding.name.starts_with('_')
}

/// Reports, unless `unused` is a binding TypeScript reports unused in a file it may check
/// (D12): a TypeScript dialect, `// @ts-check`, or JavaScript with no pragma unless the host
/// knows no checking program holds it (the coverage fact, asked only here, at a report).
fn report(cx: &mut CheckCx<'_, '_>, span: Span, message: &str, unused: Option<&Binding>) {
    if unused.is_some() && cx.type_scope().may_be_checked() {
        return;
    }
    cx.report(span, message.to_owned(), Vec::new());
}
