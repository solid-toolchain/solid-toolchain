//! F4, built-ins visibly replaced (`solid_semantic::intrinsics`): each route gives not-intact
//! for its group, the controls stay intact, every input the three private checks decline
//! (`facts/c4-revive`'s store rule, `facts/f2-writes`' effective writes,
//! `fix/241-reactivity-custom-element`'s exposed module) is not intact for the matching group,
//! and the self-review's attempts (checklist S9) are each pinned.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::build_scoping;
use solid_semantic::intrinsics::{Builtin, Intrinsics};

use Builtin::{ArrayProto, Dom, FunctionProto, Listener, ObjectStatics, Timer};

/// The fact for `source`, a module (`probe.tsx`) unless `name` says otherwise.
fn find_in(name: &str, source: &str) -> Intrinsics {
    let allocator = Allocator::default();
    let document = Document::new(source, name);
    let module =
        solid_syntax::parse(&allocator, &document).unwrap_or_else(|_| panic!("parses: {source}"));
    let scoping = build_scoping(&module);
    Intrinsics::find(&module.program, &scoping)
}

/// A module: an `import` keeps it from being a possible classic script.
fn find(source: &str) -> Intrinsics {
    find_in(
        "probe.tsx",
        &format!("import {{ createSignal }} from \"solid-js\";\n{source}"),
    )
}

/// What a row expects: one group not intact, every group not intact, or the module opaque
/// (nothing intact).
#[derive(Clone, Copy, Debug)]
enum Not {
    Intact(Builtin),
    Every,
    Opaque,
}

use Not::{Every, Intact, Opaque};

fn holds(found: Intrinsics, expected: Not) -> bool {
    match expected {
        Intact(group) => !found.intact(group),
        Every => Builtin::ALL.iter().all(|&group| !found.intact(group)),
        Opaque => found.opaque() && Builtin::ALL.iter().all(|&group| !found.intact(group)),
    }
}

fn check(rows: &[(&str, Not)], find: impl Fn(&str) -> Intrinsics) {
    let failures: Vec<String> = rows
        .iter()
        .filter(|(source, expected)| !holds(find(source), *expected))
        .map(|(source, expected)| format!("{expected:?} expected:\n{source}"))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

fn all_intact(source: &str) -> bool {
    let found = find(source);
    !found.opaque() && Builtin::ALL.iter().all(|&group| found.intact(group))
}

#[test]
fn controls_stay_intact() {
    for source in [
        "",
        "setTimeout(() => {}, 10); setInterval(tick, 5); queueMicrotask(() => {}); requestAnimationFrame(step); function tick() {}",
        "const xs = [1, 2].map((x) => x * 2).filter(Boolean); xs.forEach(log);",
        "export function wire(el) { el.addEventListener(\"click\", (e) => e.stopPropagation(), true); el.removeEventListener(\"click\", f); }",
        "const runner = { run() { return 1; }, label: \"x\" }; runner.run();",
        "export const App = (props) => <button onClick={() => props.go()} class=\"b\"><a href=\"/home\">{props.label}</a></button>;",
        "const first = [1][0]; const k = \"count\"; const read = (key) => store[key];",
        "function walk(parent, top) { return parent && top; } const node = { parent: null, top: 0 };",
        "const cache = {}; export const put = (k, v) => { cache[k] = v; };",
        "const merged = Object.assign({}, a, b); const keys = Object.keys(merged); Object.freeze(merged);",
        "const slice = Array.prototype.slice.call(list, 1); const has = Object.prototype.hasOwnProperty.call(o, \"k\");",
        "import { lazy } from \"solid-js\"; export const Page = lazy(() => import(\"./Page\"));",
        "const w = items[i]; const { [key]: picked } = record;",
        "export const f = () => document.body; const el = document.createElement(\"div\"); el.textContent;",
        "el.setAttribute(\"title\", label); el.setAttribute(\"data-x\", value);",
        "const copy = structuredClone([1, 2]).map(f); const parsed = JSON.parse(text, (k, v) => v);",
        "const p = new Proxy(target, { get: (t, k) => t[k] });",
        "class Store { set(k, v) {} get(k) {} } new Map().set(1, 2);",
        "const description = \"A transcript of the meeting\";",
        "type T = ReturnType<typeof setTimeout>; let handle: T;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

/// Every route of the module documentation, each alone.
#[test]
fn every_route_gives_not_intact() {
    check(
        &[
            // 1. A global written, or deleted.
            ("setTimeout = (f) => f();", Intact(Timer)),
            ("queueMicrotask = (f) => f();", Intact(Timer)),
            ("Promise = class {};", Intact(Timer)),
            ("onclick = (e) => e.stopPropagation();", Intact(Listener)),
            ("addEventListener = () => {};", Intact(Listener)),
            ("Array = class {};", Intact(ArrayProto)),
            ("Object = {};", Intact(ObjectStatics)),
            ("document = null;", Intact(Dom)),
            ("customElements = null;", Intact(Dom)),
            // 2. A global shadowed: a local, a parameter, a function, a class, an import, a catch.
            ("const setTimeout = (f) => f();", Intact(Timer)),
            ("function run(setTimeout) { setTimeout(f); }", Intact(Timer)),
            ("function requestAnimationFrame(f) { f(); }", Intact(Timer)),
            ("import { setTimeout } from \"timers\";", Intact(Timer)),
            ("try {} catch (setInterval) {}", Intact(Timer)),
            ("class Array {}", Intact(ArrayProto)),
            ("const { Object } = scope;", Intact(ObjectStatics)),
            ("function f(Function) {}", Intact(FunctionProto)),
            (
                "function f(document) { return document.body; }",
                Intact(Dom),
            ),
            ("import { Node } from \"estree-walker\";", Intact(Dom)),
            ("const addEventListener = () => {};", Intact(Listener)),
            // 3. A member written by name, on any receiver, in every write position.
            ("x.setTimeout = (f) => f();", Intact(Timer)),
            ("x.clearTimeout = null;", Intact(Timer)),
            ("p.then = (f) => f();", Intact(Timer)),
            ("Promise.prototype.finally = f;", Intact(Timer)),
            ("el.addEventListener = f;", Intact(Listener)),
            ("el.onclick = null;", Intact(Listener)),
            ("listener.handleEvent = f;", Intact(Listener)),
            ("Array.prototype.map = f;", Intact(ArrayProto)),
            ("Array.from = f;", Intact(ArrayProto)),
            ("Function.prototype.call = f;", Intact(FunctionProto)),
            ("fn.bind = f;", Intact(FunctionProto)),
            ("Object.keys = f;", Intact(ObjectStatics)),
            ("Reflect.ownKeys = f;", Intact(ObjectStatics)),
            ("Node.prototype.appendChild = f;", Intact(Dom)),
            ("Element.prototype.setAttribute = f;", Intact(Dom)),
            ("document.createElement = f;", Intact(Dom)),
            ("x.map ??= f;", Intact(ArrayProto)),
            ("x.map += f;", Intact(ArrayProto)),
            ("x.push++;", Intact(ArrayProto)),
            ("delete x.map;", Intact(ArrayProto)),
            ("[x.map] = [f];", Intact(ArrayProto)),
            ("({ a: x.map } = { a: f });", Intact(ArrayProto)),
            ("({ a: x.map = f } = {});", Intact(ArrayProto)),
            ("for (x.map of [f]);", Intact(ArrayProto)),
            ("for (x.map in o);", Intact(ArrayProto)),
            ("(x.map as any) = f;", Intact(ArrayProto)),
            ("x.map! = f;", Intact(ArrayProto)),
            ("x[\"map\"] = f;", Intact(ArrayProto)),
            ("x[`map`] = f;", Intact(ArrayProto)),
            // 4. A member a subclass defines; a timer's or listener's name as a key.
            (
                "class A extends Array { map(f) { return []; } }",
                Intact(ArrayProto),
            ),
            (
                "class A extends Base { static keys() {} }",
                Intact(ObjectStatics),
            ),
            ("class B extends Promise { then(f) {} }", Intact(Timer)),
            (
                "class C extends EventTarget { addEventListener() {} }",
                Intact(Listener),
            ),
            ("const patch = { setTimeout: (f) => f() };", Intact(Timer)),
            (
                "const patch = { \"removeEventListener\": f };",
                Intact(Listener),
            ),
            // 5. Every group: a computed write, key-writing statics, aliases, prototypes.
            ("w[k] = f;", Intact(Timer)),
            ("w[k] = f;", Intact(Dom)),
            ("g()[k] = f;", Intact(FunctionProto)),
            ("const a = [1]; a[k] = f;", Intact(ArrayProto)),
            ("Object.assign(w, patch);", Intact(Timer)),
            ("Object.assign(w, patch);", Intact(Dom)),
            ("Object.defineProperty(w, \"x\", d);", Intact(ArrayProto)),
            ("Object.defineProperties(w, ds);", Intact(Listener)),
            ("Object.setPrototypeOf(w, p);", Intact(FunctionProto)),
            ("Reflect.set(w, k, v);", Intact(ObjectStatics)),
            ("Reflect.defineProperty(w, k, d);", Intact(Timer)),
            ("Reflect.deleteProperty(w, k);", Intact(Timer)),
            ("Reflect.setPrototypeOf(w, p);", Intact(Timer)),
            (
                "const a = [1]; Object.assign(a, { map: f });",
                Intact(ArrayProto),
            ),
            ("Object.assign([], { map: f });", Intact(ArrayProto)),
            ("w.__defineGetter__(\"x\", f);", Intact(Dom)),
            ("w.__defineSetter__(\"x\", f);", Intact(Timer)),
            ("const O = Object; O.prototype.then = f;", Intact(Timer)),
            ("const { assign } = Object;", Intact(Timer)),
            ("const R = Reflect;", Intact(Dom)),
            ("Object[\"assign\"](w, patch);", Intact(Timer)),
            ("const proto = Array.prototype;", Intact(ArrayProto)),
            (
                "const proto = Object.prototype; proto.get = f;",
                Intact(Timer),
            ),
            ("const proto = x.__proto__;", Intact(Dom)),
            ("const proto = Object.getPrototypeOf(x);", Intact(Timer)),
            ("use(Reflect.getPrototypeOf(x));", Intact(Listener)),
            ("Object.prototype.then = f;", Intact(Timer)),
            ("Object.prototype.anything = f;", Intact(Dom)),
            ("x.__proto__ = { map: f };", Intact(ArrayProto)),
            (
                "const o = { __proto__: Array.prototype };",
                Intact(ArrayProto),
            ),
            // 6. Timers: a canceller named anywhere; a timer's name in a string.
            ("clearTimeout(id);", Intact(Timer)),
            (
                "for (let i = 0; i < 99; i++) clearInterval(i);",
                Intact(Timer),
            ),
            ("const c = cancelAnimationFrame;", Intact(Timer)),
            ("w.cancelIdleCallback(1);", Intact(Timer)),
            ("const { clearImmediate: c } = w;", Intact(Timer)),
            ("const name = \"clearTimeout\";", Intact(Timer)),
            ("const name = `setTimeout`;", Intact(Timer)),
            ("const name = \"addEventListener\";", Intact(Listener)),
            // 7. The DOM: observers, custom elements.
            ("const o = new MutationObserver(f);", Intact(Dom)),
            ("const o = new ResizeObserver(f);", Intact(Dom)),
            ("const o = new w.IntersectionObserver(f);", Intact(Dom)),
            ("const kind = \"PerformanceObserver\";", Intact(Dom)),
            ("customElements.define(\"x-a\", X);", Intact(Dom)),
            ("class X extends HTMLElement {}", Intact(Dom)),
            ("const el = document.createElement(\"x-foo\");", Intact(Dom)),
            (
                "const el = document.createElement(\"button\", { is: \"x-b\" });",
                Intact(Dom),
            ),
            ("export const A = () => <x-foo />;", Intact(Dom)),
            ("export const A = () => <div is=\"x-foo\" />;", Intact(Dom)),
            ("export const A = () => <div><slot /></div>;", Intact(Dom)),
            ("export const A = () => <b slot=\"s\" />;", Intact(Dom)),
            (
                "export const A = () => <Dynamic component=\"x-foo\" />;",
                Intact(Dom),
            ),
            // Opaque: the global object.
            ("const w = globalThis;", Opaque),
            ("const w = window;", Opaque),
            ("const w = self;", Opaque),
            ("const w = top;", Opaque),
            ("const w = parent;", Opaque),
            ("const w = frames;", Opaque),
            ("const w = opener;", Opaque),
            ("const w = global;", Opaque),
            ("open(\"/x\", \"_self\");", Opaque),
            ("const f = Function;", Opaque),
            ("(0, eval)(\"1\");", Opaque),
            ("addEventListener(\"click\", f, true);", Opaque),
            ("dispatchEvent(new Event(\"x\"));", Opaque),
            ("onmessage = (e) => e.source;", Opaque),
            ("const w = document.defaultView;", Opaque),
            (
                "export const A = () => <b onClick={(e) => use(e.view)} />;",
                Opaque,
            ),
            ("const w = frame.contentWindow;", Opaque),
            ("const w = popup.opener;", Opaque),
            ("const path = e.composedPath();", Opaque),
            ("const F = (() => {}).constructor;", Opaque),
            ("const f = w.eval;", Opaque),
            ("Error.prepareStackTrace = (e, s) => s;", Opaque),
            ("const t = site.getThis();", Opaque),
            ("const t = site.getFunction();", Opaque),
            // Opaque: code from a string.
            ("el.innerHTML = html;", Opaque),
            ("el.outerHTML = html;", Opaque),
            ("el.insertAdjacentHTML(\"beforeend\", html);", Opaque),
            ("frame.srcdoc = html;", Opaque),
            ("range.createContextualFragment(html);", Opaque),
            ("el.setHTMLUnsafe(html);", Opaque),
            (
                "new DOMParser().parseFromString(html, \"text/html\");",
                Opaque,
            ),
            ("document.execCommand(\"insertHTML\", false, html);", Opaque),
            ("document.write(html);", Opaque),
            ("document.writeln(html);", Opaque),
            ("s.textContent = code;", Opaque),
            ("s.innerText = code;", Opaque),
            ("s.text = code;", Opaque),
            ("el.setAttribute(name, value);", Opaque),
            ("el.setAttribute(\"onclick\", code);", Opaque),
            ("el.setAttribute(\"ONERROR\", code);", Opaque),
            ("el.setAttribute(\"srcdoc\", html);", Opaque),
            ("el.setAttributeNS(null, \"onload\", code);", Opaque),
            ("const a = document.createAttribute(\"onclick\");", Opaque),
            ("const el = document.createElement(tag);", Opaque),
            ("const el = document.createElement(\"script\");", Opaque),
            ("const el = document.createElement(\"SCRIPT\");", Opaque),
            (
                "const el = document.createElementNS(ns, \"svg:script\");",
                Opaque,
            ),
            ("export const A = () => <script>{code}</script>;", Opaque),
            ("export const A = () => <img onerror=\"x()\" />;", Opaque),
            ("export const A = () => <div ONCLICK=\"x()\" />;", Opaque),
            (
                "export const A = () => <div attr:onclick={code} />;",
                Opaque,
            ),
            ("export const A = () => <div innerHTML={html} />;", Opaque),
            (
                "export const A = () => <div prop:innerHTML={html} />;",
                Opaque,
            ),
            (
                "export const A = () => <iframe srcdoc=\"<b>x</b>\" />;",
                Opaque,
            ),
            ("export const A = () => <p textContent={t} />;", Opaque),
            ("setTimeout(\"tick()\");", Opaque),
            ("setInterval(`tick()`, 10);", Opaque),
            ("setTimeout(\"ti\" + \"ck()\");", Opaque),
            ("setTimeout(...args);", Opaque),
            ("const code = \"tick()\"; setTimeout(code);", Opaque),
            ("w.setTimeout(\"tick()\");", Opaque),
            ("import(url);", Opaque),
            ("import(`./${name}`);", Opaque),
            ("import(\"data:text/javascript,export default 1\");", Opaque),
            ("import(\" BLOB:x\");", Opaque),
            ("const url = \"javascript:void 0\";", Opaque),
            (
                "export const A = () => <a href=\"java\tscript:go()\">x</a>;",
                Opaque,
            ),
            ("const html = \"<SCRIPT>go()</script>\";", Opaque),
            ("location.href = url;", Opaque),
            ("location = next;", Opaque),
            ("document.location = next;", Opaque),
            ("frame.src = url;", Opaque),
            ("form.action = url;", Opaque),
            ("button.formAction = url;", Opaque),
        ],
        find,
    );
}

/// A classic script: `this` may be the global object; `with`; a top-level `var` or function
/// is a global (shadowing counts).
#[test]
fn a_possible_classic_script() {
    check(
        &[
            ("function g() { return this; }", Opaque),
            ("const w = this;", Opaque),
            ("with (scope) { go(); }", Opaque),
            ("var setTimeout = (f) => f();", Intact(Timer)),
            ("function setInterval(f) {}", Intact(Timer)),
            ("delete setTimeout;", Intact(Timer)),
        ],
        |source| find_in("probe.cjs", source),
    );
    // In a module, `this` is never the global object.
    assert!(all_intact(
        "export function g() { return this; } class A { m() { return this; } }"
    ));
}

/// The comparison: every input the three branches' private checks decline is not intact under
/// F4 for the matching group. Copied from `facts/c4-revive` (`store_writes_timers.rs`' probes,
/// `no_store_mutation_outside_setter.rs`' decline lists), `facts/f2-writes`
/// (`solid_semantic/tests/writes.rs`' and `solid_equiv/tests/writes.rs`' traps) and
/// `fix/241-reactivity-custom-element` (`reactivity.rs`' exposed modules).
#[test]
fn every_private_decline_is_not_intact() {
    const STORE: &str = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\n";
    const TAIL: &str =
        "\nexport const App = () => <p />;\nexport const result = () => state.count;";
    let c4 = |body: &str| format!("{STORE}{body}{TAIL}");
    // c4: `store_writes_timers.rs`, the rows its `Writes::decline` (or its unshadowed-callee
    // test) declines.
    let c4_timers = [
        (
            "const tick = () => { state.count = 1; };\nconst id = setTimeout(tick);\nclearTimeout(id);",
            Intact(Timer),
        ),
        (
            "const id = setTimeout(() => { state.count = 1; });\nclearTimeout(id);",
            Intact(Timer),
        ),
        (
            "const tick = () => { state.count = 32; };\nsetTimeout(tick);\nsetState(() => { eval(\"tick()\"); });",
            Opaque,
        ),
        (
            "globalThis.setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 40; }; setTimeout(tick); });",
            Opaque,
        ),
        (
            "window.setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 41; }; setTimeout(tick); });",
            Opaque,
        ),
        (
            "document.defaultView.setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 42; }; setTimeout(tick); });",
            Opaque,
        ),
        (
            "document.defaultView.setTimeout = (fn) => fn();\nsetState(() => { setTimeout(() => { state.count = 43; }); });",
            Opaque,
        ),
        (
            "parent.setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 44; }; setTimeout(tick); });",
            Opaque,
        ),
        (
            "Function(\"return this\")().setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 45; }; setTimeout(tick); });",
            Opaque,
        ),
        (
            "const setTimeout = (f) => f();\nsetState(() => { setTimeout(() => { state.count = 50; }); });",
            Intact(Timer),
        ),
        (
            "let later;\nconst setTimeout = (f) => { later = f; };\nsetTimeout(() => { state.count = 51; });\nsetState(() => later());",
            Intact(Timer),
        ),
        (
            "function run(setTimeout) { setTimeout(() => { state.count = 52; }); }\nsetState(() => run((f) => f()));",
            Intact(Timer),
        ),
        (
            "var later;\ntry { setTimeout(() => { state.count = 53; }); } catch {}\nsetState(() => later && later());\nvar setTimeout = (f) => { later = f; };",
            Intact(Timer),
        ),
        (
            "let later;\nsetTimeout(() => { state.count = 54; });\nsetState(() => later());\nfunction setTimeout(f) { later = f; }",
            Intact(Timer),
        ),
        (
            "let later;\nglobalThis[\"set\" + \"Timeout\"] = (f) => { later = f; };\nsetTimeout(() => { state.count = 55; });\nsetState(() => later());",
            Opaque,
        ),
        (
            "let later;\nfunction g() { return this; }\nconst k = [\"set\", \"Time\" + \"out\"].join(\"\");\ng()[k] = (f) => { later = f; };\nsetTimeout(() => { state.count = 56; });\nsetState(() => later && later());",
            Intact(Timer),
        ),
        (
            "setTimeout(() => { state.count = 1; });\nfor (let i = 0; i < 99; i++) clearTimeout(i);",
            Intact(Timer),
        ),
        (
            "setTimeout(() => { state.count = 1; });\nconst s = document.createElement(\"script\");\ns.textContent = \"for (let i = 0; i < 99; i++) clear\" + \"Timeout(i)\";\ndocument.head.append(s);",
            Opaque,
        ),
        (
            "let later;\nObject.defineProperty(document.defaultView, \"setTimeout\", { value: (f) => { later = f; } });\nsetTimeout(() => { state.count = 57; });\nsetState(() => later());",
            Opaque,
        ),
        (
            "let later;\nReflect.set(document.defaultView, \"setTimeout\", (f) => { later = f; });\nsetTimeout(() => { state.count = 58; });\nsetState(() => later());",
            Opaque,
        ),
        (
            "let later;\nconst patch = { setTimeout: (f) => { later = f; } };\nObject.assign(document.defaultView, patch);\nsetTimeout(() => { state.count = 59; });\nsetState(() => later());",
            Opaque,
        ),
        (
            "delete document.defaultView.setTimeout;\ntry { setTimeout(() => { state.count = 1; }); } catch {}",
            Opaque,
        ),
        (
            "let later;\ndocument.addEventListener(\"click\", (e) => { e.view.setTimeout = (f) => { later = f; }; });\ndocument.body.click();\nsetTimeout(() => { state.count = 61; });\nsetState(() => later && later());",
            Opaque,
        ),
        (
            "setTimeout(() => { state.count = 1; });\nconst tag = [\"scr\", \"ipt\"].join(\"\");\nconst el = document.createElement(tag);\nel.append(\"for (let i = 0; i < 99; i++) clear\" + \"Timeout(i)\");\ndocument.head.append(el);",
            Opaque,
        ),
    ];
    let rows: Vec<(String, Not)> = c4_timers
        .iter()
        .map(|(body, expected)| (c4(body), *expected))
        .collect();
    let c4_rows: Vec<(&str, Not)> = rows.iter().map(|(s, e)| (s.as_str(), *e)).collect();
    check(&c4_rows, |source| find_in("probe.tsx", source));
    let c4_inline =
        |body: &str| format!("{STORE}{body}\nsetTimeout(() => {{ state.count = 1; }});\n");
    // c4: `no_store_mutation_outside_setter.rs`' `replaceable_timers_are_silent` and
    // `timer_replacement_declines_the_whole_rule` (the two computed reads aside: below).
    let declines = [
        (
            "setState(() => {\n  const original = globalThis.setTimeout;\n  try { globalThis.setTimeout = fn => fn(); setTimeout(() => { state.count++; }, 0); }\n  finally { globalThis.setTimeout = original; }\n});",
            Opaque,
        ),
        ("window.setTimeout = (fn) => fn();", Opaque),
        ("setTimeout = (fn) => fn();", Intact(Timer)),
        ("queueMicrotask = (fn) => fn();", Intact(Timer)),
        ("Object.assign(self, { setTimeout: (fn) => fn() });", Opaque),
        ("document.defaultView.setTimeout = (fn) => fn();", Opaque),
        ("parent.setTimeout = (fn) => fn();", Opaque),
        (
            "Function(\"return this\")().setTimeout = (fn) => fn();",
            Opaque,
        ),
        ("e.view.setInterval = (fn) => fn();", Opaque),
        ("x.queueMicrotask = (fn) => fn();", Intact(Timer)),
        ("w.requestAnimationFrame ??= (fn) => fn();", Intact(Timer)),
        ("delete w.setTimeout;", Intact(Timer)),
        ("[w.setTimeout] = [(fn) => fn()];", Intact(Timer)),
        ("w[\"setTimeout\"] = (fn) => fn();", Intact(Timer)),
        ("w[`setTimeout`] = (fn) => fn();", Intact(Timer)),
        ("w[k] = (fn) => fn();", Intact(Timer)),
        (
            "Object.assign(w, { setTimeout: (fn) => fn() });",
            Intact(Timer),
        ),
        ("Object.assign(w, patch);", Intact(Timer)),
        (
            "Object.defineProperty(w, \"setTimeout\", { value: (fn) => fn() });",
            Intact(Timer),
        ),
        ("Object.defineProperties(w, descriptors);", Intact(Timer)),
        ("Reflect.set(w, key, value);", Intact(Timer)),
        ("const patch = { setTimeout: (fn) => fn() };", Intact(Timer)),
        ("const w = document.defaultView;", Opaque),
        ("const w = opener;", Opaque),
        ("const w = top;", Opaque),
        ("const w = self;", Opaque),
        ("const w = frames;", Opaque),
        ("const w = globalThis;", Opaque),
        ("const w = window;", Opaque),
        ("const f = (() => {}).constructor;", Opaque),
        ("const f = Function;", Opaque),
        ("(0, eval)(\"1\");", Opaque),
        ("el.innerHTML = html;", Opaque),
        ("el.setAttribute(\"onclick\", code);", Opaque),
        ("s.textContent = code;", Opaque),
        ("document.write(html);", Opaque),
        ("const el = document.createElement(tag);", Opaque),
        ("const url = \"javascript:void 0\";", Opaque),
        ("import(url);", Opaque),
        ("clearTimeout(1);", Intact(Timer)),
        (
            "for (let i = 0; i < 99; i++) clearInterval(i);",
            Intact(Timer),
        ),
        ("const c = cancelAnimationFrame;", Intact(Timer)),
        ("const name = \"clearTimeout\";", Intact(Timer)),
        ("w.clearTimeout(1);", Intact(Timer)),
        ("export const A = () => <div innerHTML={html} />;", Opaque),
        ("export const A = () => <img onerror=\"x()\" />;", Opaque),
    ];
    let rows: Vec<(String, Not)> = declines
        .iter()
        .map(|(body, expected)| (c4_inline(body), *expected))
        .collect();
    let decline_rows: Vec<(&str, Not)> = rows.iter().map(|(s, e)| (s.as_str(), *e)).collect();
    check(&decline_rows, |source| find_in("probe.tsx", source));
    // c4's kept rows stay intact for timers.
    for kept in [
        "const k = \"count\";\nconst read = (key) => state[key];",
        "const first = [1][0];",
        "function walk(parent, top) { return parent && top; }",
        "const node = { parent: null };",
    ] {
        assert!(find(&c4_inline(kept)).intact(Timer), "{kept}");
    }

    // f2: `Scan::touched` and the timer traps (`writes.rs`, both crates).
    let app = |before: &str, template: &str| {
        format!(
            "export function App(props) {{\nconst [open, setOpen] = createSignal(false);\n{before}\nreturn {template};\n}}"
        )
    };
    let button =
        "<div><button onClick={() => setOpen(true)}>x</button>{open() ? \"yes\" : \"no\"}</div>";
    let timer = |before: &str| app(before, "<p>{open() ? \"yes\" : \"no\"}</p>");
    let f2 = [
        (
            app(
                "",
                &button.replace("<button ", "<button onclick=\"event.stopPropagation()\" "),
            ),
            Opaque,
        ),
        (
            app(
                "",
                &button.replace("<div>", "<div ONCLICK=\"event.stopPropagation()\">"),
            ),
            Opaque,
        ),
        (
            app(
                "",
                &button.replace("<div>", "<div onClick=\"event.stopPropagation()\">"),
            ),
            Opaque,
        ),
        (
            format!(
                "globalThis.setTimeout = () => 0;\n{}",
                timer("setTimeout(() => setOpen(true));")
            ),
            Opaque,
        ),
        (
            format!(
                "const setTimeout = (f) => 0;\n{}",
                timer("setTimeout(() => setOpen(true));")
            ),
            Intact(Timer),
        ),
        (timer("window.setTimeout(() => setOpen(true));"), Opaque),
        (
            timer("const h = setTimeout(() => setOpen(true)); clearTimeout(h);"),
            Intact(Timer),
        ),
        (
            format!(
                "addEventListener(\"click\", (e) => e.stopPropagation(), true);\n{}",
                app("", button)
            ),
            Opaque,
        ),
        (
            format!("onclick = (e) => e.stopPropagation();\n{}", app("", button)),
            Opaque,
        ),
        (
            format!(
                "export const f = (el) => {{ el.onclick = null; }};\n{}",
                app("", button)
            ),
            Intact(Listener),
        ),
        (
            format!(
                "const g = props => props;\n{}",
                timer("g(props)[props.k] = 1; setTimeout(() => setOpen(true));")
            ),
            Intact(Timer),
        ),
        (
            format!(
                "const g = props => props;\n{}",
                timer("g(props)[props.k] = 1; setTimeout(() => setOpen(true));")
            ),
            Intact(Listener),
        ),
    ];
    let f2_rows: Vec<(&str, Not)> = f2.iter().map(|(s, e)| (s.as_str(), *e)).collect();
    check(&f2_rows, find);

    // #241: `UpdateReach::exposed`'s module-level declines that concern the DOM's built-ins.
    let component =
        |body: &str| format!("export function P(props) {{ const state = props.state; {body} }}");
    let u241 = [
        ("", "return <x-foo data-state={state} />;"),
        ("", "return <x-foo>{state}</x-foo>;"),
        ("", "return <x-foo><span title={state} /></x-foo>;"),
        ("", "return <div><x-foo title={state} /></div>;"),
        ("", "return <div><x-foo>{state}</x-foo></div>;"),
        (
            "",
            "return <div><span><x-foo /></span><i title={state} /></div>;",
        ),
        ("", "return <div is=\"x-foo\" title={state} />;"),
        ("", "return <div is={props.kind} title={state} />;"),
        ("", "return <div><slot name={state} /></div>;"),
        ("", "return <b slot={state} />;"),
        (
            "import { Dynamic } from '@solidjs/web';\n",
            "return <Dynamic component=\"x-foo\" title={state} />;",
        ),
        (
            "const o = new MutationObserver(() => {});\n",
            "return <b title={state} />;",
        ),
        (
            "const O = window['MutationObserver'];\n",
            "return <b title={state} />;",
        ),
        (
            "const r = new ResizeObserver(() => {});\n",
            "return <b>{state}</b>;",
        ),
        (
            "import { insert } from '@solidjs/web';\n",
            "const el = document.createElement('x-foo'); insert(el, () => state); return el;",
        ),
        ("", "return <div innerHTML={state} />;"),
        ("", "return <div prop:innerHTML={state} />;"),
        ("", "return <div attr:onclick={state} />;"),
    ];
    for (prefix, body) in u241 {
        let source = format!("{prefix}{}", component(body));
        assert!(!find(&source).intact(Dom), "{source}");
    }
}

/// Inputs a private check declines for a reason that is not a built-in replaced, where F4 says
/// intact by the owner's ruling (pinned, so a change of either is seen).
#[test]
fn declines_beyond_built_ins_stay_intact() {
    for (why, source) in [
        // c4: a computed read: what it yields is as unseen as an import's value, and nothing is
        // written (a strict function's `this` is `undefined`).
        ("c4 computed read", "const f = w[k];"),
        ("c4 computed destructuring", "const { [k]: f } = w;"),
        (
            "c4 SR destructured computed key, clear (strict `this`)",
            "const k = [\"clear\", \"Time\" + \"out\"].join(\"\");\nfunction g() { return this; }\nconst { [k]: c } = g();\nfor (let i = 0; i < 99; i++) c(i);",
        ),
        // f2: a listener added, the document read, a namespaced attribute: an event's delivery,
        // not a built-in replaced (the spec's own control: `el.addEventListener` stays intact).
        (
            "f2 an ancestor's ref stops the click",
            "export const A = () => <div ref={(el) => el.addEventListener(\"click\", (e) => e.stopPropagation(), true)} />;",
        ),
        (
            "f2 addEventListener anywhere",
            "export const stop = (el) => el.addEventListener(\"click\", (e) => e.stopPropagation(), true);",
        ),
        (
            "f2 document anywhere",
            "export const f = () => document.body;",
        ),
        (
            "f2 a directive",
            "export const A = () => <button on:click={() => {}} />;",
        ),
        // #241: an element handed to code the module does not show.
        (
            "241 ref",
            "export const A = () => { let el; return <div ref={el} />; };",
        ),
        ("241 use:", "export const A = () => <div use:tip />;"),
        (
            "241 spread",
            "export const A = (props) => <div {...props.rest} />;",
        ),
    ] {
        assert!(all_intact(source), "{why}: intact expected\n{source}");
    }
}

/// The self-review (checklist S9): the smallest modules that replace or observe a built-in.
#[test]
fn self_review() {
    check(
        &[
            ("Object.getPrototypeOf([]).map = f;", Intact(ArrayProto)),
            ("[].constructor.prototype.map = f;", Opaque),
            ("({}).__proto__.hasOwnProperty = f;", Intact(ObjectStatics)),
            ("const p = ({}).__proto__; p.then = f;", Intact(Timer)),
            (
                "class A extends Array { static get [Symbol.species]() { return Object; } }",
                Intact(ArrayProto),
            ),
            (
                "Object.defineProperty(Array, Symbol.species, { get: () => Object });",
                Intact(ArrayProto),
            ),
            ("Array.prototype[Symbol.iterator] = f;", Intact(ArrayProto)),
            (
                "Object.defineProperties(globalThis, { setTimeout: { get: () => f } });",
                Opaque,
            ),
            (
                "const P = new Proxy(Array.prototype, {});",
                Intact(ArrayProto),
            ),
            (
                "Object.setPrototypeOf(Array.prototype, new Proxy({}, {}));",
                Intact(ArrayProto),
            ),
            (
                "import * as g from \"global\"; g.setTimeout = f;",
                Intact(Timer),
            ),
            (
                "import g from \"global/window\"; Object.assign(g, patch);",
                Intact(Timer),
            ),
            (
                "import g from \"global\"; g[\"set\" + \"Timeout\"] = f;",
                Intact(Timer),
            ),
            ("Error.prepareStackTrace = (e, frames) => frames;", Opaque),
            ("Promise.prototype.then = f;", Intact(Timer)),
            ("Object.prototype.then = f;", Intact(Timer)),
            ("Array.prototype.map = f;", Intact(ArrayProto)),
            ("const A = Array; A.prototype.map = f;", Intact(ArrayProto)),
            ("Array.prototype[\"m\" + \"ap\"] = f;", Intact(ArrayProto)),
            (
                "Reflect.defineProperty(Array.prototype, \"map\", d);",
                Intact(ArrayProto),
            ),
            (
                "const { defineProperty } = Object; defineProperty(Array.prototype, \"map\", d);",
                Intact(ArrayProto),
            ),
            (
                "class A extends Array { map(f) { return []; } }",
                Intact(ArrayProto),
            ),
            ("const a = [1]; a.map = f;", Intact(ArrayProto)),
            (
                "const a = [1]; const k = \"map\"; a[k] = f;",
                Intact(ArrayProto),
            ),
            (
                "const a = [1]; Object.setPrototypeOf(a, { map: f });",
                Intact(ArrayProto),
            ),
            ("arr.__proto__ = { map: f };", Intact(ArrayProto)),
            (
                "document.body.ownerDocument.defaultView.setTimeout = f;",
                Opaque,
            ),
            (
                "EventTarget.prototype.addEventListener = f;",
                Intact(Listener),
            ),
            ("HTMLElement.prototype.click = f;", Intact(Dom)),
            ("Function.prototype.call = f;", Intact(FunctionProto)),
            ("setTimeout.call = f;", Intact(FunctionProto)),
            (
                "Object.defineProperty(document, \"addEventListener\", d);",
                Intact(Listener),
            ),
            (
                "location.href = \"java\" + \"scr\" + \"ipt:void 0\";",
                Opaque,
            ),
            ("new Function(\"return this\")().setTimeout = f;", Opaque),
            ("const w = (0, eval)(\"this\");", Opaque),
        ],
        find,
    );
    // Sloppy code's `this`, and `with` (a script's only).
    check(
        &[
            ("with (globalThis) { setTimeout = f; }", Opaque),
            ("function g() { return this; } g().setTimeout = f;", Opaque),
        ],
        |source| find_in("probe.cjs", source),
    );
    // Correctly intact: nothing replaces a built-in.
    for source in [
        "const copy = structuredClone([1]); copy.map(f);",
        "const parsed = JSON.parse(\"{\\\"__proto__\\\": {\\\"map\\\": 1}}\", (k, v) => v);",
        "const a = new Proxy([1], { get: () => () => {} }); a.map(f);",
        "class A extends Array {} A.from([1]).map(f);",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

/// Round 2's findings (B1–B3, N1–N3): each input the review showed intact, and its controls.
#[test]
fn round_two_findings() {
    check(
        &[
            // B1: a key writer of `Object`/`Reflect` held other than as a direct callee.
            (
                "const d = Object.defineProperty; d(Array, 'from', { value: f });",
                Every,
            ),
            (
                "const d = Object.defineProperty; d(document, 'createElement', { value: f });",
                Every,
            ),
            ("const as = Object.assign; as(Array, { from: f });", Every),
            (
                "const { prototype } = Array; const as = Object.assign; as(prototype, { map: f });",
                Every,
            ),
            ("const s = Reflect.set; s(Array, 'from', f);", Every),
            (
                "Object.defineProperty.call(null, Array, 'from', { value: f });",
                Every,
            ),
            (
                "Reflect.apply(Object.defineProperty, null, [Array, 'from', { value: f }]);",
                Every,
            ),
            ("const { defineProperty } = Object;", Every),
            ("const { set: s } = Reflect; s(Array, 'from', f);", Every),
            // B2: a timer held, or given anything but a function the module proves.
            ("const t = setTimeout; t('tick()');", Opaque),
            ("setTimeout.call(null, 'tick()');", Opaque),
            ("Reflect.apply(setTimeout, null, ['tick()']);", Opaque),
            ("setTimeout(String('tick()'));", Opaque),
            ("let c; c = 'tick()'; setTimeout(c);", Opaque),
            // B3: an opaque member reached by a destructuring key.
            (
                "const { constructor: F } = () => {}; F('Array.prototype.map = null')();",
                Opaque,
            ),
            (
                "const { defaultView: { eval: ev } } = document; ev('tick()');",
                Opaque,
            ),
            // N1: `component` given a string in a container, or a template with no substitution.
            (
                "import { Dynamic } from \"@solidjs/web\"; export const A = () => <Dynamic component={'x-foo'} />;",
                Intact(Dom),
            ),
            (
                "import { Dynamic } from \"@solidjs/web\"; export const A = () => <Dynamic component={`x-foo`} />;",
                Intact(Dom),
            ),
            // N2: `Promise` written through, or held.
            ("Promise.resolve = f;", Intact(Timer)),
            ("const p = Promise; p.resolve = f;", Intact(Timer)),
            ("Promise[\"resolve\"] = f;", Intact(Timer)),
            ("register(Promise);", Intact(Timer)),
            // N3: a navigation to a URL the module does not spell.
            ("location.assign(u);", Opaque),
            ("location.replace(u);", Opaque),
            ("a.setAttribute('href', u);", Opaque),
            ("a.setAttribute('HREF', u);", Opaque),
            ("a.setAttributeNS(ns, 'xlink:href', u);", Opaque),
            ("a.setAttribute('src', `${u}`);", Opaque),
            (
                "const at = document.createAttribute('href'); at.value = u;",
                Opaque,
            ),
            ("document.location.replace(u);", Opaque),
            ("const l = location; l.assign(u);", Opaque),
            ("const l = document.location; l.assign(u);", Opaque),
            ("const go = location.assign; go(u);", Opaque),
            ("location.assign.call(location, u);", Opaque),
        ],
        find,
    );
    for source in [
        "Object.defineProperty({}, \"x\", { value: 1 }); Object.assign({}, a); Reflect.set({}, \"k\", 1);",
        "const o = {}; Object.defineProperty(o, \"x\", { value: 1 });",
        "Promise.resolve(1).then(f); new Promise((r) => r()); await Promise.all([p]); Promise(1);",
        "location.assign(\"/home\"); location.replace(`/home`); a.setAttribute(\"href\", \"/x\");",
        "const path = location.pathname; document.location.href; document.location = \"/x\";",
        "a.setAttributeNS(null, \"xlink:href\", \"#icon\"); s.replace(a, b); o.assign(x);",
        "import { Dynamic } from \"@solidjs/web\"; export const A = () => <Dynamic component={\"div\"} />;",
        "const tick = () => {}; function step() {} setTimeout(tick, 5); setInterval(step, 1); setTimeout(function () {});",
        "const tick = () => {}; setTimeout(tick as () => void);",
        "setTimeout(() => {}); setInterval(async () => {}, 9);",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

/// Round 2's self-review: attempts to slip past each fix.
#[test]
fn round_two_self_review() {
    check(
        &[
            // B1: a computed read of `Object`, a spread call, `bind`, a definer of any object.
            (
                "Object[\"define\" + \"Property\"](Array, \"from\", { value: f });",
                Every,
            ),
            (
                "const d = Object[\"defineProperty\"]; d(Array, \"from\", g);",
                Every,
            ),
            ("const d = Object.defineProperty; d(...args);", Every),
            ("Object.defineProperty(...args);", Every),
            (
                "const b = Object.defineProperty.bind(null); b(Array, \"from\", g);",
                Every,
            ),
            ("(0, Object.assign)(Array, { from: f });", Every),
            ("[Object.assign][0](Array, { from: f });", Every),
            ("Object?.defineProperty(Array, \"from\", g);", Every),
            ("Object.defineProperty?.(Array, \"from\", g);", Every),
            (
                "const g = ({}).__defineGetter__; g.call(Array, \"from\", f);",
                Every,
            ),
            (
                "const { __defineSetter__: s } = {}; s.call(Array, \"from\", f);",
                Every,
            ),
            // B2: an optional call, a sequence, the global object, a spread, a key.
            ("setTimeout?.(\"tick()\");", Opaque),
            ("(0, setTimeout)(\"tick()\");", Opaque),
            ("globalThis.setTimeout(\"tick()\");", Opaque),
            ("setTimeout(...[\"tick()\"]);", Opaque),
            ("const { setTimeout: t } = w; t(\"tick()\");", Opaque),
            ("const t = w.setInterval; t(\"tick()\");", Opaque),
            ("setTimeout(f.bind(null));", Opaque),
            ("setTimeout(o.run);", Opaque),
            ("setTimeout(tick);", Opaque),
            ("function run(cb) { setTimeout(cb); }", Opaque),
            ("let c = () => {}; setTimeout(c);", Opaque),
            (
                "function tick() {} tick = \"go()\"; setTimeout(tick);",
                Opaque,
            ),
            ("declare function tick(): void; setTimeout(tick);", Opaque),
            ("setTimeout(cond ? () => {} : \"go()\");", Opaque),
            // B3: an array pattern, a default, a rest beside, an assignment, a parameter, a
            // spelled computed key, a `for … of` head.
            (
                "const [{ constructor: F }] = [() => {}]; F(\"x\")();",
                Opaque,
            ),
            ("const [, { defaultView: w }] = [0, document];", Opaque),
            ("const { constructor: F = null } = () => {};", Opaque),
            ("const { a: { constructor: F } = {} } = o;", Opaque),
            ("const { constructor: F, ...rest } = () => {};", Opaque),
            ("let F; ({ constructor: F } = () => {});", Opaque),
            ("let constructor; ({ constructor } = () => {});", Opaque),
            ("let F; [{ constructor: F }] = [() => {}];", Opaque),
            ("const { [\"constructor\"]: F } = () => {};", Opaque),
            ("function g({ constructor: F }) { return F; }", Opaque),
            ("for (const { defaultView } of docs) {}", Opaque),
            ("try {} catch ({ constructor: F }) {}", Opaque),
            // The other calls whose arguments are checked, held: the same route as a timer's.
            (
                "const sa = a.setAttribute; sa.call(a, \"href\", u);",
                Opaque,
            ),
            ("a.setAttribute.call(a, \"href\", u);", Opaque),
            (
                "Reflect.apply(Element.prototype.setAttribute, a, [\"onclick\", u]);",
                Opaque,
            ),
            (
                "const ce = document.createElement.bind(document); ce(tag);",
                Opaque,
            ),
            ("const { createElement: ce } = document; ce(tag);", Opaque),
        ],
        find,
    );
    // Correctly intact: a rest alone, a fresh literal's key, a computed key (a computed read,
    // the owner's ruling).
    for source in [
        "const { a, ...rest } = () => {};",
        "const [first, ...others] = list;",
        "const { value = 1 } = props;",
        "const { [k]: f } = w;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

/// Review of round 2: `prop:X={v}` compiles to `el.X = v`, a member write like route 3's.
#[test]
fn a_prop_namespace_writes_the_member() {
    check(
        &[
            (
                "export const A = (p) => <div prop:addEventListener={p.f} />;",
                Intact(Builtin::Listener),
            ),
            (
                "export const A = (p) => <button prop:onclick={p.go} />;",
                Intact(Builtin::Listener),
            ),
            (
                "export const A = (p) => <div prop:appendChild={p.f} />;",
                Intact(Builtin::Dom),
            ),
            (
                "export const A = (p) => <div prop:map={p.f} />;",
                Intact(Builtin::ArrayProto),
            ),
            (
                "export const A = (p) => <div prop:__proto__={p.f} />;",
                Every,
            ),
        ],
        find,
    );
    // Its calibration twins: a member no group names, and the same name as a plain attribute.
    for source in [
        "export const A = (p) => <input prop:value={p.v} />;",
        "export const A = (p) => <label prop:htmlFor={p.id} />;",
        "export const A = (p) => <div appendChild={p.f} />;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}
