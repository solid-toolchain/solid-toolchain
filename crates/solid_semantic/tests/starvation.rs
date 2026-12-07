//! Starvation (`solid_semantic::starvation`, #274): whether the module's code may never end.
//! Each row's module alone, without the rule's other declines (F4, its private scan).

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::starvation::Starvation;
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
