//! `solid/no-unused-signal`: a signal that is never written (its value never changes: a plain
//! value would do) or never read (writing it has no effect), from eslint-plugin-solid's rule of
//! the same name, narrowed to what the facts settle exactly.
//!
//! Decided from the facts layer's signal tuples (`solid_semantic::signal_tuples`): a `const`
//! array pattern destructuring `createSignal` imported from Solid, with no argument or a
//! primitive literal one (a string, number, bigint, boolean, `null` or a template with no
//! expression) and no options, whose two halves the scopes resolve every reference of. Stores,
//! optimistic values, other initial values and options are never reported.
//!
//! - **Never written**: the setter is not destructured, or nothing references it, while the
//!   getter is read.
//! - **Never read**: the setter is referenced, every reference of it is a call whose result is
//!   dropped and whose arguments cannot let the value out (a value that is never a function, or
//!   an updater computing a primitive from its parameter), and the getter is not destructured or
//!   every reference of it is an own read (its value written back into its own state, in code
//!   that does not track: `setCount(count() + 1)` in an event handler, or at the module's top
//!   level outside a JSX expression container or a class field initializer). A read of the
//!   value counts as inert only while every value written is a non-bigint primitive. A setter
//!   nothing references is no write anyone makes: not reported (and TypeScript's TS6133 where it
//!   checks the file).
//! - Neither in a module that imports Solid's `DEV` or `getOwner` or reads an owner's
//!   `sourceMap`: the dev tools may read and write any signal of an owner, and an owner handle
//!   passed to another module reaches them.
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
//! checks the file, as `solid_semantic::pragmas::type_checked` reads it: never reported in a
//! TypeScript dialect or under `// @ts-check`, always under `// @ts-nocheck`, and in JavaScript
//! with no pragma unless the host says it is under `checkJs` (`AnalysisOptions::checks_js`:
//! `solid_project`'s store, the Vite plugin; `false` where the host does not know). The rule
//! reads no `tsconfig.json` option. What TypeScript cannot see is reported directly: a half that
//! is not destructured (`const [count] = createSignal(0)`, `const [, setCount] = ...`), a
//! binding named `_...`, and a getter referenced only by its own writes.

use solid_kernel::Span;
use solid_semantic::signal_tuples::{Binding, SignalTuple, SignalTuples};

use crate::{Check, CheckCx, Needs};

pub struct NoUnusedSignal;

impl Check for NoUnusedSignal {
    fn rule(&self) -> &'static str {
        "solid/no-unused-signal"
    }

    fn description(&self) -> &'static str {
        "a signal never written (use a plain value) or never read (dead state)"
    }

    fn needs(&self) -> Needs {
        Needs::JSX
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        if !cx.imports().imports_solid(&["createSignal"]) {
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
    if tuple.exported {
        return;
    }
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
        report(
            cx,
            Span::new(span.start, span.end),
            "This signal is never read, so writing it has no effect: remove it, or read the value where the state should be used",
            getter
                .map(|getter| &getter.binding)
                .filter(|binding| typescript_sees(binding)),
        );
        return;
    }
    if !tuple.never_written() || tuple.getter.as_ref().is_none_or(|getter| getter.reads == 0) {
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

/// Reports, unless `unused` is a binding TypeScript reports unused in a file it checks (D12):
/// a TypeScript dialect, `// @ts-check`, or JavaScript with no pragma under the host's `checkJs`
/// (`AnalysisOptions::checks_js`), as `solid_semantic::pragmas::type_checked` decides.
fn report(cx: &mut CheckCx<'_, '_>, span: Span, message: &str, unused: Option<&Binding>) {
    if unused.is_some()
        && solid_semantic::pragmas::type_checked(&cx.module.program, cx.options.checks_js)
    {
        return;
    }
    cx.report(span, message.to_owned(), Vec::new());
}
