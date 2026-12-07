//! Starvation (`solid_semantic::starvation`, #274): whether the module's code may never end.
//! Each row's module alone, without the rule's other declines (F4, its private scan).

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::starvation::{Starvation, Window};
use solid_semantic::{Imports, build_scoping};

fn may_starve(source: &str) -> bool {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.jsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    Starvation::find(&module.program, &scoping, &calls, &imports).may_starve()
}

#[track_caller]
fn rows(starving: &[&str], ending: &[&str]) {
    for source in starving {
        assert!(may_starve(source), "may starve:\n{source}");
    }
    for source in ending {
        assert!(!may_starve(source), "ends:\n{source}");
    }
}

#[test]
fn unknown_may_starve() {
    assert!(Starvation::unknown().may_starve());
}

/// The escaped node: a stored function read back where the graph cannot resolve it, with an
/// asynchronous hop on the cycle.
#[test]
fn escaped_cycles_with_a_hop() {
    rows(
        &[
            "const fs = [() => queueMicrotask(fs[0])];\nfs[0]();",
            "const [loop] = [() => queueMicrotask(loop)];\nloop();",
            "let f;\nf = () => queueMicrotask(f);\nf();",
            "function f() {}\nf = () => queueMicrotask(f);\nf();",
            "const q = [];\nq.push(() => queueMicrotask(q[0]));\nq[0]();",
            "const m = new Map();\nm.set(\"k\", () => queueMicrotask(m.get(\"k\")));\nm.get(\"k\")();",
            "const f = (g) => queueMicrotask(() => g(g));\nf(f);",
            "const f = (g) => queueMicrotask(() => g.call(null, g));\nf(f);",
            "const o = {};\no[\"0\"] = () => queueMicrotask(() => o[0]());\no[0]();",
            "const o = {};\nconst k = \"f\" + \"\";\no[k] = () => queueMicrotask(() => o.f());\no.f();",
            "const o = {};\nObject.assign(o, Object.fromEntries([[\"f\", () => queueMicrotask(() => o.f())]]));\no.f();",
            "const o = { a: 1 };\n[o.f] = [() => queueMicrotask(() => o.f())];\no.f();",
            "const make = () => () => queueMicrotask(make()());\nmake()();",
            // A catch that retries what overflowed, an async function's implicit catch.
            "const fs = [() => { try { fs[0](); } catch { fs[0](); } }];\nfs[0]();",
            "const fs = [async () => { fs[0](); fs[0](); }];\nfs[0]();",
            "const fs = [() => new Promise(() => { fs[0](); fs[0](); })];\nfs[0]();",
            // A classic script's implicit global.
            "f = () => queueMicrotask(f);\nf();",
            "const el = document.body;\nel.onclick = [() => queueMicrotask(() => el.click())][0];",
        ],
        &[
            // Synchronous recursion through a stored function throws (the stack), ending.
            "const fs = [() => { fs[0](); }];\nfs[0]();",
            "const fs = [() => queueMicrotask(() => {})];\nfs[0]();",
            "const f = (g) => queueMicrotask(() => g);\nf(f);",
            "const p = Promise.resolve();\nconst k = [() => p.then(() => {})];\nk[0]();",
            "const run = (cb) => cb();\nrun(() => fetch(\"/x\").then((r) => r.json()));",
            "const fs = [() => 1, () => 2];\nfs.map((f) => f());",
        ],
    );
}

/// A `Set`'s or `Map`'s live iteration with a callback, where the module may add.
#[test]
fn live_iteration() {
    rows(
        &[
            "const s = new Set([0]);\ns.forEach((v) => { s.delete(v); s.add(v); });",
            "const m = new Map([[0, 0]]);\nm.forEach((v, k) => { m.delete(k); m.set(k, v); });",
            "const s = new Set([0]);\nArray.from(s, (v) => s.add(v + 1));",
            "const s = new Set([0]);\nconst k = \"for\" + \"Each\";\ns[k]((v) => { s.delete(v); s.add(v); });",
            "const s = new Set([0]);\n[...s.values().map((v) => s.add(v + 1))];",
            "const s = new Set([0]);\nconst add = \"add\";\ns.forEach((v) => s[add](v + 1));",
        ],
        &[
            "const s = new Set([0]);\ns.forEach((v) => { s.delete(v); });",
            "const a = [0];\na.forEach((v) => v + 1);",
            "const s = new Set([0]);\ns.add(1);\nconst n = s.size;",
        ],
    );
}

/// The host's own loops the graph does not see.
#[test]
fn host_loops() {
    rows(
        &[
            "new ReadableStream({ pull(c) { c.enqueue(1); } }).pipeTo(new WritableStream());",
            "Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0);",
            "const p = new Proxy({}, {});",
        ],
        &["const p = new Map();"],
    );
}

/// Per `setTimeout(fn)` statement written with a function literal (in source order): whether
/// its window may starve (#329), nothing proven dead, `Array.prototype` intact or not.
fn starving_with(source: &str, arrays_intact: bool) -> Vec<bool> {
    // A module (a classic script's functions may escape through `eval`'s scope).
    let source = &format!("export {{}};\n{source}");
    use oxc_ast::ast::{Expression, Statement};
    use oxc_ast_visit::{Visit, walk};
    use oxc_span::GetSpan;

    struct Registrations<'c> {
        calls: &'c Calls,
        found: Vec<(solid_semantic::calls::FnId, oxc_span::Span)>,
    }
    impl<'a> Visit<'a> for Registrations<'_> {
        fn visit_statement(&mut self, statement: &Statement<'a>) {
            if let Statement::ExpressionStatement(statement) = statement
                && let Expression::CallExpression(call) = &statement.expression
                && matches!(&call.callee, Expression::Identifier(callee) if callee.name == "setTimeout")
                && let Some(callback) = call.arguments.first().and_then(|a| a.as_expression())
            {
                let node = match callback {
                    Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
                    Expression::FunctionExpression(function) => Some(function.node_id()),
                    _ => None,
                };
                if let Some(function) = node.and_then(|node| self.calls.function(node)) {
                    self.found.push((function, call.span()));
                }
            }
            walk::walk_statement(self, statement);
        }
    }

    let allocator = Allocator::default();
    let document = Document::new(source, "probe.jsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let mut registrations = Registrations {
        calls: &calls,
        found: Vec::new(),
    };
    registrations.visit_program(&module.program);
    assert!(
        !registrations.found.is_empty(),
        "no registration:\n{source}"
    );
    let starvation = Starvation::find(&module.program, &scoping, &calls, &imports);
    starvation.starving(
        &calls,
        &Window {
            timers: &registrations.found,
            dead: &|_| false,
            arrays_intact: &|| arrays_intact,
        },
    )
}

fn starving(source: &str) -> Vec<bool> {
    starving_with(source, true)
}

const TICK: &str = "setTimeout(() => { tick(); }, 20);";
const SPIN: &str = "while (Date.now() > 0) {}";

/// #329, the module's own code: it runs once, in order, so a registration in it is judged on
/// what follows it only (a loop before it ended, or the registration never ran). A
/// registration in a function: the function may run again, and its callers go on after it.
#[test]
fn the_window_starts_at_a_registration_in_the_module_329() {
    assert_eq!(starving(&format!("{SPIN}\n{TICK}")), [false]);
    assert_eq!(starving(&format!("{TICK}\n{SPIN}")), [true]);
    assert_eq!(
        starving(&format!(
            "const spin = () => {{ {SPIN} }};\nspin();\n{TICK}"
        )),
        [false]
    );
    assert_eq!(
        starving(&format!(
            "const spin = () => {{ {SPIN} }};\n{TICK}\nspin();"
        )),
        [true]
    );
    // A microtask queued before it runs after it; so does a computation created before it.
    assert_eq!(
        starving(&format!("queueMicrotask(() => {{ {SPIN} }});\n{TICK}")),
        [true]
    );
    // In a function: before it in that function counts too.
    assert_eq!(
        starving(&format!("export function go() {{ {SPIN} {TICK} }}")),
        [true]
    );
    // Two in the module: judged from the first.
    assert_eq!(starving(&format!("{TICK}\n{SPIN}\n{TICK}")), [true, true]);
}

/// #329, the timers: another timer's callback may run before the reported one (a shorter
/// delay); the reported one's own code and a timer or microtask it queues run after its
/// write. A timer nested in another is judged with that outer timer's code.
#[test]
fn timers_label_their_own_code_329() {
    assert_eq!(
        starving(&format!("setTimeout(() => {{ tick(); {SPIN} }}, 20);")),
        [false]
    );
    assert_eq!(
        starving(&format!(
            "setTimeout(() => {{ tick(); setTimeout(() => {{ {SPIN} }}); queueMicrotask(() => {{ {SPIN} }}); }}, 20);"
        )),
        // The inner timer's own loop is the outer's code (its label): it counts for the inner.
        [false, true]
    );
    assert_eq!(
        starving(&format!("setTimeout(() => {{ {SPIN} }}, 0);\n{TICK}")),
        [false, true]
    );
    assert_eq!(
        starving(&format!(
            "setTimeout(() => {{ setTimeout(() => {{ tick(); }}, 20); {SPIN} }}, 0);"
        )),
        [false, true]
    );
    // A helper both timers call: reached from two labels, it counts for each.
    assert_eq!(
        starving(&format!(
            "const spin = () => {{ {SPIN} }};\nsetTimeout(() => {{ tick(); spin(); }}, 0);\nsetTimeout(() => {{ tick(); spin(); }}, 20);"
        )),
        [true, true]
    );
    // Recursion only the timer's own code reaches.
    assert_eq!(
        starving(
            "const walk = (k) => { if (k > 0) walk(k - 1); };\nsetTimeout(() => { tick(); walk(3); }, 20);"
        ),
        [false]
    );
}

/// #329, a native element's listener for a user's input only: outside the window unless the
/// module dispatches (any read of a dispatching member, Solid's delegated `$$click`, a key the
/// module does not spell). Another event, a custom element, a component's prop, `on:` too.
#[test]
fn user_listeners_wait_for_the_user_329() {
    let quiet = [
        format!(
            "{TICK}\nexport const A = () => <button onClick={{() => {{ {SPIN} }}}}>x</button>;"
        ),
        format!("{TICK}\nexport const A = () => <input onKeyDown={{() => {{ {SPIN} }}}} />;"),
        format!(
            "{TICK}\nconst go = () => {{ {SPIN} }};\nexport const A = () => <button onClick={{go}}>x</button>;"
        ),
        format!(
            "{TICK}\nconst walk = (k) => {{ if (k > 0) walk(k - 1); }};\nexport const A = () => <button onClick={{() => walk(3)}}>x</button>;"
        ),
        format!(
            "{TICK}\nexport const A = () => <button onClick={{() => new Proxy({{}}, {{}})}}>x</button>;"
        ),
    ];
    for source in &quiet {
        assert_eq!(starving(source), [false], "{source}");
    }
    let starved = [
        format!("{TICK}\nexport const A = () => <img onLoad={{() => {{ {SPIN} }}}} />;"),
        format!("{TICK}\nexport const A = () => <my-el onClick={{() => {{ {SPIN} }}}} />;"),
        format!("{TICK}\nexport const A = () => <Child onClick={{() => {{ {SPIN} }}}} />;"),
        format!(
            "{TICK}\nconst go = () => {{ {SPIN} }};\nexport const A = () => <><button onClick={{go}}>x</button><img onLoad={{go}} /></>;"
        ),
        format!(
            "{TICK}\nlet el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.click());"
        ),
        format!(
            "{TICK}\nlet el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => HTMLElement.prototype.click.call(el));"
        ),
        format!(
            "{TICK}\nlet el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.$$click());"
        ),
        format!(
            "{TICK}\nlet el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el[k]());"
        ),
        format!(
            "{TICK}\nexport const A = () => <button onCopy={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => document.execCommand(\"copy\"));"
        ),
    ];
    for source in &starved {
        assert_eq!(starving(source), [true], "{source}");
    }
}

/// #329: a `for … of` over an array literal ends only where `Array.prototype`'s iterator is
/// the realm's own (F4, asked at the question).
#[test]
fn array_literal_loops_need_the_array_iterator_329() {
    let source = format!("{TICK}\nfor (const x of [1, 2]) {{}}");
    assert_eq!(starving_with(&source, true), [false]);
    assert_eq!(starving_with(&source, false), [true]);
    // Before the registration, it ran already.
    let before = format!("for (const x of [1, 2]) {{}}\n{TICK}");
    assert_eq!(starving_with(&before, false), [false]);
}

/// #329: a decline (a host loop, a thenable, an iterator, a setter held as a value) counts once
/// the code making it may run before the timer's task, before the registration too: what it
/// made is used later. A setter given as a native element's listener is no such value, and a
/// tuple's setter bound by name (`let`) is the setter's binding.
#[test]
fn declines_count_from_their_creation_329() {
    assert_eq!(
        starving(&format!("const p = new Proxy({{}}, {{}});\n{TICK}")),
        [true]
    );
    assert_eq!(
        starving(&format!(
            "const t = {{ then(resolve) {{ resolve(this); }} }};\n{TICK}"
        )),
        [true]
    );
    assert_eq!(
        starving(
            "setTimeout(() => { tick(); const t = { then(resolve) { resolve(this); } }; }, 20);"
        ),
        [false]
    );
    let signal = "import { createSignal, createEffect } from \"solid-js\";\n";
    assert_eq!(
        starving(&format!(
            "{signal}const [n, setN] = createSignal(0);\n{TICK}\nexport const A = () => <button onClick={{setN}}>x</button>;"
        )),
        [false]
    );
    assert_eq!(
        starving(&format!(
            "{signal}const [n, setN] = createSignal(0);\n{TICK}\nexport const A = () => <Child onClick={{setN}} />;"
        )),
        [true]
    );
    assert_eq!(
        starving(&format!(
            "{signal}const [n, setN] = createSignal(0);\nlet el;\n{TICK}\nexport const A = () => <button ref={{el}} onClick={{setN}}>x</button>;\ncreateEffect(() => n(), () => el.click());"
        )),
        [true]
    );
    assert_eq!(
        starving(&format!(
            "{signal}let [n, setN] = createSignal(0);\n{TICK}\nsetN(1);"
        )),
        [false]
    );
    for source in [
        format!("{signal}let [n, setN] = createSignal(0);\n{TICK}\nconst api = {{ setN }};"),
        format!("{signal}let [n, setN] = createSignal(() => 1);\n{TICK}"),
        format!(
            "{signal}let [n, setN] = createSignal(0);\n{TICK}\ncreateEffect(() => n(), (v) => setN(v + 1));"
        ),
    ] {
        assert_eq!(starving(&source), [true], "{source}");
    }
}

/// #329 review: a registration in a function runs only while that function and its callers
/// run, whatever gates them; their code after it runs before the timer's task. A user's
/// listener holding the registration counts (its own code, a microtask it queues, a helper it
/// calls after, a listener calling the registering helper); another user's listener still does
/// not (the premise).
#[test]
fn a_registrations_callers_are_in_its_window_329() {
    let button =
        |body: &str| format!("export const A = () => <button onClick={{() => {{ {body} }}}} />;");
    assert_eq!(starving(&button(&format!("{TICK} {SPIN}"))), [true]);
    assert_eq!(
        starving(&button(&format!(
            "{TICK} queueMicrotask(() => {{ {SPIN} }});"
        ))),
        [true]
    );
    assert_eq!(
        starving(&format!(
            "const spin = () => {{ {SPIN} }};\n{}",
            button(&format!("{TICK} spin();"))
        )),
        [true]
    );
    assert_eq!(
        starving(&format!(
            "const reg = () => {{ {TICK} }};\n{}",
            button(&format!("reg(); {SPIN}"))
        )),
        [true]
    );
    // The twins: nothing after the registration, another user's listener spinning (a
    // caller's code counts whole, before the call too: silencing only).
    assert_eq!(starving(&button(TICK)), [false]);
    assert_eq!(
        starving(&format!(
            "export const A = () => <button onClick={{() => {{ {TICK} }}}} onKeyDown={{() => {{ {SPIN} }}}} />;"
        )),
        [false]
    );
}
