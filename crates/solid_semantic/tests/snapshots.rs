//! The snapshot fact (`solid_semantic::snapshots`): which `const`s of a component hold a value
//! read once, which computations re-run, which functions run after their anchor, and linear
//! cost on many captures, many closures, deep nesting and long derived chains. Runtime agreement
//! (the captured value stale, the read at the use fresh, under Solid 2.0.4) is
//! `solid_equiv/tests/stale_captures.rs`.

use std::fmt::Write as _;

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Function};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, FnId, Host, Scheduled};
use solid_semantic::components::ComponentShapes;
use solid_semantic::evaluation::{Evaluation, Inputs, Reruns};
use solid_semantic::snapshots::{
    After, Captures, Member, Premises, Settled, Snapshot, Source, Sources, Timing, may_be_opaque,
};
use solid_semantic::{Imports, Origins, Values, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// Every input built eagerly (the host builds them on first use).
struct Eager {
    scoping: Scoping,
    imports: Imports,
    calls: Calls,
    values: Values,
    origins: Origins,
    evaluation: Evaluation,
}

impl Sources for Eager {
    fn scoping(&self) -> &Scoping {
        &self.scoping
    }
    fn imports(&self) -> &Imports {
        &self.imports
    }
    fn origins(&self) -> &Origins {
        &self.origins
    }
    fn calls(&self) -> &Calls {
        &self.calls
    }
    fn reruns(&self, expression: &Expression<'_>) -> Reruns {
        let inputs = Inputs {
            scoping: &self.scoping,
            calls: &self.calls,
            values: &self.values,
            origins: &self.origins,
            imports: &self.imports,
        };
        self.evaluation.of(&inputs, expression)
    }
}

struct Facts {
    source: String,
    eager: Eager,
    settled: Settled,
    /// Each component's function, captures and timing.
    components: Vec<(FnId, Captures, Option<Timing>)>,
}

fn facts(source: &str) -> Facts {
    facts_with(source, Premises::default())
}

fn facts_with(source: &str, premises: Premises) -> Facts {
    let source = format!("{source}\nexport {{}};");
    let allocator = Allocator::default();
    let document = Document::new(&source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let opaque = may_be_opaque(&module.program, &scoping);
    let eager = Eager {
        scoping,
        imports,
        calls,
        values,
        origins,
        evaluation: Evaluation::new(),
    };
    let shapes = ComponentShapes::find(&module.program);
    let settled = Settled::find(&eager.calls);
    struct Found<'e> {
        shapes: &'e ComponentShapes,
        eager: &'e Eager,
        settled: &'e Settled,
        opaque: bool,
        premises: Premises,
        found: Vec<(FnId, Captures, Option<Timing>)>,
    }
    impl<'a> Visit<'a> for Found<'_> {
        fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
            if self.shapes.contains(function.node_id())
                && let Some(body) = &function.body
            {
                let captures =
                    Captures::find(&function.params, &body.statements, self.eager, self.opaque);
                let calls = &self.eager.calls;
                let id = calls.function(function.node_id()).unwrap();
                let timing = (!calls.opaque()).then(|| {
                    Timing::find(calls, self.settled, id, captures.props(), self.premises)
                });
                self.found.push((id, captures, timing));
            }
            walk::walk_function(self, function, flags);
        }
    }
    let mut found = Found {
        shapes: &shapes,
        eager: &eager,
        settled: &settled,
        opaque,
        premises,
        found: Vec::new(),
    };
    found.visit_program(&module.program);
    let components = found.found;
    Facts {
        source,
        eager,
        settled,
        components,
    }
}

impl Facts {
    fn symbol(&self, name: &str) -> SymbolId {
        self.eager
            .scoping
            .symbol_ids()
            .find(|&symbol| self.eager.scoping.symbol_name(symbol) == name)
            .unwrap_or_else(|| panic!("no binding {name}"))
    }

    fn snapshot(&self, name: &str) -> Option<&Snapshot> {
        let symbol = self.symbol(name);
        self.components
            .iter()
            .find_map(|(_, captures, _)| captures.snapshot(symbol))
    }

    /// The source a snapshot named `name` was read from, if it is one (intended ones too; one
    /// that waits on a computed source only if that changes).
    fn source(&self, name: &str) -> Option<Source> {
        let snapshot = self.snapshot(name)?;
        if let Some(computed) = snapshot.pending {
            let changes = self.components.iter().any(|(_, _, timing)| {
                timing
                    .as_ref()
                    .is_some_and(|timing| timing.changes(&self.settled, computed))
            });
            if !changes {
                return None;
            }
        }
        Some(snapshot.source)
    }

    fn at(&self, marker: &str) -> FnId {
        let offset = self
            .source
            .find(marker)
            .unwrap_or_else(|| panic!("no {marker}"));
        self.eager.calls.enclosing(offset as u32)
    }

    /// The first component's timing.
    fn timing(&self) -> &Timing {
        self.components[0].2.as_ref().expect("a timing")
    }

    fn reruns(&self, marker: &str) -> Option<solid_semantic::snapshots::Rerun> {
        self.timing().reruns(&self.settled, self.at(marker))
    }

    fn after_any(&self, marker: &str) -> Option<After> {
        self.timing().after(self.at(marker))
    }

    /// The role `After` names for the function holding `marker`, when its anchor is the
    /// function holding `anchor`.
    fn after(&self, marker: &str, anchor: &str) -> Option<Scheduled> {
        let After { role, anchor: at } = self.after_any(marker)?;
        (at == self.at(anchor)).then_some(role)
    }
}

#[test]
fn sources() {
    let f = facts(
        "import { createSignal, createMemo, createStore, merge, splitProps } from 'solid-js';\nexport function A(raw) {\n  'body';\n  const props = merge({ a: 1 }, raw);\n  const [local, rest] = splitProps(raw, ['b']);\n  const [count, setCount] = createSignal(0);\n  const [state, setState] = createStore({ user: { name: '' } });\n  const double = createMemo(() => count() * 2);\n  const overProp = createMemo(() => raw.n);\n  const [still] = createSignal(1);\n  setCount(1); setState('user', 'name', 'b');\n  const p = raw.a;\n  const m = props.a;\n  const l = local.b;\n  const c = count();\n  const d = double();\n  const o = overProp();\n  const s = state.user.name;\n  const { name } = state.user;\n  const [first] = [count()];\n  const never = still();\n  const sum = count() + raw.a;\n  const late = SIZE ? raw.a : 0;\n  const both = raw.a ? raw.b : 0;\n  return <i />;\n}\nconst SIZE = 1;",
    );
    assert_eq!(f.source("p"), Some(Source::Props));
    assert_eq!(f.source("m"), Some(Source::Props));
    assert_eq!(f.source("l"), Some(Source::Props));
    assert_eq!(f.source("c"), Some(Source::Signal));
    assert_eq!(f.source("d"), Some(Source::Memo));
    // A memo over a prop changes when its function re-runs (the props premise).
    assert_eq!(f.source("o"), Some(Source::Memo));
    assert_eq!(f.source("s"), Some(Source::Store));
    assert_eq!(f.source("name"), Some(Source::Store));
    let name = f.snapshot("name").unwrap();
    assert_eq!(name.member, Some(Member::Key("name".to_owned())));
    // An array literal is no read; a signal nothing writes never changes.
    assert_eq!(f.source("first"), None);
    assert_eq!(f.source("never"), None);
    // The first source in evaluation order; derived from more than one read.
    let sum = f.snapshot("sum").unwrap();
    assert_eq!(sum.source, Source::Signal);
    assert!(sum.derived);
    // A read only on a branch that may not run is no evidence; the test's is.
    assert_eq!(f.source("late"), None);
    assert_eq!(f.source("both"), Some(Source::Props));
    // The component's snapshots, in source order (`never` waits on a signal nothing writes).
    let names: Vec<&str> = f.components[0]
        .1
        .iter()
        .map(|(symbol, _)| f.eager.scoping.symbol_name(symbol))
        .collect();
    assert_eq!(
        names,
        [
            "p", "m", "l", "c", "d", "o", "s", "name", "never", "sum", "both"
        ]
    );
}

#[test]
fn not_snapshots() {
    let f = facts(
        "import { createSignal } from 'solid-js';\nexport function A(props) {\n  const [u, setU] = createSignal({ a: 1 });\n  setU({ a: 2 });\n  const call = compute(props.a);\n  const method = u().get();\n  const arg = u(1);\n  const optional = u?.();\n  const object = { a: props.a };\n  const whole = props;\n  const { a } = props;\n  const { b } = props.v;\n  const computed = props[key];\n  const written = props.a + step;\n  let step = 1; step = 2;\n  return <i />;\n}\nfunction lower(props) { const x = props.x; return <i />; }",
    );
    for name in [
        "call", "method", "arg", "optional", "object", "whole", "a", "b", "computed", "written",
        "x",
    ] {
        assert_eq!(f.source(name), None, "{name}");
    }
}

#[test]
fn intended_snapshots() {
    let f = facts(
        "export function A(props) {\n  const initialA = props.a;\n  const start = props.defaultValue;\n  const c = props.children;\n  const staticB = props.b;\n  const plain = props.b;\n  return <i />;\n}",
    );
    for name in ["initialA", "start", "c", "staticB"] {
        let snapshot = f.snapshot(name).unwrap();
        assert!(snapshot.intended, "{name}");
    }
    assert!(!f.snapshot("plain").unwrap().intended);
}

#[test]
fn candidates_for_the_type_layer() {
    let f = facts(
        "import * as lib from './lib';\nimport { make } from './make';\nexport function A(props) {\n  const value = make();\n  const member = lib.read();\n  const prop = props.count();\n  const unstable = get();\n  let f = make; const g = f();\n  return <i />;\n}",
    );
    for name in ["value", "member", "prop"] {
        let snapshot = f.snapshot(name).unwrap();
        assert_eq!(snapshot.source, Source::Accessor, "{name}");
        assert_eq!(snapshot.candidates.len(), 1, "{name}");
    }
    let member = f.snapshot("member").unwrap();
    assert_eq!(member.candidates[0].property.as_deref(), Some("read"));
    // A global, a binding written: not stable.
    assert_eq!(f.source("unstable"), None);
    assert_eq!(f.source("g"), None);
}

#[test]
fn reruns() {
    let f = facts(
        "import { createSignal, createMemo, createEffect, createStore, untrack } from 'solid-js';\nexport function A(props) {\n  const [n, setN] = createSignal(0);\n  const [still] = createSignal(0);\n  const [state, setState] = createStore({ a: 1 });\n  setN(1); setState('a', 2);\n  createMemo(() => { 'signal'; return n(); });\n  createMemo(() => { 'prop'; return props.a; });\n  createMemo(() => { 'store'; return state.a; });\n  createMemo(() => { 'still'; return still(); });\n  createMemo(() => { 'branch'; return x && n(); });\n  createMemo(() => { 'untracked'; return untrack(() => n()); });\n  const m = createMemo(() => props.b);\n  createMemo(() => { 'chain'; return m(); });\n  createEffect(() => { 'compute'; return props.c; }, () => {});\n  return <p>{() => { 'inserted'; return n(); }}</p>;\n}",
    );
    let reruns = |marker: &str| f.reruns(marker);
    assert!(!reruns("'signal'").unwrap().premise);
    assert!(reruns("'prop'").unwrap().premise);
    assert!(reruns("'store'").is_some());
    assert!(reruns("'chain'").is_some());
    assert!(reruns("'compute'").is_some());
    assert!(reruns("'inserted'").is_some());
    assert_eq!(reruns("'still'"), None);
    assert_eq!(reruns("'branch'"), None);
    assert_eq!(reruns("'untracked'"), None);
    assert_eq!(
        f.settled.tracking(f.at("'inserted'")),
        Some(Scheduled::Inserted)
    );
}

#[test]
fn after() {
    let f = facts(
        "import { createEffect, createMemo, createRoot, onCleanup, onSettled, untrack } from 'solid-js';\nexport function A(props) {\n  'body';\n  const send = () => { 'helper'; };\n  setTimeout(() => { 'timer'; });\n  queueMicrotask(() => { 'micro'; });\n  new ResizeObserver(() => { 'observer'; });\n  onCleanup(() => { 'cleanup'; });\n  createRoot((dispose) => { onCleanup(() => { 'rooted'; }); dispose(); });\n  createEffect(() => props.page, () => { 'effect'; });\n  createEffect(() => 0, () => { 'once'; });\n  createMemo(() => props.on && untrack(() => { 'untracked'; }));\n  createMemo(() => untrack(() => { 'never'; }));\n  onSettled(() => { setTimeout(() => { 'settled'; }); });\n  (() => { 'iife'; })();\n  return <button onClick={() => { 'handler'; send(); (() => { 'nested'; })(); helper(() => { 'passed'; }); }} />;\n}",
    );
    assert_eq!(f.after("'handler'", "'body'"), Some(Scheduled::Handler));
    assert_eq!(f.after("'helper'", "'body'"), Some(Scheduled::Handler));
    assert_eq!(f.after("'nested'", "'body'"), Some(Scheduled::Handler));
    assert_eq!(f.after("'timer'", "'body'"), Some(Scheduled::Timer));
    assert_eq!(f.after("'observer'", "'body'"), Some(Scheduled::Observer));
    assert_eq!(f.after("'cleanup'", "'body'"), Some(Scheduled::Cleanup));
    assert_eq!(f.after("'effect'", "'body'"), Some(Scheduled::Effect));
    assert_eq!(
        f.after("'untracked'", "'body'"),
        Some(Scheduled::Computation)
    );
    // Anchored at the function that registers it.
    assert!(f.after_any("'settled'").is_some());
    for marker in [
        "'micro'", "'rooted'", "'once'", "'never'", "'iife'", "'passed'", "'body'",
    ] {
        assert_eq!(f.after_any(marker), None, "{marker}");
    }
    // A universal renderer binds event props its own way.
    let f = facts_with(
        "export function A() { return <box onClick={() => { 'handler'; }} />; }",
        Premises { universal: true },
    );
    assert_eq!(f.after_any("'handler'"), None);
}

#[test]
fn opaque_modules_decide_nothing() {
    let f = facts("export function A(props) { const id = props.id; eval('x'); return <i />; }");
    assert_eq!(f.source("id"), None);
}

/// Many captures, many closures, deep nesting of closures, long derived chains: each answer is
/// linear in the module.
#[test]
fn linear() {
    fn measure(source: &str) {
        let facts = facts(source);
        std::hint::black_box(facts.components.len());
    }
    // Many captures, each used in a handler.
    scaling::assert_linear(
        "snapshots many-captures",
        200,
        |n| {
            let mut source = String::from("export function A(props) {\n");
            for index in 0..n {
                writeln!(source, "  const c{index} = props.p{index};").unwrap();
            }
            source.push_str("  return <button onClick={() => log(");
            for index in 0..n {
                write!(source, "c{index}, ").unwrap();
            }
            source.push_str(")} />;\n}");
            source
        },
        |source| measure(source),
    );
    // Many closures reading one capture.
    scaling::assert_linear(
        "snapshots many-closures",
        200,
        |n| {
            let mut source = String::from(
                "import { createMemo, onCleanup } from 'solid-js';\nexport function A(props) {\n  const id = props.id;\n",
            );
            for index in 0..n {
                writeln!(
                    source,
                    "  setTimeout(() => log(id, {index})); onCleanup(() => log(id)); createMemo(() => props.x{index} && untrack(() => id));"
                )
                .unwrap();
            }
            source.push_str("  return <i />;\n}");
            source
        },
        |source| measure(source),
    );
    // Closures nested deep, each in a handler's helper.
    scaling::assert_linear(
        "snapshots deep-closures",
        100,
        |n| {
            let mut source = String::from(
                "export function A(props) {\n  const id = props.id;\n  const f0 = () => log(id);\n",
            );
            for index in 1..n {
                writeln!(source, "  const f{index} = () => f{}();", index - 1).unwrap();
            }
            writeln!(
                source,
                "  return <button onClick={{() => f{}()}} />;\n}}",
                n - 1
            )
            .unwrap();
            source
        },
        |source| measure(source),
    );
    scaling::assert_linear(
        "snapshots nested-arrows",
        24,
        |n| {
            let mut source = String::from(
                "export function A(props) {\n  const id = props.id;\n  return <button onClick={() => ",
            );
            for _ in 0..n {
                source.push_str("(() => ");
            }
            source.push_str("log(id)");
            for _ in 0..n {
                source.push_str(")()");
            }
            source.push_str("} />;\n}");
            source
        },
        |source| measure(source),
    );
    // A long derived chain: one initializer of n reads.
    scaling::assert_linear(
        "snapshots derived-chain",
        200,
        |n| {
            let mut source = String::from("export function A(props) {\n  const sum = props.a0");
            for index in 1..n {
                write!(source, " + props.a{index}").unwrap();
            }
            source.push_str(";\n  return <i>{sum}</i>;\n}");
            source
        },
        |source| measure(source),
    );
    // Many components, each with its captures and closures: one timing per component.
    scaling::assert_linear(
        "snapshots many-components",
        100,
        |n| {
            let mut source = String::from("import { createMemo, onCleanup } from 'solid-js';\n");
            for index in 0..n {
                writeln!(
                    source,
                    "export function C{index}(props) {{ const id = props.id; createMemo(() => props.x && untrack(() => id)); onCleanup(() => log(id)); return <button onClick={{() => log(id)}} />; }}"
                )
                .unwrap();
            }
            source
        },
        |source| measure(source),
    );
    // Memos computed from memos: the re-run fixed point.
    scaling::assert_linear(
        "snapshots memo-chain",
        200,
        |n| {
            let mut source = String::from(
                "import { createMemo } from 'solid-js';\nexport function A(props) {\n  const m0 = createMemo(() => props.a);\n",
            );
            for index in 1..n {
                writeln!(
                    source,
                    "  const m{index} = createMemo(() => m{}());",
                    index - 1
                )
                .unwrap();
            }
            writeln!(
                source,
                "  const v = m{}();\n  return <i>{{v}}</i>;\n}}",
                n - 1
            )
            .unwrap();
            source
        },
        |source| measure(source),
    );
}
