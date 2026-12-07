//! F1's claims that rest on built-ins (`effects::completes`' `premise`, `TUPLE`, `RENDERS`,
//! `Hazard::Client`): each holds only where F4 answers that the module leaves the built-ins
//! Solid 2.0.4's code relies on intact. Each row replaces (or only touches) one group and asks
//! `executes` at its markers, beside a twin that leaves it alone. `solid_equiv`'s
//! `tests/executes.rs` (the `F4` anchors) runs the replacements that throw under Solid 2.0.4.

use oxc_allocator::Allocator;
use oxc_span::Span;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::components::ComponentShapes;
use solid_semantic::effects::{Ask, Builds, Completion, Context, Oracle};
use solid_semantic::executes::{Exec, Executes};
use solid_semantic::intrinsics::Intrinsics;
use solid_semantic::modes::Modes;
use solid_semantic::{Imports, build_scoping};

const IMPORTS: &str = "import { createSignal, createStore, createMemo, createEffect, createRenderEffect } from \"solid-js\";\n";

/// `key client server` at each marker `void "@key"` of `body` (after [`IMPORTS`]): `P` where
/// `executes` proves it runs in that build, `U` otherwise.
fn answers(body: &str) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    let allocator = Allocator::default();
    let document = Document::new(&source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("parses");
    let program = &module.program;
    let scoping = build_scoping(&module);
    let imports = Imports::find(program);
    let modes = Modes::find(program, &scoping, &imports, None);
    let calls = Calls::find(program, &scoping, &imports, Host::SOLID);
    let intrinsics = Intrinsics::find(program, &scoping);
    let completion = Completion::of(
        program,
        &scoping,
        &calls,
        &imports,
        &solid_semantic::JsxFacts::default(),
        solid_semantic::effects::Attests::default(),
        &|group| intrinsics.intact(group),
    );
    let shapes = ComponentShapes::find_used(program, &calls);
    let context = Context::default();
    let ready = |symbol| imports.from_solid(symbol);
    let markers: Vec<(String, Span)> = source
        .match_indices("\"@")
        .map(|(at, _)| {
            let end = source[at + 1..].find('"').unwrap() + at + 2;
            (
                source[at + 2..end - 1].to_owned(),
                Span::new(at as u32, end as u32),
            )
        })
        .collect();
    let mut found = vec![String::new(); markers.len()];
    for (index, (key, _)) in markers.iter().enumerate() {
        found[index] = key.clone();
    }
    for builds in [Builds::Client, Builds::Server] {
        let reach = |span| match builds {
            Builds::Server => modes.of(span).server,
            _ => modes.of(span).client,
        };
        let oracle = Oracle {
            scoping: &scoping,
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
            builds,
            suspends: false,
        };
        completion.vouch_renders(&|group| intrinsics.intact(group));
        let executes = Executes::find(&calls, &completion, &oracle, ask, &|node| {
            shapes.contains(node)
        });
        for (index, (_, span)) in markers.iter().enumerate() {
            let proven = executes.of(&calls, &completion, &oracle, *span) == Exec::Proven;
            found[index].push_str(if proven { " P" } else { " U" });
        }
    }
    found
}

/// Replaces `Array.prototype[Symbol.iterator]` (every group: a key the module does not spell).
const ITERATOR: &str = "Array.prototype[Symbol.iterator] = function* () {};\n";
/// Writes `Function.prototype.bind` (`Function` reaches the global object: opaque).
const BIND: &str = "Function.prototype.bind = function () { throw 0; };\n";
/// Touches the timers alone (a global timer written).
const TIMERS: &str = "export function later() { queueMicrotask = () => {}; }\n";
/// Touches the listeners alone (a member `handleEvent` written).
const LISTENERS: &str = "export function later() { const o: any = {}; o.handleEvent = 0; }\n";
/// Touches the DOM alone (a member `cloneNode` written).
const DOM: &str = "export function later() { const o: any = {}; o.cloneNode = 0; }\n";
/// Touches `Array`'s methods alone (a member `at` written).
const ARRAYS: &str = "export function later() { const o: any = {}; o.at = 0; }\n";
/// Touches `Object`'s statics alone (a member `assign` written).
const STATICS: &str = "export function later() { const o: any = {}; o.assign = 0; }\n";
/// Touches `Object.prototype` alone (a string holding `__proto__`, code an unseen evaluator
/// may run).
const PROTO: &str = "export function later() { return JSON.parse(\"{\\\"__proto__\\\": {}}\"); }\n";

fn check(rows: &[(&str, String, &[&str])]) {
    let mut failures = Vec::new();
    for (name, body, expected) in rows {
        let found = answers(body);
        if found != *expected {
            failures.push(format!(
                "{name}: found {found:?}, expected {expected:?}\n{body}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn a_tuple_and_a_signal_need_arrays_and_functions() {
    let tuple = "const [r, w] = createSignal(0); void \"@a\";\nconst [s] = createStore({ a: 1 }); void \"@b\";";
    check(&[
        (
            "twin: nothing replaced",
            tuple.to_owned(),
            &["a P P", "b P P"],
        ),
        (
            "the iterator replaced",
            format!("{ITERATOR}{tuple}"),
            &["a U U", "b U U"],
        ),
        // After the markers: F4 reads the whole module, not its order.
        (
            "the iterator replaced after",
            format!("{tuple}\n{ITERATOR}"),
            &["a U U", "b U U"],
        ),
        (
            "bind replaced",
            format!("{BIND}{tuple}"),
            &["a U U", "b U U"],
        ),
        (
            "a plain call, bind replaced after",
            format!("createSignal(0); void \"@a\";\n{BIND}"),
            &["a U U"],
        ),
        (
            "twin: the timers touched",
            format!("{TIMERS}{tuple}"),
            &["a P P", "b P P"],
        ),
        (
            "twin: the listeners touched",
            format!("{LISTENERS}{tuple}"),
            &["a P P", "b P P"],
        ),
        (
            "twin: the DOM touched",
            format!("{DOM}{tuple}"),
            &["a P P", "b P P"],
        ),
        (
            "twin: the statics touched",
            format!("{STATICS}{tuple}"),
            &["a P P", "b P P"],
        ),
        (
            "an array method touched",
            format!("{ARRAYS}{tuple}"),
            &["a U U", "b U U"],
        ),
    ]);
}

#[test]
fn a_memo_an_effect_and_a_derived_store_need_the_timers_too() {
    let after = "createMemo(() => { throw 0; }); void \"@a\";\ncreateEffect(() => 1, () => {}); void \"@b\";\ncreateRenderEffect(() => 1, () => {}); void \"@c\";";
    // Client build: a derived store's derive is caught by the projection.
    let derived = "createStore({ a: 1 }, { shallow: true }); void \"@e\";\ncreateStore((d) => {}, { a: 1 }); void \"@d\";";
    check(&[
        (
            "twin: nothing replaced",
            after.to_owned(),
            &["a P P", "b P P", "c P P"],
        ),
        (
            "the timers touched",
            format!("{TIMERS}{after}"),
            &["a U U", "b U U", "c U U"],
        ),
        (
            "the iterator replaced",
            format!("{ITERATOR}{after}"),
            &["a U U", "b U U", "c U U"],
        ),
        (
            "twin: the DOM touched",
            format!("{DOM}{after}"),
            &["a P P", "b P P", "c P P"],
        ),
        (
            "twin: stores, nothing replaced",
            derived.to_owned(),
            &["e P U", "d P U"],
        ),
        // The seed-and-options store needs no timer; the derived one does.
        (
            "stores, the timers touched",
            format!("{TIMERS}{derived}"),
            &["e P U", "d U U"],
        ),
        (
            "stores, the iterator replaced",
            format!("{ITERATOR}{derived}"),
            &["e U U", "d U U"],
        ),
    ]);
}

#[test]
fn a_compute_function_runs_at_creation_only_where_its_call_can() {
    let computes = "export function App() { createMemo(() => { void \"@a\"; return 1; }); createEffect(() => { void \"@b\"; }, () => {}); return <p />; }";
    check(&[
        (
            "twin: nothing replaced",
            computes.to_owned(),
            &["a P P", "b P P"],
        ),
        (
            "the timers touched",
            format!("{TIMERS}{computes}"),
            &["a U U", "b U U"],
        ),
        (
            "the iterator replaced after",
            format!("{computes}\n{ITERATOR}"),
            &["a U U", "b U U"],
        ),
        (
            "twin: the listeners touched",
            format!("{LISTENERS}{computes}"),
            &["a P P", "b P P"],
        ),
    ]);
}

#[test]
fn a_component_is_called_only_where_create_component_can() {
    let rendered = "function Row() { void \"@a\"; return null; }\nexport function App() { void \"@b\"; return <div><Row /></div>; }";
    check(&[
        (
            "twin: nothing replaced",
            rendered.to_owned(),
            &["a P P", "b P P"],
        ),
        (
            "the statics touched",
            format!("{STATICS}{rendered}"),
            &["a U U", "b U U"],
        ),
        (
            "bind replaced after",
            format!("{rendered}\n{BIND}"),
            &["a U U", "b U U"],
        ),
        (
            "twin: the timers touched",
            format!("{TIMERS}{rendered}"),
            &["a P P", "b P P"],
        ),
        (
            "twin: an array method touched",
            format!("{ARRAYS}{rendered}"),
            &["a P P", "b P P"],
        ),
    ]);
}

#[test]
fn a_native_element_needs_the_dom_in_the_client_build() {
    let elements = "const el = <div class=\"x\">text</div>; void \"@a\";\nconst on = <button onClick={() => {}} />; void \"@b\";";
    check(&[
        (
            "twin: nothing replaced",
            elements.to_owned(),
            &["a P P", "b P P"],
        ),
        (
            "the DOM touched",
            format!("{DOM}{elements}"),
            &["a U P", "b U P"],
        ),
        (
            "the listeners touched: only an element with a handler",
            format!("{LISTENERS}{elements}"),
            &["a P P", "b U P"],
        ),
        (
            "twin: the timers touched",
            format!("{TIMERS}{elements}"),
            &["a P P", "b P P"],
        ),
    ]);
}

/// M14 P0: `createContext(d[, o])` imported from `solid-js` completes (Solid 2.0.4:
/// `Symbol(o && o.name || "")`, two writes on a fresh function) where F4 leaves `Symbol`
/// intact, its options absent or a plain literal whose `name` converts without code, no spread,
/// at most two arguments. `solid_equiv`'s `tests/executes.rs` (the `P0` anchors) runs each
/// shape that throws under Solid 2.0.4.
#[test]
fn a_context_needs_symbol() {
    let import = "import { createContext } from \"solid-js\";\n";
    let row = |call: &str| format!("{import}{call}; void \"@a\";");
    let mut rows: Vec<(&str, String, &[&str])> = vec![
        ("a default", row("const C = createContext(1)"), &["a P P"]),
        ("no default", row("createContext()"), &["a P P"]),
        (
            "a named one",
            row("createContext(null, { name: \"x\", other: [1] })"),
            &["a P P"],
        ),
        (
            "a template name, a number name",
            row("createContext(0, { name: `x` }); createContext(0, { name: 1 })"),
            &["a P P"],
        ),
        (
            "an alias of the import",
            "import { createContext as cc } from \"solid-js\";\ncc(1); void \"@a\";".to_owned(),
            &["a P P"],
        ),
        (
            "twin: the timers touched",
            format!("{TIMERS}{}", row("createContext(1)")),
            &["a P P"],
        ),
        (
            "twin: a default that throws",
            row("createContext(t())"),
            &["a U U"],
        ),
        (
            "twin: a name that is not a literal",
            row("createContext(1, { name: n })"),
            &["a U U"],
        ),
        (
            "twin: a getter",
            row("createContext(1, { get name() { return \"x\"; } })"),
            &["a U U"],
        ),
        (
            "twin: a method, a spread, a computed key, __proto__",
            row(
                "createContext(1, { name() {} }); createContext(1, { ...o }); createContext(1, { [\"name\"]: 1 }); createContext(1, { __proto__: p })",
            ),
            &["a U U"],
        ),
        (
            "twin: options not a literal",
            row("createContext(1, o)"),
            &["a U U"],
        ),
        (
            "twin: options undefined",
            row("createContext(1, undefined)"),
            &["a U U"],
        ),
        (
            "twin: three arguments",
            row("createContext(1, {}, 2)"),
            &["a U U"],
        ),
        ("twin: a spread", row("createContext(...xs)"), &["a U U"]),
        (
            "twin: Symbol's member written",
            format!("Symbol.for = () => 0;\n{}", row("createContext(1)")),
            &["a U U"],
        ),
        (
            "twin: Symbol held",
            format!("export const S = Symbol;\n{}", row("createContext(1)")),
            &["a U U"],
        ),
        (
            "twin: Symbol written",
            format!(
                "export function later() {{ Symbol = 0 as any; }}\n{}",
                row("createContext(1)")
            ),
            &["a U U"],
        ),
        (
            "twin: a prototype written (every group)",
            format!("{ITERATOR}{}", row("createContext(1)")),
            &["a U U"],
        ),
    ];
    for (name, source) in [
        (
            "signals' createContext",
            "import { createContext } from '@solidjs/signals';\n",
        ),
        (
            "another package's",
            "import { createContext } from \"solid-js/store\";\n",
        ),
        (
            "a local module's",
            "import { createContext } from \"./context\";\n",
        ),
        (
            "a namespace's member",
            "import * as S from \"solid-js\";\nconst createContext = S.createContext;\n",
        ),
        (
            "a local function that throws",
            "function createContext(d?: unknown) { throw d; }\n",
        ),
    ] {
        rows.push((
            name,
            format!("{source}createContext(1); void \"@a\";"),
            &["a U U"],
        ));
    }
    check(&rows);
}

/// S1: a signal's options object reads an absent option through `Object.prototype`
/// (`equals`, `unobserved`, `_noSnapshot`, `name`, `loc`); a signal without options reads none.
#[test]
fn a_signal_given_options_needs_the_object_prototype_too() {
    let signals = "createSignal(0); void \"@b\";\ncreateSignal(undefined, { ownedWrite: true }); void \"@a\";";
    check(&[
        (
            "twin: nothing touched",
            signals.to_owned(),
            &["b P P", "a P P"],
        ),
        (
            "Object.prototype touched",
            format!("{PROTO}{signals}"),
            &["b P P", "a U U"],
        ),
        (
            "twin: the statics touched",
            format!("{STATICS}{signals}"),
            &["b P P", "a P P"],
        ),
        (
            "the iterator replaced",
            format!("{ITERATOR}{signals}"),
            &["b U U", "a U U"],
        ),
    ]);
}
