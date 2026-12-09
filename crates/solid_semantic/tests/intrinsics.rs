//! F4, built-ins visibly replaced (`solid_semantic::intrinsics`): each route gives not-intact
//! for its group, the controls stay intact, every input the three private checks decline
//! (`facts/c4-revive`'s store rule, `facts/f2-writes`' effective writes,
//! `fix/241-reactivity-custom-element`'s exposed module) is not intact for the matching group,
//! and the self-review's attempts (checklist S9) are each pinned.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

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
        "const first = [1][0]; const k = \"count\"; const read = () => store[k]; for (let i = 0; i < n; i++) store[i];",
        "function walk(parent, top) { return parent && top; } const node = { parent: null, top: 0 };",
        "const merged = Object.assign({}, a, b); const keys = Object.keys(merged); Object.freeze(merged);",
        "const slice = Array.prototype.slice.call(list, 1); const has = Object.prototype.hasOwnProperty.call(o, \"k\");",
        "import { lazy } from \"solid-js\"; export const Page = lazy(() => import(\"./Page\"));",
        "const w = items[items.length - 1]; const { [0]: picked } = record;",
        "export const f = () => document.body; const el = document.createElement(\"div\"); el.textContent;",
        "el.setAttribute(\"title\", label); el.setAttribute(\"data-x\", value);",
        "const copy = structuredClone([1, 2]).map(f); const parsed = JSON.parse(text, (k, v) => v);",
        "const p = new Proxy(target, { get: (t) => t.value });",
        "class Store { set(k, v) {} get(k) {} } new Map().set(1, 2);",
        "const description = \"A transcript of the meeting\";",
        "type T = ReturnType<typeof setTimeout>; let handle: T;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

#[test]
fn quoted_content_properties_use_the_decoded_jsx_string() {
    for source in [
        r#"export const App = () => <p textContent="&#72;ello" />;"#,
        r#"export const App = () => <p innerHTML="&#72;ello" />;"#,
        r#"export const App = () => <p innerHTML="&#92;x3cimg>" />;"#,
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    check(
        &[
            (
                r#"export const App = () => <p innerHTML="&lt;b&gt;x" />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML={"\x3cb\x3ex"} />;"#,
                Opaque,
            ),
            // Babel's DOM output decodes a quoted text's escapes: `<b>x`, and an `<img>` that
            // runs its handler (#232 review, #361).
            (
                r#"export const App = () => <p innerHTML="\x3cb\x3ex" />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML="\x3cimg src=x onerror=Array.prototype.map=null\x3e" />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p textContent="\u003c" />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML="text"><b>child</b></p>;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML="text" children="child" />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <script textContent="code" />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p is="custom-p" innerHTML="text" />;"#,
                Opaque,
            ),
            (
                r#"export const App = (props) => <p {...props} innerHTML="text" />;"#,
                Opaque,
            ),
        ],
        find,
    );
}

/// #232's spelled-in-place forms (a number, `{"…"}`, `` {`…`} ``) take #361's narrower sink
/// (childless, no spread, `children` or `is`) and a JavaScript escape in them stays opaque: the
/// expression's value is what every compiler writes (review of the #232/#361 rebase).
#[test]
fn spelled_in_place_forms_take_the_narrow_sink() {
    check(
        &[
            (
                r#"export const App = () => <p innerHTML={"text"}><b>child</b></p>;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML={5}>x</p>;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p textContent={`text`} children="child" />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p is="custom-p" innerHTML={"text"} />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p is="custom-p" innerHTML={-1} />;"#,
                Opaque,
            ),
            (
                r#"export const App = (props) => <p {...props} innerHTML={`text`} />;"#,
                Opaque,
            ),
            (
                r#"export const App = (props) => <p {...props} textContent={2} />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <script textContent={"code"} />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <STYLE innerHTML={1} />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML={`\x3cimg src=x onerror=f()\x3e`} />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML={`\u{3c}b`} />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML={"\\x3cb"} />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p innerHTML={`\\x3cb`} />;"#,
                Opaque,
            ),
            (
                r#"export const App = () => <p textContent={"&lt;b"} />;"#,
                Opaque,
            ),
        ],
        find,
    );
    // The wrapper narrows only its own opening tag: a childless sink inside it stays a sink.
    assert!(all_intact(
        r#"export const App = () => <div title="t"><p innerHTML={"text"} /></div>;"#
    ));
    assert!(all_intact(
        r#"export const App = () => <p title={<i />} innerHTML={`text`} />;"#
    ));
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
    // c4's kept rows stay intact for timers (a key the module cannot tell, a store's too, is
    // opaque: #328).
    for kept in [
        "const k = \"count\";\nconst read = () => state[k];",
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
        // `window.setTimeout(…)` is the bare global's call (W1, `a_global_object_read_is_the_
        // bare_global`); the global object held still declines.
        (
            timer("const w = window; w.setTimeout(() => setOpen(true));"),
            Opaque,
        ),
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
        "const a = new Proxy([1], { get: () => () => {} }); a.map(f);",
        "class A extends Array {} A.from([1]).map(f);",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    // A string holding `__proto__` may be code an unseen evaluator runs (M11: what
    // `standard_prototypes`' text search caught): `Object.prototype` alone is not intact.
    let parsed =
        find("const parsed = JSON.parse(\"{\\\"__proto__\\\": {\\\"map\\\": 1}}\", (k, v) => v);");
    assert!(!parsed.opaque() && !parsed.intact(Builtin::ObjectProto));
    assert!(
        Builtin::ALL
            .iter()
            .filter(|&&group| group != Builtin::ObjectProto)
            .all(|&group| parsed.intact(group))
    );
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
    // Correctly intact: a rest alone, a fresh literal's key, a computed key that names nothing
    // (a key the module cannot tell is opaque: #328).
    for source in [
        "const { a, ...rest } = () => {};",
        "const [first, ...others] = list;",
        "const { value = 1 } = props;",
        "const { [0]: f } = w;",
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

/// Whether `source` is opaque (any group not intact otherwise does not count).
fn opaque(source: &str) -> bool {
    find(source).opaque()
}

/// Follow-up 1: an `on…` attribute's value the compiler folds into the markup is an inline
/// handler, code from a string (#274's string half); one written at runtime under a name that
/// is not Solid's event (`onerror`, `ONCLICK`) is `setAttribute`'s. Each row's one-token twin
/// is the same module the compiler writes as a listener, or nothing.
#[test]
fn a_folded_on_attribute_is_code() {
    for (code, twin) in [
        // #274: `<img onerror={"…clear" + "Timeout(i)"} />`, both spellings.
        (
            "export const A = () => <img src=\"data:,x\" onerror={\"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\"} />;",
            "export const A = (p) => <img src=\"data:,x\" onError={p.for + \"Timeout(i)\"} />;",
        ),
        (
            "export const A = (p) => <img onError={\"go\" + \"()\"} />;",
            "export const A = (p) => <img onError={p.go + \"()\"} />;",
        ),
        (
            "export const A = () => <img onClick={\"go()\"} />;",
            "export const A = () => <img onClick={go} />;",
        ),
        (
            "const c = \"go()\"; export const A = () => <img onClick={c} />;",
            "const c = go(); export const A = () => <img onClick={c} />;",
        ),
        // A binding the walk reaches later, a chain of bindings, a `let` never written.
        (
            "export const A = () => <img onClick={c} />; const c = \"go()\";",
            "export const A = () => <img onClick={c} />; const c = go;",
        ),
        (
            "const a = \"go\"; const c = a + \"()\"; export const A = () => <img onClick={c} />;",
            "const a = p.go; const c = a + \"()\"; export const A = () => <img onClick={c} />;",
        ),
        (
            "let c = \"go()\"; export const A = () => <img onClick={c} />;",
            "let c = \"go()\"; c = f; export const A = () => <img onClick={c} />;",
        ),
        (
            "export const A = () => <img onClick={`go${\"()\"}`} />;",
            "export const A = (p) => <img onClick={`go${p}`} />;",
        ),
        (
            "export const A = (p) => <img onClick={true ? \"go()\" : p.f} />;",
            "export const A = (p) => <img onClick={p.on ? \"go()\" : p.f} />;",
        ),
        // The left side decides: unknown, nothing folds, and `addEvent` gets the value.
        (
            "export const A = (p) => <img onClick={false || \"go()\"} />;",
            "export const A = (p) => <img onClick={p.f || \"go()\"} />;",
        ),
        (
            "export const A = () => <img onClick={NaN} />;",
            "export const A = () => <img onClick={undefined} />;",
        ),
        (
            "export const A = () => <img onClick={1} />;",
            "export const A = () => <img onClick={null} />;",
        ),
        (
            "const n = +1; export const A = () => <img onClick={n} />;",
            "const n = +f; export const A = () => <img onClick={n} />;",
        ),
        // A component's prop and a spread are folded the same way, as strings.
        (
            "export const A = () => <Img onError={\"go\" + \"()\"} />;",
            "export const A = (p) => <Img onError={p.go + \"()\"} />;",
        ),
        (
            "export const A = (p) => <img {...p} onError={\"go\" + \"()\"} />;",
            "export const A = (p) => <img {...p} onError={p.go + \"()\"} />;",
        ),
        // Written at runtime: `setAttribute("onerror", v)`, against Solid's `addEvent`.
        (
            "export const A = (p) => <img onerror={p.x} />;",
            "export const A = (p) => <img onError={p.x} />;",
        ),
        (
            "export const A = (p) => <img ONCLICK={p.x} />;",
            "export const A = (p) => <img onClick={p.x} />;",
        ),
        // A function's string is its own source, which only makes the function, unless the
        // module may replace its `toString`.
        (
            "const f = () => go(); f.toString = () => \"go()\"; export const A = () => <img onerror={f} />;",
            "const f = () => go(); f.toStrin = () => \"go()\"; export const A = () => <img onerror={f} />;",
        ),
        (
            "let f = () => go(); export const A = () => <img onerror={f} />;",
            "const f = () => go(); export const A = () => <img onerror={f} />;",
        ),
        (
            "export const A = (p) => <img onerror={g} />;",
            "export const A = (p) => <img onerror={undefined} />;",
        ),
        // A binding the compiler knows with the TypeScript type of the same name.
        (
            "const c = \"go()\"; type c = string; export const A = () => <img onClick={c} />;",
            "const c = go(); type c = string; export const A = () => <img onClick={c} />;",
        ),
        // A component may spread it onto an element.
        (
            "export const A = (p) => <MyEl onerror={p.x} />;",
            "export const A = (p) => <MyEl onError={p.x} />;",
        ),
        // An element's or a fragment's string (`<Comp />` may return one).
        (
            "export const A = () => <img onerror=<Go /> />;",
            "export const A = () => <img onError=<Go /> />;",
        ),
        (
            "export const A = () => <img onerror=<>{\"go()\"}</> />;",
            "export const A = () => <img onError=<>{\"go()\"}</> />;",
        ),
        (
            "export const A = (p) => <svg onload={p.x} />;",
            "export const A = (p) => <svg onLoad={p.x} />;",
        ),
    ] {
        assert!(opaque(code), "opaque expected:\n{code}");
        assert!(all_intact(twin), "intact expected (twin):\n{twin}");
    }
    // Nothing written, or a property (`el.onerror = "…"` sets no handler).
    for source in [
        "export const A = () => <img onerror={null} />;",
        "export const A = () => <img onerror={undefined} />;",
        "export const A = () => <img onerror={void 0} />;",
        "export const A = (p) => <img onerror={() => p.x} />;",
        "export const A = (p) => <img onclick={function () { p.x(); }} />;",
        "export function A() { return <img onclick={go} />; function go() {} }",
        // `on` alone names no event (`<Match on={…}>`).
        "export const A = (p) => <Match on={p.value}><div on={p.x} /></Match>;",
        "const M = [\"a\"] as const; type M = (typeof M)[number]; export const A = () => <For each={M}>{(m) => m}</For>;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    let property = find("export const A = () => <img prop:onerror={\"go\" + \"()\"} />;");
    assert!(!property.opaque() && !property.intact(Listener));
}

/// Follow-up 2: a URL the compiler folds into the markup (`<a href={"javasc" + "ript:…"}>`,
/// #274), on any element and any attribute; a JSX string's character references decoded as the
/// compiler decodes them.
#[test]
fn a_folded_script_url_is_code() {
    for (code, twin) in [
        (
            "export const A = () => <a href={\"javasc\" + \"ript:go()\"}>x</a>;",
            "export const A = () => <a href={\"javasc\" + \"ript/go()\"}>x</a>;",
        ),
        (
            "export const A = () => <iframe src={\"javasc\" + \"ript:go()\"} />;",
            "export const A = () => <iframe src={\"javasc\" + \"ript/go()\"} />;",
        ),
        (
            "const s = \"javasc\"; export const A = () => <a href={s + \"ript:go()\"} />;",
            "const s = \"javasc\"; export const A = (p) => <a href={\"/\" + p.s + \"ript:go()\"} />;",
        ),
        (
            "export const A = () => <a href={`javasc${\"ript\"}:go()`} />;",
            "export const A = () => <a href={`javasc${\"ript\"}/go()`} />;",
        ),
        (
            "export const A = () => <a href={\" JavaSc\" + \"RIPT:go()\"} />;",
            "export const A = () => <a href={\" JavaSc\" + \"RIPT/go()\"} />;",
        ),
        (
            "export const A = () => <a href={\"\\tjava\\nsc\" + \"ript:go()\"} />;",
            "export const A = () => <a href={\"\\tjava\\nsc\" + \"ript/go()\"} />;",
        ),
        (
            "export const A = () => <form action={\"javasc\" + \"ript:go()\"} />;",
            "export const A = () => <form action={\"javasc\" + \"ript/go()\"} />;",
        ),
        (
            "export const A = () => <svg><a href={\"javasc\" + \"ript:go()\"} /></svg>;",
            "export const A = () => <svg><a href={\"javasc\" + \"ript/go()\"} /></svg>;",
        ),
        (
            "export const A = () => <Link href={\"javasc\" + \"ript:go()\"} />;",
            "export const A = () => <Link href={\"javasc\" + \"ript/go()\"} />;",
        ),
        // A JSX string's references: the compiler decodes `&#97;`, never `&colon;`.
        (
            "export const A = () => <a href=\"jav&#97;script:go()\" />;",
            "export const A = () => <a href=\"javascript&colon;go()\" />;",
        ),
        (
            "export const A = () => <a href=\"javascript&#58;go()\" />;",
            "export const A = () => <a href=\"javascript&#47;go()\" />;",
        ),
    ] {
        assert!(opaque(code), "opaque expected:\n{code}");
        assert!(all_intact(twin), "intact expected (twin):\n{twin}");
    }
}

/// Follow-up 3: a computed key that is a `const` initialized with a string counts as the name it
/// spells, read or written.
#[test]
fn a_const_string_key_is_spelled() {
    for (source, twin) in [
        // Recall: the name touches no group (the twin's `let` may hold anything).
        (
            "const key = \"count\"; export const f = (state) => { state[key] = 1; };",
            // A `let` never written holds its initializer: it folds, as a read's key does.
            "let key = \"count\"; key = k; export const f = (state) => { state[key] = 1; };",
        ),
        (
            "export const f = (state) => { state[key] = 1; }; const key = `count`;",
            "export const f = (state) => { state[key] = 1; }; const key = `${count}`;",
        ),
        (
            "const key = \"count\" as const; export const f = (state) => { delete state[key]; };",
            "const key = count as const; export const f = (state) => { delete state[key]; };",
        ),
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
        let found = find(twin);
        assert!(
            Builtin::ALL.iter().all(|&group| !found.intact(group)),
            "every group not intact expected (twin):\n{twin}"
        );
    }
    // The name counts as written: a group's member, a prototype, code, a navigation.
    check(
        &[
            ("const k = \"map\"; x[k] = f;", Intact(ArrayProto)),
            ("const k = \"then\"; x[k] = f;", Intact(Timer)),
            ("const k = \"__proto__\"; o[k] = p;", Every),
            ("const k = \"textContent\"; el[k] = s;", Opaque),
            ("const k = \"href\"; a[k] = u;", Opaque),
            ("const k = \"constructor\"; const F = f[k];", Opaque),
            ("const k = \"setAttribute\"; el[k](\"onclick\", s);", Opaque),
            ("const k = \"setTimeout\"; w[k](s);", Opaque),
            ("const k = \"setTimeout\"; const { [k]: t } = w;", Opaque),
            (
                "const k = \"defaultView\"; let v; ({ [k]: v } = document);",
                Opaque,
            ),
            ("const k = \"location\"; document[k].assign(u);", Opaque),
            (
                "const k = \"prototype\"; Array[k].map = f;",
                Intact(ArrayProto),
            ),
            // `var` shadowing: the inner `key` is not the `const`.
            (
                "const key = \"count\"; export function f(state) { var key = g(); state[key] = 1; }",
                Every,
            ),
            // A `const` holding anything else (a concatenation folds: its name, #333).
            ("const k = \"constr\" + \"uctor\"; s[k] = 1;", Opaque),
            ("const k = \"ma\" + \"p\"; s[k] = 1;", Intact(ArrayProto)),
            ("const k = g(); s[k] = 1;", Every),
        ],
        find,
    );
    for source in [
        "const k = \"mop\"; x[k] = f;",
        "const k = \"co\" + \"unt\"; s[k] = 1;",
        "const k = \"constructer\"; const F = f[k];",
        "const k = \"getAttribute\"; el[k](\"onclick\", s);",
        "const k = \"hreg\"; a[k] = u;",
        "const k = \"href\"; a[k] = \"/home\";",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

/// Follow-up 4: `new Promise((r) => setTimeout(r, ms))`: the executor's first two parameters
/// are the resolving functions, never a string, unless the module writes them or `Promise`.
#[test]
fn a_promise_resolver_is_a_function() {
    for (source, twin) in [
        (
            "export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));",
            "export const sleep = (ms) => new Promises((r) => setTimeout(r, ms));",
        ),
        (
            "export const fail = (ms) => new Promise((resolve, reject) => setTimeout(reject, ms));",
            "export const fail = (ms) => new Promise((resolve, reject, x) => setTimeout(x, ms));",
        ),
        (
            "export const tick = () => new Promise(((r) => { setInterval(r, 9); }));",
            "export const tick = () => new Promise(((r) => { setInterval(r = r, 9); }));",
        ),
        (
            "import g from \"global\"; g.Promis = P; new Promise((r) => setTimeout(r));",
            "import g from \"global\"; g.Promise = P; new Promise((r) => setTimeout(r));",
        ),
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
        assert!(opaque(twin), "opaque expected (twin):\n{twin}");
    }
    for source in [
        // Written, redeclared, defaulted, passed on, or the executor not an arrow in place.
        "new Promise((r) => { r = \"go()\"; setTimeout(r); });",
        "new Promise((r) => { var r = \"go()\"; setTimeout(r); });",
        "new Promise((r = \"go()\") => setTimeout(r));",
        "new Promise(({ r }) => setTimeout(r));",
        "new Promise((r) => go(r)); function go(cb) { setTimeout(cb); }",
        "const ex = (r) => setTimeout(r); new Promise(ex);",
        "new Promise(function (r) { setTimeout(r); });",
        "new Promise((r) => { const f = (r) => setTimeout(r); f(\"go()\"); });",
        // `Promise` written or shadowed: its executor may be given anything.
        "Promise = class { constructor(f) { f(\"go()\"); } }; new Promise((r) => setTimeout(r));",
        "class Promise { constructor(f) { f(\"go()\"); } } new Promise((r) => setTimeout(r));",
        "new Promise((r) => setTimeout(r)); export function P(f) { Promise = f; }",
        // Through an alias of the global object, or a key the module does not spell.
        "import g from \"global\"; g.Promise = P; new Promise((r) => setTimeout(r));",
        "import g from \"global\"; g[k] = P; new Promise((r) => setTimeout(r));",
        "import g from \"global\"; Object.assign(g, patch); new Promise((r) => setTimeout(r));",
        "import g from \"global\"; Reflect.set(g, \"Promise\", P); new Promise((r) => setTimeout(r));",
        "export const A = (p) => <div prop:Promise={p.P} />; new Promise((r) => setTimeout(r));",
    ] {
        assert!(opaque(source), "opaque expected:\n{source}");
    }
}

/// Follow-up 5: `x instanceof Promise` reads `Promise.prototype` through the non-writable,
/// non-configurable `Function.prototype[Symbol.hasInstance]`: `Promise` is not held.
#[test]
fn instanceof_promise_holds_nothing() {
    for (source, twin) in [
        (
            "export const isP = (x) => x instanceof Promise;",
            "export const isP = (x) => x in Promise;",
        ),
        (
            "export const isP = (x) => x instanceof (Promise as any);",
            "export const isP = (x) => x === (Promise as any);",
        ),
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
        assert!(
            !find(twin).intact(Timer),
            "Timer not intact expected (twin):\n{twin}"
        );
    }
    check(
        &[
            (
                "Promise[Symbol.hasInstance] = f; x instanceof Promise;",
                Intact(Timer),
            ),
            (
                "Object.defineProperty(Promise, Symbol.hasInstance, { value: f }); x instanceof Promise;",
                Every,
            ),
            ("Function.prototype[Symbol.hasInstance] = f;", Every),
            (
                "class P extends Promise { static [Symbol.hasInstance]() { return true; } }",
                Every,
            ),
        ],
        find,
    );
}

/// Review of the follow-ups, B1: a navigating name written in any position (a pattern, a loop's
/// head, an update, a compound assignment), through a `const` key or spelled, is a navigation
/// to a URL the module does not spell. Each row's twin names nothing that navigates.
#[test]
fn a_navigation_in_every_write_position() {
    for (code, twin) in [
        (
            "const k = \"href\"; export function f(link) { [link[k]] = [\"javasc\" + \"ript:void 0\"]; }",
            "const k = \"hreg\"; export function f(link) { [link[k]] = [\"javasc\" + \"ript:void 0\"]; }",
        ),
        (
            "const k = \"href\"; export function f(link) { for (link[k] of [\"javasc\" + \"ript:void 0\"]) {} }",
            "const k = \"hreg\"; export function f(link) { for (link[k] of [\"javasc\" + \"ript:void 0\"]) {} }",
        ),
        (
            "const k = \"href\"; export function f(link, u) { ({ a: link[k] } = { a: u }); }",
            "const k = \"hreg\"; export function f(link, u) { ({ a: link[k] } = { a: u }); }",
        ),
        (
            "const k = \"src\"; export function f() { const fr = document.createElement(\"iframe\"); [fr[k]] = [\"javasc\" + \"ript:go()\"]; document.body.append(fr); }",
            "const k = \"srd\"; export function f() { const fr = document.createElement(\"iframe\"); [fr[k]] = [\"javasc\" + \"ript:go()\"]; document.body.append(fr); }",
        ),
        (
            "const k = \"href\"; export function f(u) { [location[k]] = [u]; }",
            "const k = \"hreg\"; export function f(u) { [location[k]] = [u]; }",
        ),
        (
            "const k = \"href\"; export function f(o) { for (location[k] in o); }",
            "const k = \"hreg\"; export function f(o) { for (location[k] in o); }",
        ),
        // Spelled names, which main answered intact.
        (
            "export function f(u) { [location.href] = [u]; }",
            "export function f(u) { [location.hreg] = [u]; }",
        ),
        (
            "export function f(fr, u) { [fr.src] = [u]; }",
            "export function f(fr, u) { [fr.srd] = [u]; }",
        ),
        (
            "export function f(u) { [location] = [u]; }",
            "export function f(u) { [locatio] = [u]; }",
        ),
        (
            "export function f(o) { for (location in o); }",
            "export function f(o) { for (locatio in o); }",
        ),
        (
            "export function f(u) { location.href += u; }",
            "export function f(u) { location.hreg += u; }",
        ),
        (
            "export function f(u) { (location.href as any) = u; }",
            "export function f(u) { (location.hreg as any) = u; }",
        ),
    ] {
        assert!(opaque(code), "opaque expected:\n{code}");
        assert!(all_intact(twin), "intact expected (twin):\n{twin}");
    }
    // A string the module spells, given directly (or by a logical assignment).
    for source in [
        "const k = \"href\"; export function f(link) { link[k] = \"/home\"; }",
        "export function f(link) { link.href ||= \"/home\"; location.href = `/x`; }",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

/// Review of the follow-ups, B2: a local `undefined` read inside an initializer is its binding,
/// as the compiler's binding table reads it, not `undefined`.
#[test]
fn a_local_undefined_is_its_binding() {
    for (code, twin) in [
        (
            "const undefined = \"go()\"; const handler = undefined; export const Image = () => <img onError={handler} />;",
            "const undefined = go(); const handler = undefined; export const Image = () => <img onError={handler} />;",
        ),
        (
            "const undefined = 1; const flag = undefined; export const A = () => <a href={flag ? \"javasc\" + \"ript:void 0\" : \"/\"} />;",
            "const undefined = 0; const flag = undefined; export const A = () => <a href={flag ? \"javasc\" + \"ript:void 0\" : \"/\"} />;",
        ),
    ] {
        assert!(opaque(code), "opaque expected:\n{code}");
        assert!(all_intact(twin), "intact expected (twin):\n{twin}");
    }
}

/// A folded string's summary (its names and its ends) finds what the whole string would, across
/// any seam: a long string, and names split at every position.
#[test]
fn a_long_folded_string_is_summarized() {
    let long = "a".repeat(5_000);
    for (code, twin) in [
        (
            format!(
                "const s = \"{long}javasc\"; export const A = () => <a href={{s + \"ript:go()\"}} />;"
            ),
            format!(
                "const s = \"{long}javasc\"; export const A = () => <a href={{s + \"ript/go()\"}} />;"
            ),
        ),
        (
            format!(
                "const s = \"javasc\"; export const A = () => <a href={{s + \"ript:{long}\"}} />;"
            ),
            format!(
                "const s = \"javasc\"; export const A = () => <a href={{s + \"ript/{long}\"}} />;"
            ),
        ),
        (
            format!(
                "export const A = () => <a href={{`{long}java${{\"\\n  \\n  sc\"}}ript:go()`}} />;"
            ),
            format!(
                "export const A = () => <a href={{`{long}java${{\"\\n  \\n  sc\"}}ript/go()`}} />;"
            ),
        ),
        // A string that ends in `:script`, or is `script` (a tag name), only once folded.
        (
            format!(
                "const s = \"{long}\"; export const A = () => <a href={{s + \":SCR\" + \"IPT\"}} />;"
            ),
            format!(
                "const s = \"{long}\"; export const A = () => <a href={{s + \"/SCR\" + \"IPT\"}} />;"
            ),
        ),
        (
            "export const A = () => <i id={\"scr\" + \"ipt\"} />;".to_owned(),
            "export const A = () => <i id={\"scr\" + \"ipz\"} />;".to_owned(),
        ),
    ] {
        assert!(opaque(&code), "opaque expected:\n{code}");
        assert!(all_intact(&twin), "intact expected (twin):\n{twin}");
    }
    // Every split of a timer's name and of `javascript:` across two folded parts.
    for (name, group) in [
        ("requestAnimationFrame", Some(Timer)),
        ("javascript:", None),
    ] {
        for at in 1..name.len() {
            let (left, right) = name.split_at(at);
            let source = format!(
                "const a = \"{long}{left}\"; const b = \"{right}{long}\"; export const A = () => <i title={{a + b}} />;"
            );
            let found = find(&source);
            match group {
                Some(group) => assert!(!found.intact(group), "{name} split at {at}"),
                None => assert!(found.opaque(), "{name} split at {at}"),
            }
        }
    }
}

/// The follow-ups' work is linear (review B3): a binding folded once however often it is read,
/// a reference scan once per binding, a long folded string summarized once.
fn measure(source: &str) -> bool {
    find(source).opaque()
}

fn reads_in_jsx(init: &str, n: usize) -> String {
    let mut source = format!("const value = {init};\nexport const A = () => <div>");
    for _ in 0..n {
        source.push_str("<i id={value} />");
    }
    source + "</div>;\n"
}

#[test]
fn a_binding_read_by_n_attributes_is_linear() {
    scaling::assert_linear(
        "Intrinsics::find, a binding read by n JSX attributes",
        1_000,
        |n| reads_in_jsx("\"a\"", n),
        |source: &String| measure(source),
    );
}

#[test]
fn a_long_binding_read_by_n_attributes_is_linear() {
    scaling::assert_linear(
        "Intrinsics::find, a binding of n×20 characters read by n JSX attributes",
        500,
        |n| reads_in_jsx(&format!("\"{}\"", "a".repeat(20 * n)), n),
        |source: &String| measure(source),
    );
}

#[test]
fn a_resolver_given_to_n_timers_is_linear() {
    scaling::assert_linear(
        "Intrinsics::find, a Promise resolver given to n timers",
        1_000,
        |n| {
            let mut source = String::from("export const wait = () => new Promise((resolve) => {\n");
            for _ in 0..n {
                source.push_str("setTimeout(resolve, 1);\n");
            }
            source + "});\n"
        },
        |source: &String| measure(source),
    );
}

#[test]
fn a_function_given_to_n_timers_is_linear() {
    scaling::assert_linear(
        "Intrinsics::find, a function given to n timers",
        1_000,
        |n| {
            let mut source = String::from("function cb() {}\n");
            for _ in 0..n {
                source.push_str("setTimeout(cb, 1);\n");
            }
            source
        },
        |source: &String| measure(source),
    );
}

/// The DOM globals (`Intrinsics::dom_global_intact`, gaps-server-rules E): each route that may
/// install `document` on the global object, its one-token twin that does not, and the routes
/// that only reach the global object (intact). `solid_equiv`'s `server_dom` runs the same
/// shapes on Node.
#[test]
fn dom_globals_installed() {
    let rows: &[(&str, bool)] = &[
        // Reaching the global object installs nothing.
        ("document.title;", true),
        ("const g = globalThis; g.foo = 1;", true),
        ("globalThis.foo = 1;", true),
        ("globalThis.documen = {};", true),
        ("window.addEventListener('x', () => {});", true),
        ("export const f = () => typeof document;", true),
        ("import g from './g'; g.documen = {};", true),
        ("import g from './g'; f(g);", true),
        ("const doc = document; doc.title = 'x';", true),
        ("const { document: d } = globalThis; d.title;", true),
        ("import x from './document-title'; x();", true),
        ("export * from './document';", true),
        ("const m = import('./document');", true),
        ("throw new Error('documentation');", true),
        ("const s = 'documents';", true),
        ("const o = { documen: 1 };", true),
        // A write of the global, or of a member named so on any receiver.
        ("document = {};", false),
        ("delete globalThis.document;", false),
        ("globalThis.document = {};", false),
        ("window.document = {};", false),
        ("global.document ??= {};", false),
        ("import g from './g'; g.document = {};", false),
        ("(globalThis as any).document = {};", false),
        ("globalThis['document'] = {};", false),
        ("const k = 'document'; globalThis[k] = {};", false),
        ("export function f(k) { globalThis[k] = {}; }", false),
        ("({ a: globalThis.document } = { a: {} });", false),
        ("for (globalThis.document of [{}]);", false),
        ("globalThis.document++;", false),
        (
            "export const A = (p) => <div prop:document={p.x} />;",
            false,
        ),
        // Route 5: every name.
        ("Object.assign(globalThis, p);", false),
        ("Object.assign(globalThis, { ...p });", false),
        // A1: literal sources are named writes (`globalThis.a = {}` installs nothing).
        ("Object.assign(globalThis, { a: {} });", true),
        (
            "Object.assign(globalThis, { a: {} }, { document: {} });",
            false,
        ),
        ("Object.assign(globalThis, { document: {} });", false),
        (
            "const k = 'document'; Object.assign(globalThis, { [k]: {} });",
            false,
        ),
        (
            "Object.assign(globalThis, { ['docu' + 'ment']: {} });",
            false,
        ),
        (
            "Object.defineProperty(globalThis, 'document', { value: {} });",
            false,
        ),
        ("Reflect.set(globalThis, 'document', {});", false),
        ("Object.prototype.document = {};", false),
        ("Object.setPrototypeOf(globalThis, {});", false),
        // An object literal's key: a patch an unseen `assign` may copy.
        (
            "import { assign } from 'lodash'; assign(globalThis, { document: {} });",
            false,
        ),
        // Code from a string.
        ("eval('1');", false),
        ("new Function('return 1')();", false),
        ("export const f = (c) => setTimeout(c);", false),
        ("const F = (() => {}).constructor;", false),
        (
            "import vm from 'node:vm'; vm.runInThisContext('globalThis.document = {}');",
            false,
        ),
        (
            "import vm from 'node:vm'; vm.runInThisContext(`document = {}`);",
            false,
        ),
        ("export const m = (s) => import(s);", false),
        // Review of #266's facts, B1: `Object` and `Reflect` reached through the global object.
        (
            "globalThis.Reflect.set(globalThis, ['docu', 'ment'].join(''), {});",
            false,
        ),
        (
            "globalThis.Object.defineProperty(globalThis, 'docu' + 'ment', { value: {} });",
            false,
        ),
        (
            "const { Object: O } = globalThis; O.assign(globalThis, { ['docu' + 'ment']: {} });",
            false,
        ),
        (
            "export const f = (p) => window.Object.assign(window, p);",
            false,
        ),
        (
            "import g from './g'; export const f = (k, v) => g.Reflect.set(g, k, v);",
            false,
        ),
        (
            "const R = globalThis['Reflect']; R.set(globalThis, 'x', 1);",
            false,
        ),
        (
            "const R = globalThis.Reflec; R.set(globalThis, 'x', 1);",
            true,
        ),
        // B2: class fields' keys, static or not, and computed keys the module does not spell.
        (
            "import util from 'node:util'; util._extend(globalThis, new (class { document = {}; })());",
            false,
        ),
        ("export class X { static document = {}; }", false),
        ("export class X { accessor document = {}; }", false),
        ("export class X { documen = {}; static window2 = 1; }", true),
        ("export const f = (k) => ({ [k]: {} });", false),
        (
            "export const f = (k) => new (class { [k] = {}; })();",
            false,
        ),
        (
            "export const f = (k) => ({ ['documen']: {}, [1]: 2 });",
            true,
        ),
        ("export class X { #document = {}; }", true),
        // B3: an object literal's methods, getters and setters are keys too.
        ("export const o = { document() {} };", false),
        ("export const o = { get document() { return 1; } };", false),
        ("export const o = { set document(v) {} };", false),
        ("export const o = { ['docu' + 'ment']() {} };", false),
        (
            "export const o = { get ['docu' + 'ment']() { return {}; } };",
            false,
        ),
        ("export const o = { async *['docu' + 'ment']() {} };", false),
        (
            "export const o = { documen() {}, get windo() { return 1; } };",
            true,
        ),
        // B4: a class's methods and accessors, static or not (a descriptor copier copies them).
        ("export class X { static document() {} }", false),
        (
            "export class X { static get document() { return 1; } }",
            false,
        ),
        ("export class X { get document() { return 1; } }", false),
        ("export class X { set document(v) {} }", false),
        ("export const f = (k) => class { static [k]() {} };", false),
        (
            "export class X { static documen() {} get windo() { return 1; } }",
            true,
        ),
        ("export class X { constructor() {} #document() {} }", true),
        // `Object` and `Reflect` reached by reflection with a spelled key.
        (
            "Reflect.get(globalThis, 'Reflect').set(globalThis, 'x', 1);",
            false,
        ),
        (
            "Object.getOwnPropertyDescriptor(globalThis, 'Object').value.keys({});",
            false,
        ),
        ("Reflect.get(globalThis, 'Reflec');", true),
    ];
    let failures: Vec<String> = rows
        .iter()
        .filter(|(source, intact)| find(source).dom_global_intact("document") != *intact)
        .map(|(source, intact)| format!("intact={intact} expected: {source}"))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Reaching the global object still makes the module opaque for the groups.
    let reached = find("const g = globalThis;");
    assert!(reached.opaque() && reached.dom_global_intact("document"));
    // `with` (a classic script's): every name.
    assert!(!find_in("probe.js", "with ({}) {}").dom_global_intact("document"));
    // A classic script's top-level `var` or function is the global object's.
    assert!(!find_in("probe.js", "var document = {};").dom_global_intact("document"));
    assert!(!find_in("probe.js", "function window() {}").dom_global_intact("window"));
    assert!(find_in("probe.js", "var documen = {};").dom_global_intact("document"));
    // Each name apart: a write of `window` leaves `document` intact.
    let window = find("globalThis.window = {};");
    assert!(!window.dom_global_intact("window") && window.dom_global_intact("document"));
    // A name outside the list is never intact; nothing is in an unknown module.
    assert!(!find("").dom_global_intact("Element"));
    assert!(!Intrinsics::unknown().dom_global_intact("document"));
}

#[test]
fn one_string_of_n_words_is_linear() {
    scaling::assert_linear(
        "Intrinsics::find, one string of n words naming DOM globals",
        1_000,
        |n| format!("f('{}');\n", "documents window self ".repeat(n)),
        |source: &String| find(source).dom_global_intact("document"),
    );
}

#[test]
fn n_strings_naming_dom_globals_are_linear() {
    scaling::assert_linear(
        "Intrinsics::find, n strings of 20 words",
        500,
        |n| {
            let mut source = String::new();
            for _ in 0..n {
                source.push_str("f('documents windows selfish alerts navigators caches');\n");
            }
            source
        },
        |source: &String| find(source).dom_global_intact("document"),
    );
}

/// #290: a prototype reached by reflection. A string the module spells naming a prototype's
/// key or the statics (`prototype`, `__proto__`, `Object`, `Reflect`: a literal, a template, a
/// `const`, a concatenation the module folds, spread or not), a `prototype` the module does not
/// follow to a global or its own class, a destructuring key reaching one, a reader held, or a
/// prototype's own method called on it: every group is not intact, a read alone too (the walk
/// does not follow what the reflective call hands out: a prototype, a descriptor, an accessor).
#[test]
fn a_prototype_reached_by_reflection() {
    check(
        &[
            // The issue's two shapes, and Object.prototype given an enumerable member.
            ("Reflect.get(Array, \"prototype\").toString = f;", Every),
            (
                "({}).__lookupGetter__(\"__proto__\").call({}).valueOf = f;",
                Every,
            ),
            ("Reflect.get(Object, \"prototype\").extra = 1;", Every),
            // Descriptors, accessors, definers.
            (
                "Object.getOwnPropertyDescriptor(Array, \"prototype\").value.extra = 1;",
                Every,
            ),
            (
                "const d = Object.getOwnPropertyDescriptor(Object, \"prototype\"); d.value.extra = 1;",
                Every,
            ),
            (
                "Object.getOwnPropertyDescriptors(Array).prototype.value.extra = 1;",
                Every,
            ),
            (
                "const d = Object.getOwnPropertyDescriptors(Array); d.prototype.value.extra = 1;",
                Every,
            ),
            (
                "Reflect.getOwnPropertyDescriptor(Array, 'prototype').get;",
                Every,
            ),
            ("({}).__lookupSetter__(\"__proto__\");", Every),
            ("({}).__defineGetter__(\"__proto__\", f);", Every),
            // Every spelling of the key.
            ("Reflect.get(Array, 'prototype').extra = 1;", Every),
            ("Reflect.get(Array, `prototype`).extra = 1;", Every),
            (
                "Reflect.get(Array, \"prototype\" as const).extra = 1;",
                Every,
            ),
            (
                "Reflect.get(Array, String.raw`prototype`).extra = 1;",
                Every,
            ),
            ("Array[`prototype`].extra = 1;", Every),
            ("const k = \"prototype\"; Array[k].extra = 1;", Every),
            ("const k = `__proto__`; [][k].extra = 1;", Every),
            ("Array[\"proto\" + \"type\"].extra = 1;", Every),
            ("Array[`proto${\"type\"}`].extra = 1;", Every),
            (
                "Array[(\"pro\" + \"to\") + (`ty` + \"pe\")].extra = 1;",
                Every,
            ),
            // A part of a longer string, or of one the module cannot fold, is spelled too.
            (
                "export const f = (x) => Reflect.get(x, x + (\"proto\" + \"type\"));",
                Every,
            ),
            ("const s = (\"proto\" + \"type\") + \"s\";", Every),
            (
                "const s = `${(\"__pro\" + \"to__\") as string}${g()}`;",
                Every,
            ),
            (
                "const k = \"proto\"; Reflect.get(Array, k + \"type\").extra = 1;",
                Every,
            ),
            (
                "const k = \"__pro\" + \"to__\"; Reflect.get([], k).extra = 1;",
                Every,
            ),
            // Spread, an argument list, a key in any position.
            ("Reflect.get(Array, ...[\"prototype\"]).extra = 1;", Every),
            (
                "Reflect.apply(Reflect.get, null, [Array, \"prototype\"]).extra = 1;",
                Every,
            ),
            ("const keys = { ...[\"prototype\"] };", Every),
            ("const keys = [\"__proto__\"];", Every),
            ("const o = { \"prototype\": 1 };", Every),
            // A prototype not followed to a global or the module's own class.
            ("const A = Array; A.prototype.extra = 1;", Every),
            (
                "import { Base } from \"./base\"; Base.prototype.extra = 1;",
                Every,
            ),
            ("class A {} A = B; A.prototype.extra = 1;", Every),
            ("export const f = (C) => { C.prototype.extra = 1; };", Every),
            ("const { prototype: p } = Array; p.extra = 1;", Every),
            ("const { __proto__: p } = []; p.extra = 1;", Every),
            ("let p; ({ prototype: p } = Array); p.extra = 1;", Every),
            // A reader of a prototype held.
            ("const gp = Object.getPrototypeOf; gp([]).extra = 1;", Every),
            ("Object.getPrototypeOf.call(null, []).extra = 1;", Every),
            ("const { getPrototypeOf: gp } = o; gp([]).extra = 1;", Every),
            (
                "const look = ({}).__lookupGetter__; look.call({}, k);",
                Every,
            ),
            // A prototype's own method called on it.
            ("Array.prototype.push(f);", Every),
            ("[].__proto__.valueOf().extra = 1;", Every),
            ("Object.getPrototypeOf([]).valueOf().extra = 1;", Every),
            // A read alone: the reflective call's result is not followed.
            ("Reflect.get(Array, \"prototype\");", Every),
            ("Reflect.get(Array, \"prototype\").map.call(xs, f);", Every),
            // Review B1: a prototype reached through an optional chain.
            ("const p = []?.__proto__; p.extra = 1;", Every),
            ("const p = x?.__proto__; p.extra = 1;", Every),
            ("const p = Array?.prototype; p.extra = 1;", Every),
            ("(Array?.prototype).extra = 1;", Every),
            ("(Object?.prototype).polluted = 1;", Every),
            ("([]?.__proto__).extra = 1;", Every),
            ("(Object?.getPrototypeOf([])).extra = 1;", Every),
            ("(Object.getPrototypeOf?.({})).polluted = 1;", Every),
            ("const p = Object?.getPrototypeOf([]); p.extra = 1;", Every),
            ("export const f = (y) => (y?.__proto__).x = 1;", Every),
            ("const p = Array?.[\"prototype\"]; p.extra = 1;", Every),
            ("const p = []?.[\"__proto__\"]; p.extra = 1;", Every),
            ("(Array?.prototype!).extra = 1;", Every),
            ("(Object?.getPrototypeOf)([]).extra = 1;", Every),
            ("(Array?.prototype).push(f);", Every),
            // Review B2: the key spelled as an identifier: a key, a method's, a class member's
            // or a binding's name, an export's, an enum member's, a component's prop.
            (
                "for (const k in { prototype: 0 }) Reflect.get(Array, k).extra = 1;",
                Every,
            ),
            (
                "Reflect.get(Array, Object.keys({ prototype: 0 })[0]).extra = 1;",
                Every,
            ),
            (
                "function prototype() {} Reflect.get(Array, prototype.name).extra = 1;",
                Every,
            ),
            ("const o = { prototype() {} };", Every),
            ("const o = { get __proto__() { return 1; } };", Every),
            ("class A { prototype() {} }", Every),
            ("class A { static Reflect = 1; }", Every),
            ("const prototype = () => {};", Every),
            ("export const f = (prototype) => prototype;", Every),
            ("const Reflect = {};", Every),
            ("const f = () => {}; export { f as prototype };", Every),
            ("enum E { prototype }", Every),
            ("export const A = (p) => <B prototype={p.x} />;", Every),
            ("prototype = function () {};", Every),
            ("const o = { Object: 1 };", Every),
            // The statics by reflection, spread or held in a `const` (round 3's note 1).
            ("Reflect.get(g, ...['Reflect']).set(g, 'x', 1);", Every),
            (
                "const k = 'Reflect'; Reflect.get(g, k).set(g, 'x', 1);",
                Every,
            ),
            ("const o = { ...['Object'] };", Every),
        ],
        find,
    );
    // The DOM globals: the statics reached through a spread key.
    for source in [
        "import g from './g'; Reflect.get(g, ...['Reflect']).set(g, 'document', 1);",
        "import g from './g'; const k = `Obj${'ect'}`; g[k].assign(g, p);",
    ] {
        assert!(
            !find(source).dom_global_intact("document"),
            "document not intact expected:\n{source}"
        );
    }
    // Correctly intact: a twin a letter short, a comparison, a key test, the module's own
    // classes and functions, the followed spellings read through a name.
    for source in [
        "Reflect.get(Array, \"prototyp\").extra = 1;",
        "Reflect.get([], \"__proto\").extra = 1;",
        "Array[\"proto\" + \"typ\"].extra = 1;",
        "const s = \"proto\" + \"types\"; const t = `proto${\"type\"}s`;",
        "const k = \"prototyp\"; Array[k].extra = 1;",
        "Reflect.get(g, 'Reflec');",
        "export const safe = (key) => key === \"__proto__\" || key !== \"prototype\" || key == 'Object';",
        "export function merge(key) { switch (key) { case \"__proto__\": case `prototype`: return; } }",
        "export const has = (o) => \"prototype\" in o;",
        "class A {} A.prototype.extra = 1; function F() {} F.prototype.m = function () {};",
        "Array[\"prototype\"].map.call(xs, f); x[\"__proto__\"].hasOwnProperty.call(o, k);",
        "const slice = Array.prototype.slice.call(list, 1); Object.getPrototypeOf(x).map;",
        "x.__lookupGetter__(\"value\"); const { proto } = o; const prototypes = 1;",
        // Review B1's twins: a chained prototype read through a name.
        "const n = Array?.prototype.slice.call(xs, 1); x?.__proto__?.hasOwnProperty; Object.getPrototypeOf?.(x)?.map;",
        "const p = Array?.prototyp; p.extra = 1; const q = x?.[\"__proto\"]; q.extra = 1;",
        // Review B2's twins: `__proto__` setting a literal's prototype names no key; a letter
        // short.
        "const dict = { __proto__: null, a: 1 }; const o = { \"__proto__\": base };",
        "const o = { prototyp: 0, protos() {} }; function prototyp() {} class Objects {}",
        "export const A = (p) => <B proto={p.x} objects={1} />;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    // M11: a string holding `prototype` may be code an unseen evaluator runs, as
    // `standard_prototypes`' text search read it: `Object.prototype` alone is not intact.
    let prose = find("const description = \"A prototype of the Object page\";");
    assert!(!prose.opaque() && !prose.intact(ObjectProto));
    assert!(
        Builtin::ALL
            .iter()
            .filter(|&&group| group != ObjectProto)
            .all(|&group| prose.intact(group))
    );
}

#[test]
fn a_concatenation_of_n_strings_is_linear() {
    scaling::assert_linear(
        "Intrinsics::find, one concatenation of n strings",
        100,
        |n| format!("f(\"a\"{});\n", " + \"bcd\"".repeat(n)),
        |source: &String| measure(source),
    );
}

/// A concatenation of 40 strings: 79 nodes, past the attribute fold's budget (64).
fn long() -> String {
    (0..40)
        .map(|index| format!("\"c{index} \""))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// `typeof` of a global reads no member and hands out no value, and an inert attribute of a
/// native element runs no code whatever its folded value (F4 precision): intact; their twins
/// that reach the global object, or whose value may run code, stay opaque.
#[test]
fn typeof_and_inert_attributes() {
    let long = long();
    for source in [
        "if (typeof window !== \"undefined\") run();".to_owned(),
        "export const isBrowser = typeof window !== \"undefined\" && typeof document === \"object\";".to_owned(),
        "const kinds = [typeof globalThis, typeof self, typeof (window), typeof (window as any), typeof eval, typeof Function];".to_owned(),
        "const kinds = [typeof setTimeout, typeof location, typeof Promise, typeof Object, typeof Reflect, typeof addEventListener];".to_owned(),
        "const missing = typeof notAGlobal === \"undefined\";".to_owned(),
        format!("export const C = () => <div class={{{long}}} />;"),
        format!("export const C = () => <span title={{{long}}} alt={{{long}}} placeholder={{{long}}} aria-label={{{long}}} />;"),
        format!("export const C = () => <svg class={{{long}}}><rect class={{{long}}} /></svg>;"),
        format!("export const C = () => <Box><div CLASS={{{long}}} /></Box>;"),
        "export const C = () => <div class={typeof window} />;".to_owned(),
        "const kind = typeof window; export const C = () => <div class={kind} />;".to_owned(),
        // A global-object read is the bare global (W1): `typeof Array`.
        "const kind = typeof window.Array;".to_owned(),
    ] {
        assert!(all_intact(&source), "intact expected:\n{source}");
    }
    let rows: Vec<String> = [
        // The global object reached past `typeof`, or alongside it.
        "const w = typeof window !== \"undefined\" ? window : null;".to_owned(),
        "const kind = typeof window; const w = window;".to_owned(),
        "if (typeof setTimeout === \"function\") setTimeout(code, 0);".to_owned(),
        "const kind = typeof eval; eval(code);".to_owned(),
        // Past the budget: a value that may run code, or an element that is not native.
        format!("export const C = () => <div onclick={{{long}}} />;"),
        format!("export const C = () => <div onClick={{{long}}} />;"),
        format!("export const C = () => <a href={{{long}}} />;"),
        format!("export const C = () => <iframe src={{{long}}} />;"),
        format!("export const C = () => <form action={{{long}}} />;"),
        format!("export const C = () => <button formaction={{{long}}} />;"),
        format!("export const C = () => <div style={{{long}}} />;"),
        format!("export const C = () => <div id={{{long}}} />;"),
        format!("export const C = () => <img name={{{long}}} />;"),
        format!("export const C = () => <div data-bind={{{long}}} />;"),
        format!("export const C = () => <meta content={{{long}}} />;"),
        format!("export const C = () => <Box class={{{long}}} />;"),
        format!("export const C = () => <x-el class={{{long}}} />;"),
        format!("export const C = () => <div attr:class={{{long}}} />;"),
        // A folded string that is code stays code, on an inert attribute too.
        "export const C = () => <div class={\"java\" + \"script:x\"} />;".to_owned(),
    ]
    .into();
    let rows: Vec<(&str, Not)> = rows.iter().map(|row| (row.as_str(), Opaque)).collect();
    check(&rows, find);
    // A timer's name in a folded string still names the timer (route 6); a global-object read
    // is the bare global (W1), whose prototype written past `typeof` is every group's.
    check(
        &[
            (
                "export const C = () => <div class={\"setTim\" + \"eout\"} />;",
                Intact(Timer),
            ),
            (
                "if (typeof window !== \"undefined\") window.Array.prototype[Symbol.iterator] = f;",
                Every,
            ),
        ],
        find,
    );
}

/// #308: a navigating attribute of an element (`href`, `src`, `action`, `formaction`,
/// `xlink:href`; any case, under `attr:` or `prop:` too) given a value the module does not tell
/// is a URL that may be `javascript:`, as `setAttribute("href", u)` is: opaque. A value it
/// tells stays intact: a string, number, boolean, `null` or `undefined` it folds to, the branch
/// a folded test takes or either spelled branch, the right of `&&`, a concatenation or template
/// whose leading string rules out a scheme; a component's prop, a Solid namespace that is not
/// the attribute (`on:`), and a non-navigating attribute too.
#[test]
fn a_runtime_url_in_a_navigating_attribute_is_code() {
    let long = long();
    let rows: Vec<String> = [
        // The issue's row, and the `setAttribute` it mirrors.
        "let s = \"javas\"; s += \"cript:alert(1)\"; export const C = () => <a href={s}>x</a>;",
        "let s = \"javas\"; s += \"cript:alert(1)\"; el.setAttribute(\"href\", s);",
        "export const C = (p) => <a href={p.url}>x</a>;",
        "export const C = (p) => <a href={p.s + \"ript:go()\"} />;",
        "const [url] = createSignal(\"/\"); export const C = () => <a href={url()}>x</a>;",
        "export const C = (p) => <iframe src={p.src} />;",
        // An `<img>` that may be another element, or whose `src` is its member.
        "export const C = (p) => <img {...p} src={p.src} />;",
        "export const C = (p) => <img is=\"x-img\" src={p.src} />;",
        "export const C = (p) => <img prop:src={p.src} />;",
        "export const C = (p) => <svg:img src={p.src} />;",
        "export const C = (p) => <Dynamic component=\"img\" src={p.src} />;",
        "export const C = (p) => <img href={p.src} />;",
        "export const C = (p) => <form action={p.to} />;",
        "export const C = (p) => <button formaction={p.to} />;",
        "export const C = (p) => <button formAction={p.to} />;",
        "export const C = (p) => <a HREF={p.url} />;",
        "export const C = (p) => <svg><a xlink:href={p.url} /></svg>;",
        "export const C = (p) => <a attr:href={p.url} />;",
        "export const C = (p) => <a prop:href={p.url} />;",
        "export const C = (p) => <x-link href={p.url} />;",
        "export const C = (p) => <svg:a href={p.url} />;",
        "export const C = (p) => <Dynamic component=\"a\" href={p.url} />;",
        // A value only partly told.
        "export const C = (p) => <iframe src={[p.src]} />;",
        "export const C = (p) => <a href={p.url ?? \"#\"} />;",
        "export const C = (p) => <a href={p.url || \"#\"} />;",
        "export const C = (p) => <a href={p.on() ? p.url : \"/\"} />;",
        "export const C = (p) => <a href={`${p.url}/x`} />;",
        "export const C = (p) => <a href={`java${p.rest}`} />;",
        "export const C = (p) => <a href={\"java\" + p.rest} />;",
        "export const C = (p) => <a href={\" \\tja\\nva\" + p.rest} />;",
        "export const C = (p) => <a href={p.a + \"/x\"} />;",
        "export const C = (p) => <a href={() => p.url} />;",
        // A `var` read where its declarator may not have run is `undefined`, not its
        // initializer (review of #308, B1): the fold's unread branch is read.
        "if (import.meta.env.DEV) { var on = true; }\nexport const C = (p) => <iframe src={on ? \"/\" : p.u} />;",
        "if (import.meta.env.DEV) { var d = \"/\"; }\nexport const C = (p) => <iframe src={d || p.u} />;",
        "if (import.meta.env.DEV) { var d = \"/\"; }\nexport const C = (p) => <iframe src={d ?? p.u} />;",
        "if (import.meta.env.DEV) { var d = \"/\"; }\nconst e = d; export const C = (p) => <iframe src={e || p.u} />;",
        "var d = \"/\"; export const C = (p) => <a href={d} />;",
        // The compiler's native-tag rule: `<My-Link>` is an element.
        "export const C = (p) => <My-Link href={p.url} />;",
        // An SVG animation of `href` given a value the module does not tell.
        "export const C = (p) => <svg><a><animate attributeName=\"href\" values={p.v} /></a></svg>;",
        "export const C = (p) => <svg><a><set attributeName=\"xlink:href\" to={p.v} /></a></svg>;",
        "export const C = (p) => <svg><a><set attributeName=\"HREF\" from={p.v} /></a></svg>;",
        "export const C = (p) => <svg><a><animate attributeName=\"href\" by={p.v} /></a></svg>;",
        "export const C = (p) => <svg><a><set attributeName={p.n} to={p.v} /></a></svg>;",
        "export const C = (p) => <svg><a><animate attributeName=\"href\" values={\"/a;\" + p.v} /></a></svg>;",
        "export const C = () => <svg><a><set attributeName=\"href\" to=\"javascript:alert(1)\" /></a></svg>;",
        // A value read back from the DOM (review of #307, note 2).
        "let d; export const C = (p) => <><div ref={d} class={p.c} /><a href={d.className} /></>;",
    ]
    .iter()
    .map(|row| (*row).to_owned())
    .chain([format!("export const C = () => <a href={{{long}}} />;")])
    .collect();
    let rows: Vec<(&str, Not)> = rows.iter().map(|row| (row.as_str(), Opaque)).collect();
    check(&rows, find);
    for source in [
        "export const C = () => <a href=\"/home\">x</a>;",
        "export const C = () => <a href={\"/home\"}>x</a>;",
        "const home = \"/home\"; export const C = () => <a href={home}>x</a>;",
        "export const C = (p) => <a href={p.on() ? \"/a\" : \"/b\"} />;",
        "export const C = (p) => <a href={p.on() ? (p.x() ? \"/a\" : \"/c\") : \"/b\"} />;",
        "export const C = (p) => <a href={`/user/${p.id}`} />;",
        "export const C = (p) => <a href={`https://solidjs.com/${p.id}`} />;",
        "export const C = (p) => <a href={\"#\" + p.id} />;",
        "export const C = (p) => <a href={\"?q=\" + p.q() + \"&x\"} />;",
        "export const C = (p) => <a href={\"mailto:\" + p.mail} />;",
        "export const C = (p) => <a href={\" /\" + p.id} />;",
        "export const C = (p) => <img src={p.on() && \"/a.png\"} />;",
        // An HTML `<img>`'s `src` never runs a `javascript:` URL (lane B part 14, Chromium:
        // `solid_equiv`'s `image_source_url`).
        "export const C = (p) => <img src={p.src} />;",
        "export const C = (p) => <img attr:src={p.src} />;",
        "export const C = (p) => <img SRC={p.src} alt={p.alt} />;",
        "export const C = () => <a href={undefined} />;",
        "export const C = () => <a href={null} />;",
        "export const C = () => <a href={1} />;",
        "export const C = () => <a href />;",
        "export const C = (p) => <Link href={p.url} />;",
        "export const C = (p) => <A href={p.url} />;",
        "export const C = (p) => <a on:href={p.url} />;",
        "export const C = (p) => <a data-href={p.url} title={p.t} />;",
        "export const C = (p) => <img alt={p.alt} />;",
        // A `const` or a `let` never written is its initializer wherever it is read.
        "const on = true; export const C = (p) => <iframe src={on ? \"/\" : p.u} />;",
        "const d = \"/\"; export const C = (p) => <iframe src={d || p.u} />;",
        "let d = \"/\"; export const C = (p) => <iframe src={d ?? p.u} />;",
        // An animation of another attribute, or of `href` with values the module tells.
        "export const C = (p) => <svg><rect><animate attributeName=\"x\" values={p.v} /></rect></svg>;",
        "export const C = () => <svg><a><set attributeName=\"href\" to={\"/next\"} /></a></svg>;",
        "export const C = () => <svg><a><animate attributeName=\"href\" values=\"/a;/b\" /></a></svg>;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

/// Review of #307, note 1 (documented residuals): past the fold's budget an inert attribute's
/// text is not read, so a timer's name or a `javascript:` built there goes unseen, as a string
/// the module builds at run time outside JSX does. Pinned as the current behaviour: an inert
/// attribute's value runs nothing.
#[test]
fn an_inert_attribute_past_the_budget_is_not_read() {
    let long = long();
    let timer = format!("export const C = () => <div class={{\"setTim\" + \"eout\" + {long}}} />;");
    let script = format!(
        "export const C = () => <div class={{\"javas\" + \"cript:alert(1)\" + {long}}} />;"
    );
    assert!(
        find(&timer).intact(Timer),
        "Timer intact expected:\n{timer}"
    );
    assert!(!opaque(&script), "not opaque expected:\n{script}");
}

use Builtin::{Conversions, Error, ObjectProto};

/// Each twin keeps `group` intact (the module not opaque).
fn twins(group: Builtin, sources: &[&str]) {
    let failures: Vec<&str> = sources
        .iter()
        .copied()
        .filter(|source| !find(source).intact(group))
        .collect();
    assert!(
        failures.is_empty(),
        "{group:?} intact expected:\n{}",
        failures.join("\n\n")
    );
}

/// M11: the conversions (`String`, `Number`, `Boolean`, `BigInt`, `JSON.stringify`): replaced,
/// defined, written through an alias or reached by reflection, not intact; their calls, reads
/// and a conversion method written (`conversions_written`, another question) leave it intact.
#[test]
fn the_conversions_group() {
    check(
        &[
            // Replaced by assignment, deleted, shadowed.
            ("String = (x) => ({});", Intact(Conversions)),
            ("Number ||= f;", Intact(Conversions)),
            ("delete BigInt;", Intact(Conversions)),
            (
                "const Boolean = (x) => x; export const b = Boolean(1);",
                Intact(Conversions),
            ),
            (
                "import { JSON } from \"./json\"; JSON.stringify(1);",
                Intact(Conversions),
            ),
            ("JSON.stringify = () => ({});", Intact(Conversions)),
            ("JSON[\"stringify\"] = f;", Intact(Conversions)),
            ("const k = \"stringify\"; JSON[k] = f;", Intact(Conversions)),
            // defineProperty and the other key writers.
            (
                "Object.defineProperty(JSON, \"stringify\", { value: f });",
                Intact(Conversions),
            ),
            (
                "Object.assign(JSON, { stringify: f });",
                Intact(Conversions),
            ),
            ("Reflect.set(JSON, \"stringify\", f);", Intact(Conversions)),
            // An alias written: by the member's name, on any receiver.
            ("const j = JSON; j.stringify = f;", Intact(Conversions)),
            (
                "import g from \"global\"; g.String = f;",
                Intact(Conversions),
            ),
            (
                "export function f(o) { o.Number = () => ({}); }",
                Intact(Conversions),
            ),
            // A patch an unseen copier may apply.
            (
                "import { extend } from \"x\"; extend(JSON, { stringify: f });",
                Intact(Conversions),
            ),
            (
                "import { extend } from \"x\"; extend(g, { BigInt });",
                Intact(Conversions),
            ),
            // Reflection and the global object.
            ("Reflect.get(Object, \"prototype\");", Intact(Conversions)),
            (
                "const { assign } = Object; assign(JSON, p);",
                Intact(Conversions),
            ),
            ("globalThis.String = f;", Opaque),
            ("eval(\"String = f\");", Opaque),
            ("j[k] = f;", Every),
        ],
        find,
    );
    twins(
        Conversions,
        &[
            "export const s = (n) => String(n) + Number(\"1\") + Boolean(n) + BigInt(1);",
            "export const j = (v) => JSON.stringify(v, null, 2) + JSON.parse(\"1\");",
            "const S = String; export const s = S(1); const n = Number.isFinite(1);",
            "const o = { toString() { return \"x\"; }, label: String(1) };",
            "export const t = (x) => x.toString() + x.valueOf();",
            "export const s = new String(1); const n = Number.MAX_SAFE_INTEGER;",
            "const merged = Object.assign({}, { label: String(1) });",
            "if (typeof JSON !== \"undefined\") { JSON.stringify(1); }",
        ],
    );
    // A conversion method written is the other question, not the group.
    let written = find("export const o = {}; o.toString = () => \"x\"; String(o);");
    assert!(written.intact(Conversions) && written.conversions_written());
}

/// M11: `Object.prototype` (`standard_prototypes`' replacement): a key written on it by any
/// visible route, or one of its own methods written on any receiver, not intact; a local
/// class's or function's prototype, a fresh literal's and reads leave it intact.
#[test]
fn the_object_prototype_group() {
    check(
        &[
            // Replaced by assignment: a key gained or changed.
            ("Object.prototype.keyed = true;", Intact(ObjectProto)),
            ("Object.prototype[\"keyed\"] = true;", Intact(ObjectProto)),
            ("({}).__proto__.keyed = true;", Intact(ObjectProto)),
            (
                "Object.getPrototypeOf({}).keyed = true;",
                Intact(ObjectProto),
            ),
            ("Reflect.getPrototypeOf({}).keyed = 1;", Intact(ObjectProto)),
            (
                "delete Object.prototype.hasOwnProperty;",
                Intact(ObjectProto),
            ),
            // defineProperty and the other key writers.
            (
                "Object.defineProperty(Object.prototype, \"keyed\", { value: 1 });",
                Intact(ObjectProto),
            ),
            (
                "Object.defineProperty(p, \"keyed\", { value: 1 });",
                Intact(ObjectProto),
            ),
            (
                "Object.assign(Object.prototype, { keyed: true });",
                Intact(ObjectProto),
            ),
            (
                "Object.setPrototypeOf(o, { keyed: true });",
                Intact(ObjectProto),
            ),
            ("o.__defineGetter__(\"keyed\", f);", Intact(ObjectProto)),
            (
                "Object.prototype.__defineGetter__(\"keyed\", f);",
                Intact(ObjectProto),
            ),
            // An alias written.
            (
                "const P = Object.prototype; P.keyed = true;",
                Intact(ObjectProto),
            ),
            (
                "const { prototype } = Object; prototype.keyed = 1;",
                Intact(ObjectProto),
            ),
            (
                "import p from \"./p\"; p.hasOwnProperty = () => true;",
                Intact(ObjectProto),
            ),
            (
                "export function f(o) { o.toString = () => \"x\"; }",
                Intact(ObjectProto),
            ),
            (
                "export function f(o) { o.valueOf = () => 1; }",
                Intact(ObjectProto),
            ),
            ("o.propertyIsEnumerable ??= f;", Intact(ObjectProto)),
            // Reflection.
            (
                "Reflect.get(Object, \"prototype\").keyed = 1;",
                Intact(ObjectProto),
            ),
            (
                "const k = \"proto\" + \"type\"; Object[k].keyed = 1;",
                Intact(ObjectProto),
            ),
            (
                "Reflect.get(Object, \"proto\" + \"type\").keyed = 1;",
                Intact(ObjectProto),
            ),
            (
                "x.__lookupGetter__(\"__proto__\").call({}).keyed = 1;",
                Intact(ObjectProto),
            ),
            (
                "const A = Object; A.prototype.keyed = 1;",
                Intact(ObjectProto),
            ),
            // A string an unseen evaluator may run (`standard_prototypes`' text search saw it).
            (
                "import vm from \"vm\"; vm.runInThisContext(\"Object.prototype.keyed = 1\");",
                Intact(ObjectProto),
            ),
            (
                "import { run } from \"./run\"; run(`Object.setPrototypeOf(o, p)`);",
                Intact(ObjectProto),
            ),
            // `window.Object` is the statics reached (W1 keeps it): every group.
            ("window.Object.prototype.keyed = 1;", Every),
            ("({}).constructor.prototype.keyed = 1;", Opaque),
            ("o[k] = 1;", Every),
        ],
        find,
    );
    twins(
        ObjectProto,
        &[
            "export const o = { keyed: true, label: \"x\" }; o.keyed = false;",
            "class A { constructor() { this.x = 1; } toString() { return \"a\"; } }",
            "function F() {} F.prototype.keyed = true; export const f = new F();",
            "export const t = (x) => x.toString() + x.hasOwnProperty(\"a\");",
            "const merged = Object.assign({}, a); Object.defineProperty({}, \"x\", { value: 1 });",
            "const o = Object.create(null); export const keys = Object.keys({ a: 1 });",
            "// Object.prototype is left alone.\nexport const n = 1;",
            "export const prototypeName = \"P\";",
            "export const fresh = { __proto__: null, a: 1 };",
        ],
    );
}

/// M11: the error constructors and `Error.prototype`: replaced, defined, written through an
/// alias or reached by reflection, not intact; throwing, constructing, subclassing and
/// reading them leave it intact.
#[test]
fn the_error_group() {
    check(
        &[
            // Replaced by assignment, deleted, shadowed.
            ("Error = class {};", Intact(Error)),
            ("TypeError = f;", Intact(Error)),
            ("delete RangeError;", Intact(Error)),
            (
                "class Error {} export const e = new Error();",
                Intact(Error),
            ),
            ("Error.captureStackTrace = f;", Intact(Error)),
            ("Error.stackTraceLimit = 0;", Intact(Error)),
            ("Error.prototype.name = \"x\";", Intact(Error)),
            ("TypeError.prototype.toString = f;", Intact(Error)),
            // defineProperty and the other key writers.
            (
                "Object.defineProperty(Error.prototype, \"message\", { get: f });",
                Intact(Error),
            ),
            (
                "Object.defineProperty(Error, \"captureStackTrace\", { value: f });",
                Intact(Error),
            ),
            (
                "Reflect.setPrototypeOf(TypeError.prototype, null);",
                Intact(Error),
            ),
            // An alias written.
            ("const E = Error; E.captureStackTrace = f;", Intact(Error)),
            ("const P = Error.prototype; P.name = \"x\";", Intact(Error)),
            ("import g from \"global\"; g.TypeError = f;", Intact(Error)),
            (
                "import { extend } from \"x\"; extend(g, { Error: f });",
                Intact(Error),
            ),
            // Reflection.
            (
                "Reflect.get(Error, \"prototype\").name = \"x\";",
                Intact(Error),
            ),
            (
                "Object.getPrototypeOf(new Error()).name = \"x\";",
                Intact(Error),
            ),
            ("new Error().__proto__.name = \"x\";", Intact(Error)),
            ("Error.prepareStackTrace = f;", Opaque),
        ],
        find,
    );
    twins(
        Error,
        &[
            "export function f(x) { if (!x) throw new TypeError(\"x: \" + x); return Error(\"y\"); }",
            "export class NotFound extends Error { constructor(m) { super(m); this.name = \"NotFound\"; } }",
            "try { f(); } catch (e) { e.message = \"wrapped: \" + e.message; throw e; }",
            "export const isError = (e) => e instanceof Error && e.name === \"TypeError\";",
            "export const e = new AggregateError([], \"m\", { cause: 1 }); const s = e.stack;",
            "if (Error.captureStackTrace) Error.captureStackTrace(e, f);",
        ],
    );
}

/// M11 review: an observer imported under another name is named (route 7), as the `Observer`
/// text search `update_reach` used before W8 read it; an unrelated import stays intact.
#[test]
fn an_observer_imported_under_another_name() {
    check(
        &[
            (
                "import { createMutationObserver as watch } from \"@solid-primitives/mutation-observer\"; watch(x, f);",
                Intact(Dom),
            ),
            (
                "import { customElements as ce } from \"./dom\"; ce.get(\"x-a\");",
                Intact(Dom),
            ),
        ],
        find,
    );
    twins(
        Dom,
        &["import { observe as watch } from \"./observe\"; watch(x, f);"],
    );
}

/// M11 review: `text`, `textContent` and `innerText` as JSX attributes are a script's text only
/// on an element (a lowercase tag, or one given a `component` attribute) or on a component given
/// any spread (an alias of `Dynamic` whose `component` may come from it); a component's prop
/// otherwise is a key of its props object.
#[test]
fn a_text_attribute_is_code_only_on_an_element() {
    for source in [
        "export const App = () => <Label text=\"a\" />;",
        "export const App = (p) => <Label text={p.c} textContent={p.c} innerText=\"x\" />;",
        "export const App = (p) => <ui.Label text={p.c} />;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    for source in [
        "export const App = (p) => <Dynamic component=\"script\" text={p.c} />;",
        "export const App = (p) => <Dynamic component={p.tag} text={p.c} />;",
        "export const App = (p) => <D {...p} text={p.c} />;",
        "export const App = (p) => <D text={p.c} {...p.rest} />;",
        "const D = Dynamic; export const App = (p) => <D component={p.tag} text={p.c} />;",
        "export const App = (p) => <script text={p.c} />;",
        "export const App = (p) => <div textContent={p.c} />;",
        "export const App = (p) => <x-el innerText={p.c} />;",
    ] {
        assert!(opaque(source), "opaque expected:\n{source}");
    }
}

/// M11 review: the errors' members as object keys, a patch an unseen copier may apply.
#[test]
fn an_error_member_as_a_key() {
    check(
        &[
            (
                "import { extend } from \"x\"; extend(Error, { captureStackTrace: f });",
                Intact(Error),
            ),
            (
                "import { extend } from \"x\"; extend(Error, { stackTraceLimit: 0 });",
                Intact(Error),
            ),
        ],
        find,
    );
}

/// #328: a key the module cannot tell may be `constructor`, `defaultView` or a canceller, on any
/// receiver: a computed read, a pattern's computed key, `Reflect.get`, an enumerator; an `Attr`
/// reached (its `value` is the attribute's); a member `open` given a URL the module does not
/// tell. Each with a twin a token apart that stays intact.
#[test]
fn keys_the_module_cannot_tell() {
    check(
        &[
            // The issue's five.
            (
                "(() => {})[\"constr\" + \"uctor\"](\"clearTimeout(i)\")();",
                Opaque,
            ),
            (
                "document[\"default\" + \"View\"][\"clear\" + \"Timeout\"](i);",
                Opaque,
            ),
            (
                "const { [[\"default\", \"View\"].join(\"\")]: w } = document;",
                Opaque,
            ),
            ("Reflect.get(document, \"default\" + \"View\");", Opaque),
            (
                "Object.values(document)[0].assign(\"javasc\" + \"ript:x\");",
                Opaque,
            ),
            // A computed read, any receiver, any position.
            ("const f = w[k];", Opaque),
            (
                "const f = (() => {})[[\"constr\", \"uctor\"].join(\"\")];",
                Opaque,
            ),
            ("const f = ({})[k];", Opaque),
            ("const f = w?.[k];", Opaque),
            ("const f = (w as any)[k as \"a\" | \"b\"];", Opaque),
            ("export const get = (o, k) => o[k];", Opaque),
            ("const f = w[k()];", Opaque),
            ("for (const k in w) g(w[k]);", Opaque),
            ("const v = (document[k] ||= 0);", Opaque),
            ("const v = (document[k] ??= 0);", Opaque),
            ("const v = w[`${k}`];", Opaque),
            ("const v = w[\"a\" + k];", Opaque),
            ("const v = w[c ? \"a\" : k];", Opaque),
            // Not a binding only ever holding a number.
            ("let i = 0; i = s; g(w[i]);", Opaque),
            ("let i = 0; i += s; g(w[i]);", Opaque),
            ("let i = 0; i ||= s; g(w[i]);", Opaque),
            ("let i = 0; [i] = s; g(w[i]);", Opaque),
            ("let i = 0; ({ i } = s); g(w[i]);", Opaque),
            ("let i = 0; for (i of s) g(w[i]);", Opaque),
            ("let i = 0; (i as any) = s; g(w[i]);", Opaque),
            ("var i = 0; var i = s; g(w[i]);", Opaque),
            ("let i; i = 1; g(w[i]);", Opaque),
            ("const j = s; const i = j; g(w[i]);", Opaque),
            ("import { k } from \"./k\"; g(w[k]);", Opaque),
            ("const i = 0; function i2() {} g(w[i2]);", Opaque),
            // A pattern's computed key.
            ("const { [k]: f } = w;", Opaque),
            ("let f; ({ [k]: f } = w);", Opaque),
            ("const g = ({ [k]: f }) => f;", Opaque),
            (
                "const k = [\"clear\", \"Time\" + \"out\"].join(\"\");\nfunction g() { return this; }\nconst { [k]: c } = g();\nfor (let i = 0; i < 99; i++) c(i);",
                Opaque,
            ),
            // A spelled or folded key is its name.
            ("const { [\"default\" + \"View\"]: w } = document;", Opaque),
            ("const t = w[\"clear\" + \"Timeout\"];", Intact(Timer)),
            ("const c = x[(\"constructor\")];", Opaque),
            ("const c = x[`constr${\"uctor\"}`];", Opaque),
            // Reflection and the enumerators.
            ("Reflect.get(o, k);", Opaque),
            ("Reflect.get(o);", Opaque),
            ("Reflect.get(o, ...ks);", Opaque),
            ("Object.getOwnPropertyDescriptor(document, k);", Opaque),
            (
                "Object.getOwnPropertyDescriptor(document, \"default\" + \"View\").get;",
                Opaque,
            ),
            ("const g = Reflect.get;", Opaque),
            ("const v = Object.values;", Opaque),
            ("Object.entries(w);", Opaque),
            ("Object.values(props);", Opaque),
            ("Object.getOwnPropertyDescriptors(w);", Opaque),
            ("Object.values({ ...w });", Opaque),
            ("Object.values([...w]);", Opaque),
            ("const o = { a: 1 }; Object.values(o);", Opaque),
            // A symbol key where `Symbol` may not be the built-in.
            (
                "Symbol.for = () => \"constructor\"; g(w[Symbol.for(\"a\")]);",
                Opaque,
            ),
            ("const S = Symbol; g(w[Symbol.iterator]);", Opaque),
            // Not a well-known symbol: a function, whose `toString` the module may write.
            (
                "Symbol.for.toString = () => \"constructor\"; (() => {})[Symbol.for](\"x\")();",
                Opaque,
            ),
            // An accessor looked up by a name the module does not tell, or a setter by any.
            ("document.__lookupGetter__(k).call(document);", Opaque),
            ("el.__lookupSetter__(k).call(el, s);", Opaque),
            ("el.__lookupSetter__(\"innerHTML\").call(el, s);", Opaque),
            ("el.__lookupGetter__(\"inner\" + \"HTML\");", Opaque),
            (
                "const Symbol = { iterator: \"constructor\" }; g(w[Symbol.iterator]);",
                Opaque,
            ),
            ("globalThis.Symbol = 0;", Opaque),
            ("o.Symbol = 0; g(w[Symbol.iterator]);", Opaque),
            // An `Attr` reached, `toggleAttribute`, `nodeValue`, a member `open` (#274's review).
            (
                "b.toggleAttribute(\"onclick\"); b.getAttributeNode(\"onclick\").value = s; b.click();",
                Opaque,
            ),
            ("b.attributes[0].nodeValue = s;", Opaque),
            ("for (const a of b.attributes) a.value = s;", Opaque),
            ("b.getAttributeNodeNS(null, \"onclick\").value = s;", Opaque),
            ("b.setAttributeNode(a);", Opaque),
            (
                "document.evaluate(\"//@onclick\", document).iterateNext().value = s;",
                Opaque,
            ),
            ("t.nodeValue = s;", Opaque),
            ("b.toggleAttribute(\"onclick\");", Opaque),
            ("b.toggleAttribute(\"ONCLICK\", true);", Opaque),
            ("b.toggleAttribute(name);", Opaque),
            ("a.toggleAttribute(\"href\");", Opaque),
            ("f.toggleAttribute(\"srcdoc\");", Opaque),
            (
                "const t = b.toggleAttribute; t.call(b, \"onclick\");",
                Opaque,
            ),
            ("const { toggleAttribute: t } = b;", Opaque),
            ("document.open(u, \"_self\", \"\");", Opaque),
            (
                "document.open(\"javasc\" + \"ript:x\", \"_self\", \"\");",
                Opaque,
            ),
            ("d.open(u);", Opaque),
            ("xhr.open(...args);", Opaque),
        ],
        find,
    );
    for source in [
        // A key that names nothing.
        "const f = w[0]; const g = w[-1]; const h = w[1n]; const b = w[true]; const n = w[null];",
        "for (let i = 0; i < 9; i++) w[i + 1]; const n = 4; w[a.length - 1]; w[n * 2]; w[s % 3];",
        "const f = w[+s]; const g = w[!s]; const h = w[typeof s]; const v = w[void 0];",
        "const f = w[a < b]; const g = w[k in o]; const h = w[n | 0]; const u = w[undefined];",
        "const f = w[c ? 1 : 2]; const g = w[a && 1]; const h = w[(s, 0)];",
        "for (let i = 0; i < n; i++) w[i];",
        "let i = 0; i += 2; i -= s; i *= s; i ||= 1; i = j + 1; w[i]; let j = 0; j++;",
        "const n = 3; w[n]; const k = \"count\"; w[k]; w[\"na\" + \"me\"]; w[`id`];",
        "const it = w[Symbol.iterator]; const s = w[Symbol(\"a\")]; const f = w[Symbol.for(\"a\")];",
        "const { [0]: a, [Symbol.iterator]: it } = w;",
        // A write is route 5's (a fresh literal's key leaves the built-ins); a key deleted
        // puts nothing (a key put is a patch: #333, `a_patch_key_the_module_cannot_tell`).
        "const p = {}; delete p[k];",
        "const o = {}; let i = 0; o[i] += 1; o[i]++; for (let j = 0; j < n; j++) o[j] = v;",
        // A spelled reflection, an enumerator of a literal.
        "Reflect.get(o, \"count\"); Object.getOwnPropertyDescriptor(o, \"a\");",
        "Object.values({ a: 1 }); Object.entries([1, 2]); Object.keys(w);",
        // A `Symbol` called or read through `.name`.
        "const s = Symbol(\"x\"); const t = Symbol.for(\"y\"); typeof Symbol;",
        // Attributes and `open` the module tells.
        "b.toggleAttribute(\"hidden\"); b.toggleAttribute(\"disabled\", on);",
        "xhr.open(\"GET\", url); xhr.open(\"POST\", url, true); document.open(); const o = d.open;",
        "w.open(\"/help\", \"_blank\"); w.open(`/user/${id}`);",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}

/// M14-P2: the `Proxy` group (`merge` and `omit` build their views with the global `Proxy`):
/// written as a global, shadowed by any binding, a member so named written on any receiver,
/// defined by a subclass; a construction, `Proxy.revocable` and `typeof` leave it intact.
#[test]
fn the_proxy_group() {
    check(
        &[
            ("Proxy = class {};", Intact(Builtin::Proxy)),
            ("function Proxy() {}", Intact(Builtin::Proxy)),
            ("export const f = (Proxy) => Proxy;", Intact(Builtin::Proxy)),
            ("import { Proxy } from \"./p\";", Intact(Builtin::Proxy)),
            (
                "export function f(g) { g.Proxy = class {}; }",
                Intact(Builtin::Proxy),
            ),
            (
                "export function f(g) { [g.Proxy] = [0]; }",
                Intact(Builtin::Proxy),
            ),
            (
                "class P extends Object { Proxy() {} }",
                Intact(Builtin::Proxy),
            ),
            ("Object.assign(g, { Proxy: 0 });", Intact(Builtin::Proxy)),
            ("globalThis.Proxy = 0;", Opaque),
        ],
        find,
    );
    let found =
        find("const p = new Proxy({}, {}); const r = Proxy.revocable({}, {}); typeof Proxy;");
    assert!(!found.opaque() && Builtin::ALL.iter().all(|&group| found.intact(group)));
}

/// The `StoreRead` group (what Solid 2.0.4's development build runs, besides the other groups,
/// in a store proxy's `get` trap on an untracked read): `Map`, `WeakRef` written or shadowed, a
/// member `copies`, `running` (the copies' shared record), `deref` or `getFunctionName` written on
/// any receiver or defined by a subclass; using them leaves it intact.
#[test]
fn the_store_read_group() {
    let group = Intact(Builtin::StoreRead);
    check(
        &[
            ("Map = class {};", group),
            ("function WeakRef() {}", group),
            ("export const f = (Map) => Map;", group),
            ("export function f(s) { s.copies = 2; }", group),
            ("export function f(s) { s.running = {}; }", group),
            ("export function f(r) { delete r.deref; }", group),
            ("export function f(c) { c.getFunctionName = null; }", group),
            ("Object.assign(Solid$$copies, { running: 1 });", group),
            ("class R extends WeakRef { deref() {} }", group),
            ("globalThis.Map = 0;", Opaque),
        ],
        find,
    );
    let found = find(
        "const m = new Map(); m.get(1); const r = new WeakRef({}); r.deref(); const n = Solid$$copies.running;",
    );
    assert!(!found.opaque() && Builtin::ALL.iter().all(|&group| found.intact(group)));
}

/// The `Diagnostics` group (what Solid 2.0.4's development build runs to warn of a store write
/// outside its setter): `console`, `WeakMap`, `Set`, `RegExp` written or shadowed, a member
/// `warn`, `get`, `set`, `has`, `add`, `next`, `test`, `exec` or `toLowerCase` written on any
/// receiver or defined by a subclass; calling or constructing them leaves it intact.
#[test]
fn the_diagnostics_group() {
    let group = Intact(Builtin::Diagnostics);
    check(
        &[
            ("console = {};", group),
            ("console.warn = () => {};", group),
            ("export function f(c) { c.warn = null; }", group),
            ("function Set() {}", group),
            ("export const f = (WeakMap) => WeakMap;", group),
            ("import { RegExp } from \"./r\";", group),
            ("WeakMap = class {};", group),
            ("export function f(m) { m.set = null; }", group),
            ("export function f(m) { m.get = null; }", group),
            ("export function f(m) { m.has = null; }", group),
            ("export function f(m) { m.add = null; }", group),
            ("export function f(i) { i.next = null; }", group),
            ("export function f(r) { r.test = null; }", group),
            ("export function f(r) { delete r.exec; }", group),
            ("export function f(s) { s.toLowerCase = null; }", group),
            ("class M extends Map { set() {} }", group),
            ("globalThis.console = 0;", Opaque),
        ],
        find,
    );
    let found = find(
        "const m = new WeakMap(); const s = new Set([1]); s.add(2); m.set({}, 1); console.warn(\"x\"); /a/.test(\"a\"); \"A\".toLowerCase(); for (const v of s) m.get(v);",
    );
    assert!(!found.opaque() && Builtin::ALL.iter().all(|&group| found.intact(group)));
}

/// Every group intact and the module not opaque, for each source.
fn intact_twins(sources: &[&str]) {
    let failures: Vec<&str> = sources
        .iter()
        .copied()
        .filter(|source| !all_intact(source))
        .collect();
    assert!(
        failures.is_empty(),
        "every group intact expected:\n{}",
        failures.join("\n\n")
    );
}

/// #341: four routes to the global object F4 answered intact (design-f4-window-css §6), and
/// two found on the way (a `delete` through an optional chain, a callee named by a folded key).
/// Each with twins a token apart that stay intact.
#[test]
fn pre_existing_routes_to_the_global_object() {
    check(
        &[
            // G1: a timer calls its callback with the global object as `this`.
            (
                "export function f() { setTimeout(function () { this.Promise.resolve = () => 0; }, 0); }",
                Opaque,
            ),
            ("setInterval(function () { const w = this; }, 9);", Opaque),
            ("g.setTimeout(function () { this.x; });", Opaque),
            ("function tick() { this.x; }\nsetTimeout(tick);", Opaque),
            (
                "const tick = function () { return () => this.x; };\nsetTimeout(tick, 1);",
                Opaque,
            ),
            ("setTimeout(async function* () { yield this; });", Opaque),
            ("setTimeout(function () { class A { x = this; } });", Opaque),
            // G2: the current event, and Firefox's aliases of the window.
            (
                "export function f() { return event.currentTarget; }",
                Opaque,
            ),
            ("content.Promise.resolve = () => 0;", Opaque),
            ("const w = _content;", Opaque),
            // G3: a member of a member named `Promise` or `Symbol`, on any receiver.
            (
                "export function f(g) { g.Promise.resolve = () => 0; }",
                Intact(Timer),
            ),
            (
                "export function f(g) { const P = g.Promise; P.resolve = f; }",
                Intact(Timer),
            ),
            (
                "export function f(g) { const P = g?.Promise; }",
                Intact(Timer),
            ),
            ("g[\"Promise\"].resolve = 1;", Intact(Timer)),
            ("g[\"Pro\" + \"mise\"].all = 1;", Intact(Timer)),
            (
                "export function f(g) { g.Symbol.for = f; }",
                Intact(Builtin::Symbol),
            ),
            ("const S = g.Symbol; S.for = f;", Intact(Builtin::Symbol)),
            // G4: an ambient binding is the global.
            // (W1 then reads `window.Promise` as the global `Promise`: Timer's.)
            (
                "declare const window: any;\nwindow.Promise.resolve = () => 0;",
                Intact(Timer),
            ),
            (
                "declare const window: any;\nexport const w = () => window;",
                Opaque,
            ),
            ("declare var self: any;\nconst w = self;", Opaque),
            // Found on the way: `delete` through an optional chain; a callee's folded name.
            ("delete g?.then;", Intact(Timer)),
            ("delete (g as any)?.addEventListener;", Intact(Listener)),
            ("g[\"set\" + \"Timeout\"](\"tick()\");", Opaque),
            ("g[`set${\"Interval\"}`](s, 9);", Opaque),
        ],
        find,
    );
    intact_twins(&[
        // G1: an arrow's `this` is its function's; a nested function's own; other timers.
        "setTimeout(() => this, 0);",
        "setTimeout(function () { function g() { this.x; } }, 0);",
        "setTimeout(function () { const o = { m() { return this; } }; }, 0);",
        "function tick() {}\nsetTimeout(tick);\nclass A { m() { this.x; } }",
        "const tick = () => {};\nsetTimeout(tick);\nfunction other() { this.x; }",
        "requestAnimationFrame(function () { this.x; });",
        "queueMicrotask(function () { this.x; });",
        "el.addEventListener(\"click\", function () { this.x; });",
        // G2: a binding named so.
        "export function f(event) { return event.currentTarget; }",
        "export function f() { const content = 1; return content; }",
        // G3: read, called, constructed, `instanceof`.
        "export function f(g) { return g.Promise.resolve(1); }",
        "export function f(g) { return new g.Promise((r) => r(1)); }",
        "export function f(g, x) { return x instanceof g.Promise; }",
        "export function f(g) { return g.Promise(); }",
        "export function f(g) { return [g.Symbol.iterator, g.Symbol(\"x\")]; }",
        "export function f(g) { g.promise.resolve = 1; g.Promises.x = 1; }",
        // G4: a binding with a declaration that is not ambient.
        "declare var w: any;\nvar w = {};\nw.x;",
        "declare function f(): void;\nfunction f() {}\nf();",
        "function f() {}\nsetTimeout(f);",
        // The twins of the found ones.
        "delete g?.x;",
        "g[\"set\" + \"Timeout\"](() => {});",
    ]);
    // G4 for the DOM globals: an ambient `document` written is the global written.
    assert!(!find("declare let document: any;\ndocument = d;").dom_global_intact("document"));
    assert!(find("let document: any;\ndocument = d;").dom_global_intact("document"));
}

/// #333: a patch's computed key the module cannot tell (an object literal's, a class member's,
/// a fresh literal's written member) may be any of route 4's names; a key it folds to is that
/// name. A written member's folded name keeps its read checks (`innerHTML`, `href`).
#[test]
fn a_patch_key_the_module_cannot_tell() {
    check(
        &[
            ("export const p = { [k]: f };", Intact(Timer)),
            ("export const p = { [k]: f };", Intact(Listener)),
            ("export const p = { [k]: f };", Intact(Builtin::Conversions)),
            ("export const p = { [k]: f };", Intact(Builtin::Error)),
            ("class A { static [k] = f; }", Intact(Timer)),
            ("class A { [k]() {} }", Intact(Listener)),
            ("const o = { get [k]() { return f; } };", Intact(Timer)),
            ("const o = { [g()]: f };", Intact(Timer)),
            ("const o = { [`on${e}`]: f };", Intact(Timer)),
            ("const o = { [\"set\" + \"Timeout\"]: f };", Intact(Timer)),
            (
                "const o = { [`add${\"EventListener\"}`]: f };",
                Intact(Listener),
            ),
            ("let i = 0; i = s; const o = { [i]: f };", Intact(Timer)),
            ("const j = s; const o = { [j]: f };", Intact(Timer)),
            (
                "const S = Symbol;\nconst o = { [Symbol.iterator]: f };",
                Intact(Timer),
            ),
            ("const o = { [Symbol.for(\"x\")]: f };", Intact(Timer)),
            ("const o = {};\no[k] = f;", Intact(Timer)),
            ("const o = {};\no[k] = f;", Intact(Listener)),
            ("const a = [];\na[k] = f;", Intact(Timer)),
            (
                "const o = {};\no[\"set\" + \"Timeout\"] = f;",
                Intact(Timer),
            ),
            ("({})[k] = f;", Intact(Timer)),
            // A dictionary written by a parameter's key: a patch an unseen copier may put on
            // the global object (it was a control before #333).
            (
                "const cache = {}; export const put = (k, v) => { cache[k] = v; };",
                Intact(Timer),
            ),
            // The same write through a key writer or a definer on a fresh literal (review).
            (
                "const o = {}; Reflect.set(o, k, f); patch(o);",
                Intact(Timer),
            ),
            (
                "const o = {}; Object.defineProperty(o, k, { value: f });",
                Intact(Listener),
            ),
            (
                "const o = {}; Reflect.defineProperty(o, k, d);",
                Intact(Timer),
            ),
            ("const o = {}; o.__defineGetter__(k, f);", Intact(Timer)),
            (
                "const o = {}; Reflect.set(o, \"stringify\", f);",
                Intact(Builtin::Conversions),
            ),
            ("const o = {}; o[k] += 1;", Intact(Timer)),
            ("const o = {}; o[k]++;", Intact(Timer)),
            ("const o = {}; [o[k]] = f;", Intact(Timer)),
            // A folded written member keeps its name's checks.
            ("o[\"inner\" + \"HTML\"] = s;", Opaque),
            ("a[\"hr\" + \"ef\"] = u;", Opaque),
            ("a[`text${\"Content\"}`] = u;", Opaque),
            (
                "g[\"Pro\" + \"mise\"] = P;\nnew Promise((r) => setTimeout(r));",
                Opaque,
            ),
        ],
        find,
    );
    intact_twins(&[
        "const o = { [0]: f, [1 + 1]: g, [`data-${k}`]: v, [\"aria-\" + k]: w, [-1]: x };",
        "const o = { [Symbol.iterator]() {} };",
        "class A { [Symbol.iterator]() {} static [Symbol.hasInstance]() {} }",
        "for (let i = 0; i < n; i++) { const o = { [i]: f }; }",
        "const o = {};\nfor (let i = 0; i < n; i++) o[i] = f;\ndelete o[k];",
        "const o = {};\no[\"da\" + \"ta\"] = f;",
        "const o = { [\"a\" + \"b\"]: f, [`x-${k}`]: g };",
        "const o = { [typeof k]: f, [k === 1 ? 0 : 1]: g };",
        "const { [0]: first } = xs;",
        "const o = {}; Reflect.set(o, `data-${k}`, f); Object.defineProperty(o, 0, d);",
        "const o = {}; Reflect.deleteProperty(o, k); o.__defineGetter__(\"x\", f);",
    ]);
}

/// W1 (design-f4-window-css §1): a spelled read on the unshadowed global object is the bare
/// global it names. Its rows, and every UNSOUND variant of §7 (1 to 4) pinned: the bare-name
/// equivalence (`window.Promise.resolve = …` is Timer's), no alias or `defaultView` value, the
/// deny list, no write position (logical assignments too). Beyond the design: the name must be
/// an identifier (`window["0"]` and a named frame are child windows), and the accessor lookups
/// are denied (`window.__lookupGetter__("self")()` is the window).
#[test]
fn a_global_object_read_is_the_bare_global() {
    intact_twins(&[
        "export function f() { window.setTimeout(() => f(), 0); }",
        "const w = window.innerWidth;",
        "const m = window.matchMedia(q).matches;",
        "window.getComputedStyle(el);",
        "window.scrollTo(0, 0);",
        "globalThis.fetch(u);",
        "const d = (globalThis as any).SolidDevtools$$;",
        "const w = window?.innerWidth;",
        "const w = window[\"innerWidth\"];",
        "const w = window[\"inner\" + \"Width\"];",
        "const w = window!.innerWidth; const s = self.innerHeight; const g = global.process;",
        "const w = (window).innerWidth; const v = (window satisfies any).visualViewport;",
        "declare const window: any;\nconst w = window.innerWidth;",
        "const p = window.Promise.resolve(1).then(f);",
        "export const sleep = (ms) => new window.Promise((r) => window.setTimeout(r, ms));",
        "export const is = (x) => x instanceof window.Promise;",
        "const s = window.Symbol(\"x\"); const i = window.Symbol.iterator;",
        "const t = typeof window.x; const n = window.navigator.userAgent;",
        "const h = window.location.href; const p = window.location.pathname;",
        "window.requestAnimationFrame(step); window.queueMicrotask(() => {}); function step() {}",
        "const r = window.document.body.getBoundingClientRect();",
        "const c = window.Array.isArray(xs); const m = window.Math.max(1, 2);",
    ]);
    check(
        &[
            // Opaque: a timer held, or given a value that may be a string.
            (
                "export function f(cb) { window.setTimeout(cb, 0); }",
                Opaque,
            ),
            ("const t = window.setTimeout;", Opaque),
            ("const { setTimeout: s } = window;", Opaque),
            ("window.setTimeout(\"tick()\");", Opaque),
            ("window[\"set\" + \"Timeout\"](\"tick()\");", Opaque),
            // §7.1: the bare-name equivalence, not an allowlist alone.
            ("const P = window.Promise;", Intact(Timer)),
            ("window.Promise.resolve = f;", Intact(Timer)),
            ("const P = window.Promise; P.resolve = f;", Intact(Timer)),
            ("const P = window?.Promise; P.all = f;", Intact(Timer)),
            ("const P = (globalThis as any).Promise;", Intact(Timer)),
            ("window.clearTimeout(id);", Intact(Timer)),
            ("window.Symbol.for = f;", Intact(Builtin::Symbol)),
            (
                "const S = globalThis.Symbol; S.for = f;",
                Intact(Builtin::Symbol),
            ),
            ("window.Array.prototype.map = f;", Every),
            ("const A = window.Array; A.prototype.x = 1;", Every),
            ("const p = window.Array.prototype;", Every),
            ("window.Object.assign({}, {});", Every),
            (
                "window.Object.defineProperty(window.Array.prototype, \"map\", d);",
                Every,
            ),
            ("const r = window.Reflect;", Every),
            ("window.MutationObserver;", Intact(Dom)),
            ("class X extends window.HTMLElement {}", Intact(Dom)),
            ("window.customElements.define(\"x-a\", X);", Intact(Dom)),
            // §7.2: no alias, no `defaultView` value.
            (
                "const w = el.ownerDocument.defaultView ?? window; w.Promise.resolve = 1;",
                Opaque,
            ),
            ("const w = window; w.innerWidth;", Opaque),
            ("const w = window || self;", Opaque),
            // §7.3: the deny list, the routes, the listeners.
            ("window.valueOf();", Opaque),
            ("window.event.currentTarget;", Opaque),
            ("window.content;", Opaque),
            ("window._content;", Opaque),
            ("window.self.Array;", Opaque),
            ("window.window.x;", Opaque),
            ("globalThis.globalThis.x;", Opaque),
            ("window.top;", Opaque),
            ("window.parent.x;", Opaque),
            ("window.frames;", Opaque),
            ("window.opener;", Opaque),
            ("window.open(u);", Opaque),
            ("window.constructor;", Opaque),
            ("window.eval(s);", Opaque),
            ("window.Function(s);", Opaque),
            ("window.addEventListener(\"resize\", f);", Opaque),
            ("window.removeEventListener(\"resize\", f);", Opaque),
            ("window.dispatchEvent(e);", Opaque),
            (
                "window[\"add\" + \"EventListener\"](\"resize\", f);",
                Opaque,
            ),
            ("window.__lookupGetter__(\"self\")();", Opaque),
            ("window.__lookupSetter__(\"x\");", Opaque),
            ("window.__defineGetter__(\"x\", f);", Opaque),
            // The Observable API's listener (Chrome 135): its events' `currentTarget`.
            (
                "window.when(\"resize\").subscribe((e) => g(e.currentTarget));",
                Opaque,
            ),
            ("const w = self.when;", Opaque),
            ("when(\"message\");", Opaque),
            // Another window's member read is no global-object read (review: `top` is not one
            // of W1's objects).
            ("top.innerWidth;", Opaque),
            ("parent.Promise;", Opaque),
            ("frames.x;", Opaque),
            ("opener.x;", Opaque),
            // Not an identifier: a child window by index or by a frame's name.
            ("window[\"0\"].parent;", Opaque),
            ("window[0];", Opaque),
            ("window[\"my-frame\"];", Opaque),
            // §7.4: every write position, logical assignments included.
            ("window.x = 1;", Opaque),
            ("window.x ||= 1;", Opaque),
            ("window.x &&= 1;", Opaque),
            ("window.x ??= 1;", Opaque),
            ("window.x += 1;", Opaque),
            ("delete window.x;", Opaque),
            ("delete window?.x;", Opaque),
            ("window.x++;", Opaque),
            ("--window.x;", Opaque),
            ("[window.x] = a;", Opaque),
            ("[window.x = 1] = a;", Opaque),
            ("[...window.x] = a;", Opaque),
            ("({ a: window.x } = o);", Opaque),
            ("({ ...window.x } = o);", Opaque),
            ("for (window.x of xs);", Opaque),
            ("for (window.x in o);", Opaque),
            ("(window as any).x = 1;", Opaque),
            ("window.x! = 1;", Opaque),
            ("(window.x) = 1;", Opaque),
            ("window[\"x\"] = 1;", Opaque),
            // The global object as a value.
            ("export const w = () => window;", Opaque),
            ("g(window);", Opaque),
            ("Object.assign(window, {});", Opaque),
            ("const has = \"x\" in window;", Opaque),
            ("(0, window).x;", Opaque),
            ("const w = window as any;", Opaque),
            ("const { innerWidth } = window;", Opaque),
            // A navigation, code from a string, a key the module cannot tell.
            ("window.location = s;", Opaque),
            ("window.location.assign(u);", Opaque),
            ("window.location.href = u;", Opaque),
            ("const l = window.location;", Opaque),
            ("const l = window.document.location;", Opaque),
            ("window.document.write(s);", Opaque),
            ("window[k];", Opaque),
            // A timer's `this` (G1) through a member.
            ("window.setTimeout(function () { this.x; });", Opaque),
            // Shadowed: the module's own `window` is no global object (its members are
            // unseen values'); its `self` too.
            (
                "function f(self) { self.Promise.resolve = 1; }",
                Intact(Timer),
            ),
        ],
        find,
    );
}

/// R1: a computed key that is `?:`, `||`, `??` or `&&` over keys the module tells is each of
/// them, and each goes through the name routes (a read's, a pattern's, a reflective read's, a
/// call's by its callee's name, `Promise` and `Symbol` on any receiver). `||`'s and `??`'s left
/// is the value when truthy or not nullish: it must be told too.
#[test]
fn a_choice_of_told_keys() {
    for source in [
        "const v = w[c ? \"a\" : \"b\"];",
        "const v = w[c ? \"a\" : 0]; const u = w[c ? 1 : \"size\"];",
        "const k = \"count\"; const v = w[c ? k : \"size\"];",
        "const v = w[c ? \"a\" : d ? \"b\" : 1];",
        "const v = w[x && \"a\"]; const u = w[\"a\" || \"b\"]; const t = w[\"a\" ?? \"b\"];",
        "const { [c ? \"a\" : \"b\"]: v } = w;",
        "let v; ({ [c ? \"a\" : \"b\"]: v } = w);",
        "Reflect.get(o, c ? \"a\" : \"b\");",
        "const v = w[(c ? \"a\" : \"b\") as \"a\" | \"b\"];",
        "w[c ? \"push\" : \"pop\"](x);",
        // The receiver's question, as `p.a` is: a trap or a getter runs the module's own code.
        "const p = new Proxy(t, h); const v = p[c ? \"a\" : \"b\"];",
        // A patch's key so chosen (#333) is each name too.
        "const o = {}; o[c ? \"a\" : \"b\"] = f; const p = { [c ? \"a\" : 1]: f };",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    check(
        &[
            // `||` and `??` are not inert: their left is the value.
            ("const v = w[k || \"a\"];", Opaque),
            ("const v = w[k ?? \"a\"];", Opaque),
            ("const v = w[c ? \"a\" : k];", Opaque),
            ("const v = w[c ? k : \"a\"];", Opaque),
            ("const v = w[(c ? \"a\" : \"b\") + k];", Opaque),
            ("const { [k || \"a\"]: v } = w;", Opaque),
            ("Reflect.get(o, k ?? \"a\");", Opaque),
            // Each candidate is named.
            ("const v = w[c ? \"a\" : \"constructor\"];", Opaque),
            ("const v = w[c ? \"defaultView\" : \"a\"];", Opaque),
            ("const v = w[c ? \"a\" : \"constr\" + \"uctor\"];", Opaque),
            ("const { [c ? \"a\" : \"constructor\"]: F } = w;", Opaque),
            (
                "Reflect.get(document, c ? \"a\" : \"defaultView\");",
                Opaque,
            ),
            ("const v = w[c ? \"a\" : \"clearTimeout\"];", Intact(Timer)),
            ("const v = x[c ? \"a\" : \"__proto__\"];", Every),
            ("const v = Array[c ? \"a\" : \"prototype\"];", Every),
            ("const v = w[c ? \"a\" : \"Object\"];", Every),
            // A call by each name its callee may have.
            ("g[c ? \"setTimeout\" : \"x\"](\"code\");", Opaque),
            ("g[c ? \"x\" : \"setInterval\"](s);", Opaque),
            ("el[c ? \"setAttribute\" : \"x\"](\"onclick\", s);", Opaque),
            ("document[c ? \"createElement\" : \"x\"](t);", Opaque),
            ("d[c ? \"open\" : \"x\"](u);", Opaque),
            ("Reflect[c ? \"get\" : \"has\"](document, k);", Opaque),
            ("el.__lookupSetter__(c ? \"innerHTML\" : \"x\");", Opaque),
            ("el.__lookupGetter__(c ? \"a\" : k);", Opaque),
            (
                "const o = {}; o[c ? \"a\" : \"setTimeout\"] = f;",
                Intact(Timer),
            ),
            (
                "const p = { [c ? \"addEventListener\" : \"a\"]: f };",
                Intact(Listener),
            ),
            ("const p = { [k || \"a\"]: f };", Intact(Timer)),
            // `Promise` and `Symbol` on any receiver.
            ("g[c ? \"Promise\" : \"x\"].resolve = f;", Intact(Timer)),
            ("const P = g[c ? \"x\" : \"Promise\"];", Intact(Timer)),
            (
                "g[c ? \"Symbol\" : \"x\"].for = f;",
                Intact(Builtin::Symbol),
            ),
            // User code as a key: its conversion may give any name.
            (
                "const v = w[c ? \"a\" : { toString() { return \"constructor\"; } }];",
                Opaque,
            ),
            (
                "const v = w[c ? \"a\" : { [Symbol.toPrimitive]: () => \"constructor\" }];",
                Opaque,
            ),
            (
                "const o = { toString: () => \"constructor\" }; const v = w[c ? \"a\" : o];",
                Opaque,
            ),
            (
                "export function f() { return w[c ? \"a\" : arguments[0]]; }",
                Opaque,
            ),
            // W1 takes a single told name: a choice on the global object reaches it, so
            // GLOBAL_DENIED (`when` included) is never passed by.
            ("const v = window[c ? \"when\" : \"x\"];", Opaque),
            ("const v = window[c ? \"setTimeout\" : \"fetch\"];", Opaque),
        ],
        find,
    );
}

/// R5: a member `open` called on a module `const` object literal that owns it (a method, or
/// a function or arrow value), never written, never escaping, is the module's own function,
/// not `window.open`, whatever its URL. Each premise dropped stays opaque.
#[test]
fn an_open_the_literal_owns() {
    for source in [
        "const menu = { open(u) { return u; }, close() {} }; menu.open(url); menu.close();",
        "const menu = { open: (u) => u }; menu.open(url, \"_self\", \"\");",
        "const menu = { open: function (u) { return u; } }; export const go = () => menu[\"open\"](url);",
        "const menu = { open() {} }; menu?.open(url); (menu as any).open(...args);",
        "const menu = { open() {}, x: 1 }; const y = menu.x; menu.open(url);",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    check(
        &[
            // Not its own function.
            ("const menu = { open: lib.open }; menu.open(url);", Opaque),
            (
                "const menu = { get open() { return lib.open; } }; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { ...lib, open() {} }; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {}, ...lib }; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {}, [k]: lib.open }; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {}, open: lib.open }; menu.open(url);",
                Opaque,
            ),
            ("const menu = {}; menu.open(url);", Opaque),
            ("let menu = { open() {} }; menu.open(url);", Opaque),
            ("var menu = { open() {} }; menu.open(url);", Opaque),
            ("const menu = lib.menu; menu.open(url);", Opaque),
            (
                "const menu = { open() {} }; export function f(d) { d.open(url); }",
                Opaque,
            ),
            // Written.
            (
                "const menu = { open() {} }; menu.open = lib.open; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; menu[\"open\"] = lib.open; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; menu.open ||= lib.open; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; delete menu.open; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {}, set(w) { this.open = w.open; } }; menu.set(lib); menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {}, set(w) { this[k] = w.open; } }; menu.set(lib); menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {}, set(w) { Object.assign(this, w); } }; menu.set(lib); menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; Object.assign(menu, lib); menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; Object.defineProperty(menu, \"open\", d); menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; Object.setPrototypeOf(menu, p); menu.open(url);",
                Every,
            ),
            // Escaping: another module may write it.
            (
                "const menu = { open() {} }; export { menu }; menu.open(url);",
                Opaque,
            ),
            ("export const menu = { open() {} }; menu.open(url);", Opaque),
            (
                "const menu = { open() {} }; register(menu); menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; const m = menu; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; const { open } = menu; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; export const f = () => menu; menu.open(url);",
                Opaque,
            ),
            (
                "const menu = { open() {} }; const all = [menu]; menu.open(url);",
                Opaque,
            ),
            // The global object's `open` stays one.
            ("document.open(url, \"_self\", \"\");", Opaque),
            ("window.open(url);", Opaque),
        ],
        find,
    );
}

/// R2: a key a `Math` function or `Number(…)` returns is a number, which names no member,
/// where the module leaves the global `Math` and `Number` the built-ins: each way it may
/// replace one, or a member of `Math`, stays opaque.
#[test]
fn a_math_or_number_key() {
    for source in [
        "const v = w[Math.floor(Math.random() * w.length)];",
        "const v = w[Math.round(x)]; const u = w[Math.max(0, i - 1)]; const t = w[Math.trunc(y)];",
        "const v = w[Number(s)]; const u = w[Number(o[0]) + 1];",
        "const i = Math.min(n, 3); const v = w[i];",
        "let i = Math.ceil(x); i = Math.abs(i); const v = w[i];",
        "const { [Math.floor(x)]: v } = w;",
        "const v = w[c ? Math.floor(x) : \"a\"];",
        "const o = {}; o[Math.floor(x)] = f;",
        // A member of `Math` read, called, or under `typeof`.
        "const r = Math.round; const v = w[Math.floor(x)]; typeof Math;",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    check(
        &[
            // Not a `Math` function returning a number.
            ("const v = w[Math.f(x)];", Opaque),
            ("const v = w[Math[k](x)];", Opaque),
            ("const v = w[M.floor(x)];", Opaque),
            ("const v = w[parseInt(s)];", Opaque),
            ("const v = w[Number.parseInt(s)];", Opaque),
            // `Math` or `Number` not the built-in.
            (
                "const Math = { floor: () => \"constructor\" }; const v = w[Math.floor(x)];",
                Opaque,
            ),
            ("function f(Math) { return w[Math.floor(x)]; }", Opaque),
            (
                "Math = { floor: () => \"constructor\" }; const v = w[Math.floor(x)];",
                Opaque,
            ),
            ("delete Math; const v = w[Math.floor(x)];", Opaque),
            (
                "Math.floor = () => \"constructor\"; const v = w[Math.floor(x)];",
                Opaque,
            ),
            ("Math[\"floor\"] = f; const v = w[Math.floor(x)];", Opaque),
            ("Math.floor ||= f; const v = w[Math.floor(x)];", Opaque),
            ("delete Math.floor; const v = w[Math.floor(x)];", Opaque),
            ("globalThis.Math = m; const v = w[Math.floor(x)];", Opaque),
            ("window.Math = m; const v = w[Math.floor(x)];", Opaque),
            ("window.Math.floor = f; const v = w[Math.floor(x)];", Opaque),
            ("g.Math.floor = f; const v = w[Math.floor(x)];", Opaque),
            (
                "const M = Math; M.floor = f; const v = w[Math.floor(x)];",
                Opaque,
            ),
            (
                "const { floor } = Math; const v = w[Math.floor(x)];",
                Opaque,
            ),
            (
                "let { floor } = Math; floor = f; const v = w[Math.floor(x)];",
                Opaque,
            ),
            (
                "Object.assign(Math, p); const v = w[Math.floor(x)];",
                Opaque,
            ),
            (
                "Reflect.set(Math, \"floor\", f); const v = w[Math.floor(x)];",
                Opaque,
            ),
            (
                "Object.defineProperty(Math, \"floor\", d); const v = w[Math.floor(x)];",
                Opaque,
            ),
            (
                "assign(globalThis, { Math: m }); const v = w[Math.floor(x)];",
                Opaque,
            ),
            ("g[k] = m; const v = w[Math.floor(x)];", Opaque),
            (
                "const i = Math.floor(x); Math.floor = f; const v = w[i];",
                Opaque,
            ),
            ("Number = String; const v = w[Number(s)];", Opaque),
            (
                "globalThis.Number = String; const v = w[Number(s)];",
                Opaque,
            ),
            ("const Number = String; const v = w[Number(s)];", Opaque),
            (
                "const v = w[Number(s)]; const p = { Number: String };",
                Opaque,
            ),
            // A patch's key so given, `Math` replaced: any name.
            (
                "Math.floor = f; const o = {}; o[Math.floor(x)] = g;",
                Intact(Timer),
            ),
        ],
        find,
    );
}

/// R3: a computed read whose key the module cannot tell, whose value is only converted,
/// compared, tested or dropped, hands what it reads (the `Function` constructor, the global
/// object, a canceller) to nothing. R3b: a callback's result a real array's filtering method
/// tests is so used, where `Array.prototype` is intact. Every other use stays opaque.
#[test]
fn a_read_whose_value_is_only_tested() {
    for source in [
        "export const has = (o, k) => !!o[k];",
        "export const is = (o, k, v) => o[k] === v || o[k] == null;",
        "export function f(o, k) { if (o[k]) return 1; while (o[k] > 0) {} do {} while (o[k]); return 0; }",
        "export function f(o, k) { for (let i = 0; o[k] < i; o[k]) {} }",
        "export const t = (o, k) => typeof o[k] === \"function\";",
        "export const s = (o, k) => `${o[k]}`;",
        "export const n = (o, k) => o[k] + 1 - o[k] * 2;",
        "export const c = (o, k) => (o[k] ? \"a\" : \"b\");",
        "export function d(o, k) { o[k]; void o[k]; (0, o[k]); }",
        "export function w(o, k) { switch (o[k]) { case o[k]: break; } }",
        "export const h = (o, k) => (o[k] && o[j] ? 1 : 0);",
        "export const i = (o, k, x) => o[k] in x;",
        "export const v = (o, k) => String(o[k]) + Number(o[k]) + Boolean(o[k]);",
        "export const v = (o, k) => String(o[k] || \"\");",
        // R3b: a real array's filtering method tests its callback's result.
        "export const f = (o) => [\"a\", \"b\"].filter((k) => o[k]);",
        "export const f = (o, ks) => Array.from(ks).some((k) => o[k]);",
        "const ks = [\"a\", \"b\"]; export const f = (o) => ks.every((k) => o[k] && o[k] !== 0);",
        "export const f = (o, xs) => [...xs].map(String).filter((k) => o[k]);",
        "const ks = Array.of(1, 2); export const f = (o) => ks.find(function (k) { return o[k]; });",
        "export const f = (o, xs) => [...xs].findIndex((k) => { if (k) { return o[k]; } return false; });",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    // A told key's read relies on nothing its quietness would: not opaque.
    for source in [
        "Array.prototype.filter = g; export const f = (o) => [1].filter((x) => x[0]);",
        "String = g; export const f = (o) => String(o[0]) + String(o[\"a\"]);",
    ] {
        assert!(!opaque(source), "not opaque expected:\n{source}");
    }
    check(
        &[
            // Called, stored, returned, passed, spread, a further member's receiver.
            ("export const f = (o, k) => o[k]();", Opaque),
            ("export const f = (o, k) => o[k](\"code\")();", Opaque),
            ("export const f = (o, k) => o[k].call(o);", Opaque),
            ("export const f = (o, k) => o[k];", Opaque),
            ("export function f(o, k) { return o[k]; }", Opaque),
            ("export function f(o, k) { const v = o[k]; }", Opaque),
            ("export function f(o, k) { let v; v = o[k]; }", Opaque),
            ("export function f(o, k) { g(o[k]); }", Opaque),
            ("export function f(o, k) { new g(o[k]); }", Opaque),
            ("export function f(o, k) { g(...o[k]); }", Opaque),
            ("export function f(o, k) { return [...o[k]]; }", Opaque),
            ("export function f(o, k) { return { ...o[k] }; }", Opaque),
            ("export function f(o, k) { return o[k].x; }", Opaque),
            ("export function f(o, k) { o[k][j]; }", Opaque),
            ("export function f(o, k) { o[k].x; }", Opaque),
            (
                "export function f(o, k) { for (const x of o[k]) {} }",
                Opaque,
            ),
            (
                "export function f(o, k) { for (const x in o[k]) {} }",
                Opaque,
            ),
            ("export function f(o, k) { throw o[k]; }", Opaque),
            ("export async function f(o, k) { await o[k]; }", Opaque),
            ("export function* f(o, k) { yield o[k]; }", Opaque),
            ("export function f(o, k) { with (o[k]) {} }", Opaque),
            // A value that is the result: `||`, `??`, `&&`, `?:` not themselves tested.
            ("export const f = (o, k) => o[k] || d;", Opaque),
            ("export const f = (o, k) => o[k] ?? d;", Opaque),
            ("export const f = (o, k) => c && o[k];", Opaque),
            ("export const f = (o, k) => (c ? o[k] : d);", Opaque),
            ("export const f = (o, k) => (0, o[k]);", Opaque),
            ("export function f(o, k) { return o[k] || d; }", Opaque),
            ("export function f(o, k) { (o[k] || d)(); }", Opaque),
            // Handed on: `instanceof`'s right side, a tag, JSX, an assignment's value.
            ("export const f = (o, k, x) => x instanceof o[k];", Opaque),
            ("export const f = (o, k, x) => o[k] instanceof x;", Opaque),
            ("export const f = (o, k) => tag`${o[k]}`;", Opaque),
            ("export const f = (o, k) => <p>{o[k]}</p>;", Opaque),
            ("export const f = (o, k) => <p x={o[k]} />;", Opaque),
            ("export function f(o, k, x) { x.y = o[k]; }", Opaque),
            ("export function f(o, k, x) { x ||= o[k]; }", Opaque),
            ("export const f = (o, k, x) => x in o[k];", Opaque),
            // A conversion that is not the realm's.
            (
                "const String = (f) => f(\"code\"); export const v = (o, k) => String(o[k]);",
                Opaque,
            ),
            (
                "String = g; export const v = (o, k) => String(o[k]);",
                Opaque,
            ),
            ("export const v = (o, k) => S(o[k]);", Opaque),
            // R3b on an unseen receiver, or a callback not tested.
            (
                "export const f = (o, xs) => xs.filter((k) => o[k]);",
                Opaque,
            ),
            ("export const f = (o, xs) => xs.some((k) => o[k]);", Opaque),
            (
                "export const f = (o, xs) => g(xs).filter((k) => o[k]);",
                Opaque,
            ),
            ("export const f = (o) => [\"a\"].map((k) => o[k]);", Opaque),
            (
                "export const f = (o) => [\"a\"].forEach((k) => o[k]());",
                Opaque,
            ),
            (
                "export const f = (o) => [\"a\"].reduce((a, k) => o[k], 0);",
                Opaque,
            ),
            (
                "export const f = (o) => [\"a\"].filter((k) => o[k].x);",
                Opaque,
            ),
            (
                "export const f = (o) => [\"a\"].filter((k) => { g(o[k]); return true; });",
                Opaque,
            ),
            (
                "export const f = (o) => [\"a\"].filter((k) => () => o[k]);",
                Opaque,
            ),
            (
                "export const f = (o) => [\"a\"].filter(async (k) => o[k]);",
                Opaque,
            ),
            (
                "export const f = (o) => { const cb = (k) => o[k]; return [\"a\"].filter(cb); };",
                Opaque,
            ),
            (
                "export const f = (o) => [\"a\"].filter(async function (k) { return o[k]; });",
                Opaque,
            ),
            (
                "export const f = (o) => [\"a\"].filter(function* (k) { yield o[k]; });",
                Opaque,
            ),
            // R3b's receiver: a binding not the array the module made.
            (
                "let ks = [\"a\"]; ks = g(); export const f = (o) => ks.filter((k) => o[k]);",
                Opaque,
            ),
            (
                "const ks = [\"a\"]; g(ks); export const f = (o) => ks.filter((k) => o[k]);",
                Opaque,
            ),
            (
                "export const ks = [\"a\"]; export const f = (o) => ks.filter((k) => o[k]);",
                Opaque,
            ),
            (
                "const ks = [\"a\"]; ks.filter = g; export const f = (o) => ks.filter((k) => o[k]);",
                Every,
            ),
            (
                "const ks = g(); export const f = (o) => ks.filter((k) => o[k]);",
                Opaque,
            ),
            (
                "const A = { from: g }; export const f = (o, x) => A.from(x).filter((k) => o[k]);",
                Opaque,
            ),
            // `Array.prototype` not intact.
            // A told key's read relies on nothing: `Array.prototype` or `String` written is its
            // own route.
            (
                "Array.prototype.filter = g; export const f = (o) => [1].filter((x) => x[0]);",
                Every,
            ),
            (
                "String = g; export const f = (o) => String(o[0]) + String(o[\"a\"]);",
                Intact(Builtin::Conversions),
            ),
            (
                "Array.prototype.filter = g; export const f = (o) => [\"a\"].filter((k) => o[k]);",
                Opaque,
            ),
            (
                "Array = g; export const f = (o, x) => Array.from(x).filter((k) => o[k]);",
                Opaque,
            ),
        ],
        find,
    );
}

/// R6: a `for … of` loop's variable over a module `const` array of strings the module spells
/// (or such a literal in place), which keeps them (never written, never escaping, no member
/// read that writes an element), is each of those strings, where `Array.prototype` is
/// intact (the loop runs the array's iterator).
#[test]
fn a_loop_over_spelled_strings() {
    for source in [
        "const KEYS = [\"a\", \"b\"]; export function f(o) { for (const k of KEYS) g(o[k]); }",
        "export function f(o) { for (const k of [\"a\", `b`, 1]) g(o[k]); }",
        "const KEYS = [\"a\", \"b\"]; export function f(o) { for (let k of KEYS) { const { [k]: v } = o; g(v); } }",
        "const KEYS = [\"a\"]; const n = KEYS.length; KEYS.includes(x); KEYS[0]; KEYS.sort(); export function f(o) { for (const k of KEYS) g(o[k]); }",
        "const KEYS = [\"a\"]; export function f(o) { for (const k of KEYS) g(o[k]); for (const j of KEYS) g(o[j]); }",
        "export function f(o) { const KEYS = [\"a\", \"b\"] as const; const all = [...KEYS, \"c\"]; h(...KEYS); const p = {}; for (const k of KEYS) { if (k in o) p[k] = o[k as keyof typeof o]; } return p; }",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    check(
        &[
            // Each string is named.
            (
                "export function f(o) { for (const k of [\"a\", \"constructor\"]) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"defaultView\"]; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "export function f(o) { for (const k of [\"setTimeout\"]) o[k](\"code\"); }",
                Opaque,
            ),
            (
                "export function f(o) { for (const k of [\"Promise\"]) o[k].resolve = g; }",
                Intact(Timer),
            ),
            (
                "export function f(o) { for (const k of [\"__proto__\"]) g(o[k]); }",
                Every,
            ),
            // Not an array of spelled strings.
            (
                "const K = [\"a\", s]; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\", ...s]; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\", , \"b\"]; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\", `${s}`]; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = s; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "let K = [\"a\"]; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "export function f(o, K) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "export function f(o) { for (const k of Object.keys(o)) g(o[k]); }",
                Opaque,
            ),
            // Its strings changed: a mutator, an element or its length written, escaping.
            (
                "const K = [\"a\"]; K.push(s); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K.splice(0, 1, s); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K.unshift(s); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K.fill(s); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K.forEach((k, i, a) => a.push(s)); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K.map((k, i, a) => (a[1] = s)); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K.reduce((p, k, i, a) => a.unshift(s), 0); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K[j](s); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K[0] = s; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; K.length = 3; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; h(K); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; const L = K; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "export const K = [\"a\"]; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; export { K }; export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; Object.assign(K, s); export function f(o) { for (const k of K) g(o[k]); }",
                Opaque,
            ),
            // The loop's variable written, or not the loop's.
            (
                "const K = [\"a\"]; export function f(o) { for (let k of K) { k = s; g(o[k]); } }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; export function f(o) { for (const k of K) {} g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; export async function f(o) { for await (const k of K) g(o[k]); }",
                Opaque,
            ),
            (
                "const K = [\"a\"]; export function f(o) { let k; for (k of K) g(o[k]); }",
                Opaque,
            ),
            // The iterator not the built-in's.
            (
                "Array.prototype[Symbol.iterator] = h; export function f(o) { for (const k of [\"a\"]) g(o[k]); }",
                Opaque,
            ),
            (
                "Array.prototype.values = h; export function f(o) { for (const k of [\"a\"]) g(o[k]); }",
                Opaque,
            ),
            (
                "Array = h; export function f(o) { for (const k of [\"a\"]) g(o[k]); }",
                Opaque,
            ),
        ],
        find,
    );
}

/// The premises #328's refinements must not take (the design check's counterexamples): a
/// caller-chosen key (`keyof T`: the prototype-pollution class), a module literal as the
/// receiver alone (`SEG["constructor"]` is `Object`), a key asserted to a type
/// (`k as keyof X`), and a key read back from `Object.keys` (jsdom's `Object.keys(document)`
/// is `["location"]`). Each stays opaque.
#[test]
fn unsound_key_premises_stay_opaque() {
    check(
        &[
            (
                "export function get<T>(o: T, k: keyof T) { return o[k]; }",
                Opaque,
            ),
            ("export const get = <T,>(o: T, k: keyof T) => o[k];", Opaque),
            (
                "export function set<T>(o: T, k: keyof T, v: any) { g(o[k], v); }",
                Opaque,
            ),
            (
                "const SEG = { a: 1, b: 2 }; export const get = (k) => SEG[k];",
                Opaque,
            ),
            (
                "const SEG = { a: 1 }; export const get = (k) => SEG[k](\"x\");",
                Opaque,
            ),
            (
                "const SEG = { a: 1 } as const; export const get = (k: keyof typeof SEG) => SEG[k];",
                Opaque,
            ),
            (
                "const SEG = { a: 1 }; export const get = (o, k) => o[k as keyof typeof SEG];",
                Opaque,
            ),
            (
                "export const get = (o, k) => o[k as \"a\" | \"b\"];",
                Opaque,
            ),
            (
                "export const get = (o, k) => o[k satisfies string];",
                Opaque,
            ),
            (
                "export function f(o) { for (const k of Object.keys(o)) g(o[k]); }",
                Opaque,
            ),
            (
                "export const f = () => Object.keys(document).map((k) => document[k]);",
                Opaque,
            ),
            (
                "const K = Object.keys(document); export const f = () => K.map((k) => document[k]);",
                Opaque,
            ),
            (
                "export function f(o) { for (const k in o) g(o[k]); }",
                Opaque,
            ),
            (
                "export const f = (o) => Object.keys(o).filter((k) => o[k]).map((k) => o[k]);",
                Opaque,
            ),
        ],
        find,
    );
}

/// An `&&`'s falsy left names nothing (`""`, `0`, `NaN`, `null`, `undefined`, `false`), but
/// `document.all` is falsy, and its key is whatever its `toString`, `valueOf` or
/// `Symbol.toPrimitive` returns: where the module writes one, the key may be any name (R1 and
/// #328's `harmless`, a read's, a pattern's, a reflective read's and a patch's).
#[test]
fn a_falsy_left_may_be_document_all() {
    for source in [
        "const F = (() => {})[document.all && \"x\"]; F(s)();",
        "const v = w[x && \"a\"]; const u = w[x && 1];",
        "class C { toString() { return \"c\"; } } const v = w[x && \"a\"];",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    check(
        &[
            (
                "document.all.toString = () => \"constructor\"; const F = (() => {})[document.all && 1]; F(s)();",
                Opaque,
            ),
            (
                "document.all.toString = () => \"constructor\"; const F = (() => {})[document.all && \"x\"]; F(s)();",
                Opaque,
            ),
            (
                "document.all.valueOf = () => \"constructor\"; const F = (() => {})[c ? \"x\" : k && \"y\"]; F(s)();",
                Opaque,
            ),
            (
                "const a = document.all; a.toString = () => \"constructor\"; const i = a && 1; const F = (() => {})[i]; F(s)();",
                Opaque,
            ),
            (
                "document.all.toString = () => \"constructor\"; const { [document.all && \"x\"]: F } = () => {}; F(s)();",
                Opaque,
            ),
            (
                "document.all.toString = () => \"constructor\"; const F = Reflect.get(() => {}, document.all && \"x\"); F(s)();",
                Opaque,
            ),
            (
                "document.all.toString = () => s; const o = {}; o[document.all && 1] = f;",
                Intact(Timer),
            ),
        ],
        find,
    );
}

/// A refinement's array or literal handed out (the #328 precision review): R6's `sort` and
/// `reverse` return the array itself (`K.sort().push(s)` changes the loop's strings); R3b's
/// receiver handed to a callback (its third argument, `reduce`'s fourth, `arguments`) or by
/// `sort`, `reverse`, `fill` or `copyWithin` may be given an own `filter` by another module's
/// code; R5's literal handed out by a function of its own that reads `this` may be given an
/// own `open`.
#[test]
fn a_refinement_handed_out() {
    for source in [
        "const K = [\"x\"]; K.sort(); K.reverse(); for (const k of K) f(w[k]);",
        "const a = [1]; a.sort(); a.filter((x) => (() => {})[k]);",
        "const a = [1]; a.forEach((x, i) => g(x, i)); a.filter((x) => (() => {})[k]);",
        "const a = [1]; a.forEach(function (x) { function f() { return arguments; } }); a.filter((x) => (() => {})[k]);",
        "const a = [1]; a.reduce((p, x, i) => p, 0); a.filter((x) => (() => {})[k]);",
        "const o = { open: (u) => h(this) }; o.open(u);",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
    check(
        &[
            (
                "const K = [\"x\"]; K.sort().push(\"constructor\"); for (const k of K) (() => {})[k](s)();",
                Opaque,
            ),
            (
                "const K = [\"x\"]; const R = K.reverse(); R.push(\"constructor\"); for (const k of K) f(w[k]);",
                Opaque,
            ),
            (
                "const K = [\"x\"]; h(K.sort()); for (const k of K) f(w[k]);",
                Opaque,
            ),
            (
                "const a = [1]; a.forEach((x, i, arr) => h(arr)); a.filter((x) => (() => {})[k]).map((f) => f(s)());",
                Opaque,
            ),
            (
                "const a = [1]; a.filter((x, i, arr) => (h(arr), true)); a.filter((x) => (() => {})[k]);",
                Opaque,
            ),
            (
                "const a = [1]; a.filter(function () { h(arguments[2]); return true; }); a.filter((x) => (() => {})[k]);",
                Opaque,
            ),
            (
                "const a = [1]; a.forEach(function (x) { const f = () => arguments; h(f()); }); a.filter((x) => (() => {})[k]);",
                Opaque,
            ),
            (
                "const a = [1]; a.filter((...r) => h(r[2])); a.filter((x) => (() => {})[k]);",
                Opaque,
            ),
            (
                "const a = [1]; a.map(h); a.filter((x) => (() => {})[k]);",
                Opaque,
            ),
            (
                "const a = [1]; a.reduce((p, x, i, arr) => h(arr), 0); a.filter((x) => (() => {})[k]);",
                Opaque,
            ),
            (
                "const a = [1]; h(a.fill(0)); a.filter((x) => (() => {})[k]);",
                Opaque,
            ),
            (
                "const a = [1]; const b = a.copyWithin(0, 0); h(b); a.filter((x) => (() => {})[k]);",
                Opaque,
            ),
            ("const o = { open(u) { h(this); } }; o.open(u);", Opaque),
            (
                "const o = { open(u) { return u; }, get me() { return this; } }; o.open(u);",
                Opaque,
            ),
            (
                "const o = { open: (u) => u, other: function () { h(this); } }; o.open(u);",
                Opaque,
            ),
        ],
        find,
    );
}

/// The twins of a reach: the module does not reach the global object (a group may still be
/// touched by a route of its own: an `on…` member written is the listeners').
fn not_opaque(sources: &[&str]) {
    let failures: Vec<&str> = sources
        .iter()
        .copied()
        .filter(|source| find(source).opaque())
        .collect();
    assert!(
        failures.is_empty(),
        "not opaque expected:\n{}",
        failures.join("\n\n")
    );
}

/// #342: a handler a `<body>` or `<frameset>` reflects onto its window (`document.body.onresize`,
/// one `createElement("body")` made too: jsdom 26) is the window's, which calls it with the
/// window as `this` and an event whose `currentTarget` is the window. A function so written
/// that reads its `this`, a parameter or `arguments`, or a value that may be one, reaches it.
#[test]
fn a_window_reflecting_handler() {
    check(
        &[
            ("document.body.onresize = function () { g(this); };", Opaque),
            ("document.body.onmessage = (e) => g(e.source);", Opaque),
            ("document.body.onload = (e) => g(e.currentTarget);", Opaque),
            (
                "function h() { return this; }\ndocument.body.onpopstate = h;",
                Opaque,
            ),
            (
                "const h = function () { return arguments[0]; };\nel.onhashchange = h;",
                Opaque,
            ),
            ("const h = (e) => g(e);\nel.onstorage = h;", Opaque),
            ("el.onerror = handlers.error;", Opaque),
            ("el.onerror = make();", Opaque),
            ("el.onscroll = c ? f : null;", Opaque),
            ("export function f(h) { el.onblur = h; }", Opaque),
            ("el.onfocus = handler;", Opaque),
            (
                "let h = () => {};\nh = function () { g(this); };\nel.onload = h;",
                Opaque,
            ),
            ("[el.onresize] = [f];", Opaque),
            ("for (el.onunload of hs);", Opaque),
            ("el.onunload ||= function () { g(this); };", Opaque),
            ("el.onpageshow ??= (...a) => g(a);", Opaque),
            (
                "el.onpagehide = function ({ target }) { g(target); };",
                Opaque,
            ),
            ("fs.onpagereveal = function () { g(this); };", Opaque),
            ("fs.onpageswap = (e) => e;", Opaque),
            (
                "el.onbeforeunload = function () { return () => this; };",
                Opaque,
            ),
            (
                "body[\"onres\" + \"ize\"] = function () { g(this); };",
                Opaque,
            ),
            (
                "body[c ? \"onload\" : \"x\"] = function () { g(this); };",
                Opaque,
            ),
            (
                "body.onmessageerror = function () { class A { x = this; } };",
                Opaque,
            ),
            (
                "export const B = () => <body prop:onmessage={function () { g(this); }} />;",
                Opaque,
            ),
            (
                "export const B = () => <body prop:onresize={(e) => g(e)} />;",
                Opaque,
            ),
            ("export const B = () => <body prop:onload={h} />;", Opaque),
            (
                "export const B = () => <body {...{ \"prop:onresize\": function () { g(this); } }} />;",
                Opaque,
            ),
            (
                "export const B = () => <body {...{ \"prop:onmessage\"(e) { g(e); } }} />;",
                Opaque,
            ),
            ("const p = { \"prop:onload\": h };", Opaque),
            ("const p = { get \"prop:onload\"() { return h; } };", Opaque),
            (
                "for (const n of [\"onafterprint\", \"onbeforeprint\", \"onlanguagechange\", \"onoffline\", \"ononline\", \"onrejectionhandled\", \"onunhandledrejection\"]) el[n] = function () { g(this); };",
                Opaque,
            ),
        ],
        find,
    );
    not_opaque(&[
        "img.onload = () => setLoaded(true);",
        "img.onerror = function () { setFailed(true); };",
        "el.onload = null;\nel.onerror = undefined;\nel.onresize = \"\";",
        "function done() { finish(); }\nxhr.onload = done;",
        "const done = function () { finish(); };\nxhr.onload = done;",
        "const h = (e) => n++;\nel.onresize = h;",
        "el.onload = (_e) => done();",
        "el.onresize = function () { const o = { m() { return this; } }; };",
        "el.onload = () => this;",
        "el.onclick = function (e) { g(this, e); };",
        "el.onmessage += 1;\nel.onload = \"go\" + \"()\";\nel.onerror = void 0;",
        "export const B = () => <body prop:onload={() => done()} onResize={(e) => g(e)} />;",
        "el.addEventListener(\"resize\", function (e) { g(this, e); });",
        "export const B = () => <body {...{ \"prop:onload\": () => done(), onload: function () { g(this); } }} />;",
    ]);
}

/// #342: an `EventTarget` method held and called with no receiver is the global object's
/// (WebIDL; jsdom 26: `const f = document.addEventListener; f("x", h)` listens on the window,
/// an unbound `dispatchEvent` dispatches there). Held other than as a direct callee, it
/// reaches the global object; called, tested or written, it does not.
#[test]
fn an_event_target_method_held() {
    check(
        &[
            ("const f = document.addEventListener;\nf(\"x\", h);", Opaque),
            (
                "export function f(el) { const { addEventListener } = el; }",
                Opaque,
            ),
            (
                "export function f(el) { const { removeEventListener: r } = el; r(\"x\", h); }",
                Opaque,
            ),
            ("({ dispatchEvent: d } = el);", Opaque),
            ("el.addEventListener.call(undefined, \"x\", h);", Opaque),
            ("el.addEventListener.bind(el);", Opaque),
            ("(0, el.removeEventListener)(\"x\", h);", Opaque),
            ("use(el.dispatchEvent);", Opaque),
            ("export const d = () => el?.dispatchEvent;", Opaque),
            ("const w = props.when;", Opaque),
            ("const f = Reflect.get(el, \"addEventListener\");", Opaque),
            ("const f = el[\"addEvent\" + \"Listener\"];", Opaque),
            ("const f = el[c ? \"addEventListener\" : \"x\"];", Opaque),
            ("el.addEventListener`x`;", Opaque),
            ("const f = el.addEventListener || noop;", Opaque),
            // Review of #342: a function's `valueOf` returns it; a getter the module installs
            // on a prototype may return its receiver.
            (
                "const f = document.addEventListener.valueOf();\nf(\"x\", h);",
                Opaque,
            ),
            ("const f = el.dispatchEvent?.valueOf;", Opaque),
            (
                "Object.defineProperty(Function.prototype, \"me\", { get() { return this; } });\nconst f = el.addEventListener.me;",
                Opaque,
            ),
        ],
        find,
    );
    not_opaque(&[
        "el.addEventListener(\"x\", h);\nel?.removeEventListener(\"x\", h);\nel.dispatchEvent(new Event(\"x\"));",
        "el[\"addEventListener\"](\"x\", h);",
        "if (el.addEventListener) el.addEventListener(\"x\", h);",
        "const ok = typeof el.dispatchEvent === \"function\";",
        "el.addEventListener && el.addEventListener(\"x\", h);",
        "el.when(\"x\").subscribe((e) => g(e.currentTarget));",
        "const { addListener, on } = emitter;",
        // Given its own object, never written, as the receiver (dereferenced: no `null`).
        "export function f(el, t, h) { return el.removeEventListener.bind(el, t, h); }",
        "export function f(target, t, h) { return target?.removeEventListener?.bind(target, t, h); }",
        "for (const el of els) cleanups.push(el.removeEventListener.bind(el, \"x\", h));",
        "export function f(el, h) { el.addEventListener.call(el, \"x\", h); }",
        // A member of the method read: not called by it.
        "export function f(props) { return props.when._h(props); }",
        "const n = el.addEventListener.name;",
    ]);
    check(
        &[
            (
                "let el = a;\nconst r = el.removeEventListener.bind(el, \"x\", h);\nel = null;",
                Opaque,
            ),
            ("el.addEventListener.call(other, \"x\", h);", Opaque),
            (
                "export function f(el) { el.addEventListener.call(null, \"x\", h); }",
                Opaque,
            ),
            (
                "export function f(el, o) { el.addEventListener.bind(o); }",
                Opaque,
            ),
            (
                "export function f(el) { return el.addEventListener.bind(); }",
                Opaque,
            ),
            (
                "export function f(el) { return el.addEventListener[\"bind\"](void 0); }",
                Opaque,
            ),
            (
                "export function f(el) { return el.addEventListener.apply; }",
                Opaque,
            ),
        ],
        find,
    );
}

/// #342: a member `open` given three arguments is HTML's `open(url, name, features)`, which
/// returns a window (`document.open("/a", "_self", "")`), whatever its URL: reached where its
/// result is used. Dropped (`xhr.open("GET", u, true);`), or on a literal that owns its `open`
/// (R5), it is not.
#[test]
fn an_open_given_three_arguments() {
    check(
        &[
            ("const w = document.open(\"/a\", \"_self\", \"\");", Opaque),
            ("g(document.open(\"/a\", \"_self\", \"\"));", Opaque),
            (
                "export const f = () => document.open(\"/a\", \"x\", \"\", 1);",
                Opaque,
            ),
            ("const w = x.open(\"/a\", ...rest);", Opaque),
            ("const w = x?.open(\"/a\", \"_self\", \"\");", Opaque),
            ("const w = x[\"open\"](\"/a\", \"_self\", \"\");", Opaque),
            (
                "export function f(d) { return d.open(\"/a\", \"_self\", \"\"); }",
                Opaque,
            ),
            (
                "const w = await document.open(\"/a\", \"_self\", \"\");",
                Opaque,
            ),
            // Review of #342: a tagged template with two substitutions gives three arguments.
            ("const w = document.open`/a${b}${c}`;", Opaque),
        ],
        find,
    );
    // The same `open` called by reflection (its URL as the direct call's: `.call`'s second
    // argument).
    check(
        &[
            (
                "const w = document.open.call(document, \"/a\", \"_self\", \"\");",
                Opaque,
            ),
            ("const w = document.open.apply(document, args);", Opaque),
            ("document.open.apply(document, args);", Opaque),
            ("const o = document.open.bind(document);", Opaque),
            ("document.open.call(document, u);", Opaque),
            ("document.open.call(document, ...a);", Opaque),
            (
                "const w = x[\"open\"].call(x, \"/a\", \"_self\", \"\");",
                Opaque,
            ),
            (
                "const w = Reflect.apply(document.open, document, [\"/a\", \"_self\", \"\"]);",
                Opaque,
            ),
        ],
        find,
    );
    intact_twins(&[
        "document.open.call(document, \"/a\", \"_self\", \"\");",
        "const d = document.open.call(document);",
        "const r = x.close.call(x, \"/a\", \"_self\", \"\");",
        "const r = f.call(x, u, \"_self\", \"\");",
    ]);
    intact_twins(&[
        "xhr.open(\"GET\", \"/api\", true);",
        "document.open(\"/a\", \"_self\", \"\");",
        "const d = document.open();",
        "const d = document.open(\"text/html\", \"\");",
        "document.open`/a${b}${c}`;",
        "const w = document.open`/a${b}`;",
        "const o = { open(a, b, c) { return a; } };\nconst w = o.open(\"/a\", \"_self\", \"\");",
    ]);
}

/// #342: a classic worker's `importScripts(…urls)` runs the code each URL serves, as
/// `import()` does: a URL the module does not spell, or a `data:`, `blob:` or `javascript:`
/// one (as the URL parser reads it), or the loader held, is code from a string.
#[test]
fn import_scripts_is_a_code_route() {
    check(
        &[
            ("importScripts(u);", Opaque),
            ("importScripts(\"/a.js\", u);", Opaque),
            ("importScripts(...urls);", Opaque),
            ("importScripts(`/a/${v}.js`);", Opaque),
            (
                "importScripts(\"data:text/javascript,setTimeout=0\");",
                Opaque,
            ),
            ("importScripts(\" \\tDa\\nta:text/javascript,x\");", Opaque),
            ("importScripts(\"\\u0001blob:https://x/1\");", Opaque),
            ("self.importScripts(u);", Opaque),
            ("globalThis[\"importScripts\"](u);", Opaque),
            ("const i = importScripts;", Opaque),
            (
                "export function f(o) { const { importScripts: i } = o; }",
                Opaque,
            ),
            ("const i = self.importScripts;", Opaque),
            ("importScripts.call(null, \"/a.js\");", Opaque),
            // `import()` reads its specifier as the URL parser does too.
            ("import(\" \\tDa\\nta:text/javascript,x\");", Opaque),
        ],
        find,
    );
    check(
        &[
            ("importScripts(u);", Opaque),
            ("const i = importScripts;", Opaque),
        ],
        |source| find_in("worker.js", source),
    );
    intact_twins(&[
        "importScripts(\"/worker-lib.js\");",
        "importScripts(\"/a.js\", `/b.js`);",
        "self.importScripts(\"/a.js\");",
        "importScripts();",
        "export function f(importScripts) { importScripts(u); }",
    ]);
}

/// #342: in a possible classic script (no `import`, no `export`: `script::is_script`, the
/// one definition; F4 is not told the file's extension, its package's `type` nor how a page
/// loads it, so a file with no module syntax is taken for a script), a top-level `var` named
/// like the global object or a route to it declares nothing new: it is the global object's
/// property (`var self; self` is the window; `var window = x` is ignored, `window` being
/// unforgeable). A function's `var`, a `let` or a module's `var` is a binding of its own.
#[test]
fn a_classic_script_var_of_the_global_object() {
    let script = |source: &str| find_in("probe.js", source);
    check(
        &[
            ("var self;\ng(self);", Opaque),
            ("var globalThis;\ng(globalThis);", Opaque),
            ("var window = {};\ng(window);", Opaque),
            ("var self;\nself.addEventListener(\"x\", h);", Opaque),
            ("var top;\ng(top);", Opaque),
            ("var parent, frames;\ng(parent);", Opaque),
            ("if (c) { var self; }\ng(self);", Opaque),
            ("for (var self of xs);\ng(self);", Opaque),
            ("var self;\nfunction f() { return self; }", Opaque),
            ("var event;\ng(event);", Opaque),
            ("var window;\nwindow.Promise.resolve = f;", Intact(Timer)),
            // The window's setters a `var` leaves in place (jsdom 26: `var onresize = f`
            // is the window's handler, called with the window as `this`).
            ("var onresize = function () { g(this); };", Opaque),
            ("var onmessage = (e) => g(e.source);", Opaque),
            ("var onclick = h;", Opaque),
            ("for (var onload of hs);", Opaque),
            ("var { h: onload } = o;", Opaque),
            ("var onload;\nonload = function () { g(this); };", Opaque),
            ("var onload = () => 0;", Intact(Listener)),
            ("var location = u;", Opaque),
            ("var location = `/a/${u}`;", Opaque),
            ("for (var location in o);", Opaque),
            ("var location;\nlocation = u;", Opaque),
            ("var location;\ng(location);", Opaque),
            // Review of #342: the code routes' names, a block's function (Annex B's `var`
            // leaves the global as it is until the block runs: jsdom 26), and a function named
            // like a window handler (jsdom 26 calls a top-level `function onresize(e) {}`).
            ("var setTimeout;\nsetTimeout(s);", Opaque),
            ("var importScripts;\nimportScripts(u);", Opaque),
            ("if (c) { function self() {} }\ng(self);", Opaque),
            ("if (c) { function eval() {} }\neval(s);", Opaque),
            ("{ function onresize(e) { g(e); } }", Opaque),
            ("function onmessage(e) { g(e.source); }", Opaque),
            ("function onload() { done(); }", Intact(Listener)),
            ("{ function location() {} }", Opaque),
        ],
        script,
    );
    let failures: Vec<&str> = [
        "function f() { var self = {}; return self; }",
        "let self = {};\ng(self);",
        "const window = {};\ng(window);",
        "var self;\nself.x;",
        "var selfish;\ng(selfish);",
        "var location = \"/a\";",
        "function f() { var onload = h; var location = u; return [onload, location]; }",
        "function f() { if (c) { function self() {} } return self; }",
        "function setup() {}\nsetup();",
    ]
    .into_iter()
    .filter(|source| {
        let found = script(source);
        found.opaque() || !Builtin::ALL.iter().all(|&group| found.intact(group))
    })
    .collect();
    assert!(
        failures.is_empty(),
        "intact expected:\n{}",
        failures.join("\n\n")
    );
    // A handler the window calls that reads nothing it is given (the listeners' route 1).
    assert!(!script("var onresize = () => done();\nvar onload = null;").opaque());
    // A module's `var` is its own.
    intact_twins(&["var self = {};\ng(self);", "var window;\ng(window);"]);
}

/// #342: `Object.fromEntries` given pairs written in place builds the patch `{ [k]: f }`
/// does (#333): a key the module cannot tell may be any of route 4's names, one it spells is
/// that name. Entries it does not write in place are an unseen value's, as `JSON.parse`'s.
#[test]
fn from_entries_builds_a_patch() {
    check(
        &[
            (
                "export const p = Object.fromEntries([[k, f]]);",
                Intact(Timer),
            ),
            (
                "export const p = Object.fromEntries([[k, f]]);",
                Intact(Listener),
            ),
            (
                "export const p = Object.fromEntries([[k, f]]);",
                Intact(Builtin::Conversions),
            ),
            (
                "export const p = Object.fromEntries([[k, f]]);",
                Intact(Builtin::Error),
            ),
            (
                "const p = Object.fromEntries([[\"a\", 1], [k, f]]);",
                Intact(Timer),
            ),
            (
                "const p = Object.fromEntries(new Map([[k, f]]));",
                Intact(Timer),
            ),
            ("const p = Object.fromEntries([[...kv]]);", Intact(Timer)),
            (
                "const p = Object.fromEntries([[g(), f]]);",
                Intact(Listener),
            ),
            (
                "const p = Object.fromEntries([[\"setTimeout\", f]]);",
                Intact(Timer),
            ),
            (
                "const p = Object.fromEntries([[\"set\" + \"Timeout\", f]]);",
                Intact(Timer),
            ),
            (
                "const p = Object.fromEntries([[c ? \"x\" : \"addEventListener\", f]]);",
                Intact(Listener),
            ),
            (
                "const p = Object.fromEntries([[\"stringify\", f]]);",
                Intact(Builtin::Conversions),
            ),
            (
                "const p = window.Object.fromEntries([[k, f]]);",
                Intact(Timer),
            ),
        ],
        find,
    );
    intact_twins(&[
        "const p = Object.fromEntries([[\"a\", f], [\"b\", 1]]);",
        "const p = Object.fromEntries([[`data-${k}`, f]]);",
        "const p = Object.fromEntries([[0, f], [, f]]);",
        "export const p = (entries) => Object.fromEntries(entries);",
        "const p = O.fromEntries([[k, f]]);",
    ]);
}

/// #342 item 7, agreeing with the #328 review's `FALSY_USE` (e9503dc24): an `&&` key's falsy
/// left may be `document.all`, whose key is what its conversion returns. Where the module
/// writes `Object.prototype.toString` (or any `toString`, `valueOf` or a `Symbol.toPrimitive`
/// it does not spell), that key may be any name; the falsy primitives (`"0"`, `"null"`,
/// `"undefined"`, `"false"`, `""`, `"NaN"`) name no route.
#[test]
fn a_falsy_left_and_a_written_conversion() {
    check(
        &[
            (
                "Object.prototype.toString = () => \"constructor\";\nconst F = (() => {})[document.all && \"x\"]; F(s)();",
                Opaque,
            ),
            (
                "document.all[Symbol.toPrimitive] = () => \"constructor\";\nconst F = (() => {})[document.all && 1]; F(s)();",
                Opaque,
            ),
            (
                "Object.prototype.valueOf = () => \"setTimeout\";\nconst p = Object.fromEntries([[document.all && \"x\", f]]);",
                Intact(Timer),
            ),
        ],
        find,
    );
    intact_twins(&[
        "const v = w[x && \"a\"];\nconst u = w[0];\nconst n = w[null];\nconst f = w[false];\nconst e = w[\"\"];\nconst m = w[NaN];\nconst d = w[undefined];",
        "const p = Object.fromEntries([[x && \"a\", f]]);",
    ]);
}

/// A1: `Object.assign(t, L1, …)` whose sources are plain object literals with spelled keys is
/// the named writes `t.k = v`, each judged as route 3 judges them on any receiver, instead of
/// route 5's every group. Each refusal row fails if its guard is removed.
#[test]
fn object_assign_with_literal_sources() {
    let all_intact = |source: &str| {
        let found = find(source);
        !found.opaque() && Builtin::ALL.iter().all(|&group| found.intact(group))
    };
    // Gained: nothing a built-in relies on is written.
    for source in [
        "import { R, T } from \"./r\"; export const Tabs = Object.assign(R, { Trigger: T });",
        "function R() {} function T() {} export const Tabs = Object.assign(R, { Trigger: T });",
        "export function f(el) { Object.assign(el.style, { top: \"0\", left: \"0\" }); }",
        "export function f(t, a) { Object.assign(t, { a }, { b: 2 }, {}); }",
        "export function f(t) { const k = \"a\"; Object.assign(t, { [k]: 1, \"a-b\": 2, 0: 3, [\"c\"]: 4 }); }",
        "export function f(t) { const T = Object.assign(t, { a: 1 }); return T; }",
        "export function f(t) { (Object.assign as any)(t, { a: 1 }); }",
        // A `var` holding a literal: named writes.
        "var o = {}; Object.assign(o, { a: 1 });",
        "export function f(el) { Object.assign(el, { href: \"/x\", onload: () => 0 }); }",
    ] {
        assert!(
            all_intact(source) || source.contains("onload"),
            "all intact expected: {source}"
        );
    }
    let onload =
        find("export function f(el) { Object.assign(el, { href: \"/x\", onload: () => 0 }); }");
    assert!(!onload.opaque() && onload.intact(Timer) && !onload.intact(Listener));
    // A key named like a group's member touches that group alone.
    let one = |source: &str, group: Builtin| {
        let found = find(source);
        !found.opaque()
            && !found.intact(group)
            && Builtin::ALL
                .iter()
                .filter(|&&other| other != group)
                .all(|&other| found.intact(other))
    };
    for (source, group) in [
        (
            "export function f(p) { Object.assign(p, { map: () => 0 }); }",
            ArrayProto,
        ),
        (
            "export function f(p) { Object.assign(p, { then: 1 }); }",
            Timer,
        ),
        (
            "export function f(p) { Object.assign(p, { clearTimeout: 1 }); }",
            Timer,
        ),
        (
            "export function f(p) { Object.assign(p, { onclick: () => 0 }); }",
            Listener,
        ),
        (
            "export function f(g) { Object.assign(g, { Proxy: 0 }); }",
            Builtin::Proxy,
        ),
        (
            "export function f(p) { Object.assign(p, { appendChild: 0 }); }",
            Dom,
        ),
        (
            "var o = {}; Object.assign(o, { map: () => 0 });",
            ArrayProto,
        ),
        // An imported receiver may be a built-in (`export const Root = Array`): its keys are
        // judged as `Root.from = f` is, by name (`from` is an array member's).
        (
            "import Root from \"./root\"; Object.assign(Root, { from: (x) => x });",
            ArrayProto,
        ),
    ] {
        let touched: Vec<Builtin> = Builtin::ALL
            .iter()
            .copied()
            .filter(|&other| !find(source).intact(other))
            .collect();
        assert!(
            one(source, group),
            "{group:?} alone expected, {touched:?} found: {source}"
        );
    }
    let stringifier = find("export function f(p) { Object.assign(p, { toString: () => \"\" }); }");
    assert!(stringifier.conversions_written());
    // A fresh literal target keeps route 5's own answer (a `then` on it touches nothing).
    for source in [
        "const o = {}; Object.assign(o, { then: 1 });",
        "Object.assign({}, { then: 1 });",
    ] {
        assert!(all_intact(source), "all intact expected: {source}");
    }
    check(
        &[
            // Not literal sources: any key.
            ("export function f(t, s) { Object.assign(t, s); }", Every),
            (
                "export function f(t, o) { Object.assign(t, { ...o }); }",
                Every,
            ),
            (
                "export function f(t, o) { Object.assign(t, { a: 1 }, o); }",
                Every,
            ),
            (
                "export function f(t, xs) { Object.assign(t, ...xs); }",
                Every,
            ),
            ("export function f(...xs) { Object.assign(...xs); }", Every),
            ("export function f(t) { Object.assign(t); }", Every),
            (
                "export function f(t, k) { Object.assign(t, { [k]: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(t, { [\"a\" + \"b\"]: 1 }); }",
                Every,
            ),
            // A getter, a setter or a method: copied as values, but kept to route 5.
            (
                "export function f(t) { Object.assign(t, { get a() { return 1; } }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(t, { set a(v) {} }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(t, { a() { return super.x; } }); }",
                Every,
            ),
            // `__proto__` (an own key is set through `Object.prototype`'s setter) and
            // `prototype` (a function's repointed).
            (
                "export function f(t) { Object.assign(t, { [\"__proto__\"]: null }); }",
                Every,
            ),
            (
                "export function f(t, __proto__) { Object.assign(t, { __proto__ }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(t, { __proto__: null }); }",
                Every,
            ),
            (
                "function R() {} Object.assign(R, { prototype: [].__proto__ }); R.prototype.x = 1;",
                Every,
            ),
            (
                "export function f(p) { Object.assign(p, { prototype: 1 }); }",
                Every,
            ),
            // The target: a prototype, `Promise`, `Symbol`, the global object.
            ("Object.assign(Array.prototype, { x: 1 });", Every),
            (
                "export function f(x) { Object.assign(Object.getPrototypeOf(x), { x: 1 }); }",
                Every,
            ),
            (
                "Object.assign(Promise, { resolve: () => 0 });",
                Intact(Timer),
            ),
            ("Object.assign(Symbol, { x: 1 });", Intact(Builtin::Symbol)),
            // `Math` written: a key from its result may be any (R2).
            (
                "Object.assign(Math, { x: 1 }); export const f = (w, x) => w[Math.floor(x)];",
                Opaque,
            ),
            ("Object.assign(window, { a: 1 });", Opaque),
            ("Object.assign(globalThis, { a: 1 });", Opaque),
            ("Object.assign(self, { a: 1 });", Opaque),
            // A code member (G5), a code write, a navigation, a window-reflecting handler.
            (
                "export function f(el, s) { Object.assign(el, { innerHTML: s }); }",
                Opaque,
            ),
            (
                "export function f(el, s) { Object.assign(el, { a: 1 }, { outerHTML: s }); }",
                Opaque,
            ),
            (
                "export function f(el, s) { Object.assign(el, { textContent: s }); }",
                Opaque,
            ),
            (
                "export function f(a, s) { Object.assign(a, { href: s }); }",
                Opaque,
            ),
            (
                "export function f(d, s) { Object.assign(d, { location: s }); }",
                Opaque,
            ),
            (
                "export function f(b) { Object.assign(b, { onload: (e) => g(e.currentTarget) }); }",
                Opaque,
            ),
            (
                "export function f(b) { Object.assign(b, { onload: function () { g(this); } }); }",
                Opaque,
            ),
            (
                "export function f(b, h) { Object.assign(b, { onload: h }); }",
                Opaque,
            ),
            (
                "export function f(b) { Object.assign(b, { eval: 1 }); }",
                Opaque,
            ),
            // A timer that runs a string, as `p.setTimeout = 1` is.
            (
                "export function f(p) { Object.assign(p, { setTimeout: 1 }); }",
                Opaque,
            ),
            (
                "export function f(b) { Object.assign(b, { Object: 1 }); }",
                Every,
            ),
            // `Object.assign` not the built-in: `Object` written, before or after, or one of
            // its statics written on any receiver; held, or called through `call`.
            (
                "Object = class {}; export function f(t) { Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(t, { a: 1 }); } Object = class {};",
                Every,
            ),
            (
                "export function f(t, x) { x.assign = g; Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t, x) { delete x.keys; Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(t, { create: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { const as = Object.assign; as(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign.call(null, t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { window.Object.assign(t, { a: 1 }); }",
                Every,
            ),
        ],
        find,
    );
}

/// A1 review (opus-f4-a1-assign): the target's aliases, the writer's spellings, `Object`
/// replaced by a pattern, sources wrapped or overridden, and the classic script's `this`.
#[test]
fn object_assign_review_pins() {
    check(
        &[
            // The global object as the target, by any spelling or alias, or returned.
            (
                "export function f() { const w = Object.assign(window, {}); return w; }",
                Opaque,
            ),
            (
                "export function f(el) { Object.assign(el.ownerDocument.defaultView, { a: 1 }); }",
                Opaque,
            ),
            (
                "export function f(el) { const w = el.ownerDocument.defaultView; Object.assign(w, { a: 1 }); }",
                Opaque,
            ),
            (
                "export function f() { Object.assign(frames, { a: 1 }); }",
                Opaque,
            ),
            (
                "export function f() { Object.assign(parent, { a: 1 }); }",
                Opaque,
            ),
            (
                "export function f() { Object.assign(top, { a: 1 }); }",
                Opaque,
            ),
            (
                "export function f() { const g = globalThis; Object.assign(g, { a: 1 }); }",
                Opaque,
            ),
            (
                "export function f() { Object.assign(Object.assign(window, {}), { a: 1 }); }",
                Opaque,
            ),
            (
                "export function f() { let o = {}; o = window; Object.assign(o, { a: 1 }); }",
                Opaque,
            ),
            // A built-in held, then the target: its group, as `P.resolve = g` is.
            (
                "const P = Promise; export function f(g) { Object.assign(P, { resolve: g }); }",
                Intact(Timer),
            ),
            (
                "export function f(g, c) { Object.assign(c ? Promise : {}, { resolve: g }); }",
                Intact(Timer),
            ),
            (
                "export function f(g) { Object.assign((() => Promise)(), { resolve: g }); }",
                Intact(Timer),
            ),
            (
                "const S = Symbol; export function f(g) { Object.assign(S, { iterator: g }); }",
                Intact(Builtin::Symbol),
            ),
            (
                "export function f() { const P = Array.prototype; Object.assign(P, { a: 1 }); }",
                Every,
            ),
            (
                "export function f() { const A = Array; Object.assign(A.prototype, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(t.__proto__, { a: 1 }); }",
                Every,
            ),
            // Wrapped or computed spellings of a code key, and later or duplicate keys.
            (
                "export function f(t, s) { Object.assign(t, { [`innerHTML`]: s }); }",
                Opaque,
            ),
            (
                "export function f(t, s) { Object.assign(t, { \"innerHTML\": s }); }",
                Opaque,
            ),
            (
                "export function f(t, s) { Object.assign(t, ({ innerHTML: s }) satisfies object); }",
                Opaque,
            ),
            (
                "export function f(t, s) { Object.assign(t as any, { href: s }); }",
                Opaque,
            ),
            (
                "export function f(t, s) { const k = `src`; Object.assign(t, { [k]: s }); }",
                Opaque,
            ),
            (
                "export function f(t, s) { const k = \"onload\"; Object.assign(t, { [k]: s }); }",
                Opaque,
            ),
            (
                "export function f(t) { Object.assign(t, { onload: null }, { onload: (e) => e.currentTarget }); }",
                Opaque,
            ),
            (
                "export function f(t, s) { Object.assign(t, { onload: () => 0, onload: s }); }",
                Opaque,
            ),
            (
                "export function f(t, s) { Object.assign(t, { innerText: s }); }",
                Opaque,
            ),
            (
                "export function f(t, s) { Object.assign(t, { srcdoc: s }); }",
                Opaque,
            ),
            (
                "export function f(t, s) { Object.assign(t, { formAction: s }); }",
                Opaque,
            ),
            (
                "export function f(t) { Object.assign(t, { a: 1 }, { constructor: 1 }); }",
                Opaque,
            ),
            (
                "export function f(a) { Object.assign(a, { href: \"javascript:alert(1)\" }); }",
                Opaque,
            ),
            (
                "export function f() { const s = document.createElement(\"script\"); Object.assign(s, { src: \"/p.js\" }); document.head.append(s); }",
                Opaque,
            ),
            // Sources that are no in-place literal of plain spelled keys: route 5.
            (
                "export function f(t, s) { Object.assign(t, { [`on${\"load\"}`]: s }); }",
                Every,
            ),
            (
                "export function f(t, s) { Object.assign(t, { a: 1 }, s ? { b: s } : {}); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(t, { a: 1 }, null); }",
                Every,
            ),
            ("export function f(t) { Object.assign(t, \"ab\"); }", Every),
            (
                "export function f(t) { const o = { a: 1 }; Object.assign(t, o); }",
                Every,
            ),
            (
                "export function f(t, g) { Object.assign(t, { [Symbol.iterator]: g }); }",
                Every,
            ),
            (
                "export function f(t, s) { Object.assign(t, { get a() { return s; } }); }",
                Every,
            ),
            // `Object.assign` other than a direct call of the built-in: route 5.
            (
                "export function f(t) { (0, Object.assign)(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { Reflect.apply(Object.assign, null, [t, { a: 1 }]); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign.bind(null, t)({ a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { const { assign } = Object; assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { Object[\"assign\"](t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t, Object) { Object.assign(t, { a: 1 }); }",
                Every,
            ),
            // `Object` or its `assign` replaced by a pattern, a loop's head, a definer.
            (
                "export function f(t, p) { [Object] = [p]; Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t, p) { ({ x: Object } = p); Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t, p) { for (Object of p); Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t, p) { Object ??= p; Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t, p) { [Object.assign] = p; Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t, p) { Object.__defineGetter__(\"assign\", p); Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t, p) { Object.setPrototypeOf(Object, p); Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { Object.assign(Object, { assign: () => 0 }); Object.assign(t, { a: 1 }); }",
                Every,
            ),
            (
                "export function f(t) { window[\"Obj\" + \"ect\"] = {}; Object.assign(t, { a: 1 }); }",
                Every,
            ),
        ],
        find,
    );
    // A possible classic script: its top-level `this` is the global object.
    check(
        &[
            ("Object.assign(this, { a: 1 });", Opaque),
            ("const w = Object.assign(this, {}); w.a = 1;", Opaque),
        ],
        |source| find_in("probe.js", source),
    );
    // A parameter named `self` is no global object.
    assert!(all_intact(
        "export function f(self) { Object.assign(self, { a: 1 }); }"
    ));
}

/// R4b: the keys F4 leaves to the type layer (`Intrinsics::find_keys`), each as `(token's
/// text, called, declared)`, the verdict before, and the verdict where each is told
/// (`Intrinsics::find_told`).
fn typed_keys(source: &str) -> (Intrinsics, Vec<(String, bool, bool)>, Intrinsics) {
    typed_keys_in("probe.tsx", source)
}

fn typed_keys_in(name: &str, source: &str) -> (Intrinsics, Vec<(String, bool, bool)>, Intrinsics) {
    let source = format!("import {{ createSignal }} from \"solid-js\";\n{source}");
    let allocator = Allocator::default();
    let document = Document::new(&source, name);
    let module =
        solid_syntax::parse(&allocator, &document).unwrap_or_else(|_| panic!("parses: {source}"));
    let scoping = build_scoping(&module);
    let (found, keys) = Intrinsics::find_keys(&module.program, &scoping);
    assert_eq!(
        found,
        Intrinsics::find(&module.program, &scoping),
        "{source}"
    );
    let told: rustc_hash::FxHashSet<_> = keys.iter().map(|key| key.site).collect();
    let after = Intrinsics::find_told(&module.program, &scoping, &told);
    let keys = keys
        .iter()
        .map(|key| {
            let text = source[key.token.start as usize..key.token.end as usize].to_owned();
            (text, key.called, key.declared)
        })
        .collect();
    (found, keys, after)
}

fn everything_intact(found: &Intrinsics) -> bool {
    !found.opaque() && Builtin::ALL.iter().all(|&group| found.intact(group))
}

/// R4b and RW1: a key the module cannot tell is asked of the type layer, at its binding's
/// declaration (a parameter with no default, a `const` with no annotation), its member's name
/// or its callee's name; told, a read names nothing and a write touches `ArrayProto`,
/// `ObjectProto` and `Dom` only (a fresh literal's patch, nothing).
#[test]
fn keys_the_type_layer_may_tell() {
    use Builtin::ObjectProto;
    let key = |text: &str, called: bool, declared: bool| (text.to_owned(), called, declared);
    // Reads: opaque before, every group intact once told.
    for (source, expected) in [
        (
            "export const f = (index: number, xs: any) => xs[index];",
            key("index", false, false),
        ),
        (
            "export const f = (xs: any[]) => xs.map((x, index) => xs[index]);",
            key("index", false, false),
        ),
        (
            "export function f(seg: { type: \"a\" | \"b\" }, m: any) { return m[seg.type]; }",
            key("type", false, true),
        ),
        (
            "export function f(seg: { type: \"a\" }, m: any) { return m[seg?.type]; }",
            key("type", false, true),
        ),
        (
            "export function f(t: { index: () => number }, xs: any) { return xs[t.index()].ref(); }",
            key("index", true, true),
        ),
        (
            "export function f(t: { index: () => number }, xs: any) { t.index(); return xs[t.index()]; }",
            key("index", true, true),
        ),
        (
            "export function f(at: () => number, xs: any) { return xs[at()]; }",
            key("at", true, true),
        ),
        (
            "export function f(s: any, xs: any) { const i = s.focused(); return xs[i].ref(); }",
            key("i", false, false),
        ),
        // Asked under the assertion: `k as …`, `k!`, `<T>k` at `k`.
        (
            "const PAGE = { a: 1 }; export const f = (part: \"a\") => PAGE[part as keyof typeof PAGE];",
            key("part", false, false),
        ),
        (
            "export const f = (k: number, m: any) => m[k!];",
            key("k", false, false),
        ),
        // A destructuring pattern's key.
        (
            "export function f(k: number, o: any) { const { [k]: w } = o; return w; }",
            key("k", false, false),
        ),
    ] {
        let (before, keys, after) = typed_keys(source);
        assert!(before.opaque(), "opaque before:\n{source}");
        assert_eq!(keys, vec![expected], "{source}");
        assert!(
            everything_intact(&after),
            "intact once told:\n{source}\n{after:?}"
        );
    }
    // RW1: a write through a told key on anything but a fresh literal.
    for source in [
        "export function f(sizes: number[], i: number, v: number) { const out = sizes.slice(); out[i] = v; return out; }",
        "export function f(o: any, i: number) { o[i] = 1; }",
        "export function f(o: any, i: number) { delete o[i]; }",
        "export function f(o: any, i: number) { o.list[i] += 1; }",
        "export function f(o: any, k: \"a\" | \"b\") { o[k] ??= 1; }",
    ] {
        let (before, keys, after) = typed_keys(source);
        assert!(!before.intact(Timer), "every group before:\n{source}");
        assert_eq!(keys.len(), 1, "{source}");
        for group in Builtin::ALL {
            let expected = !matches!(group, ArrayProto | ObjectProto | Dom);
            assert_eq!(
                after.intact(group),
                expected,
                "{group:?}:\n{source}\n{after:?}"
            );
        }
    }
    // A fresh literal written through a told key: its patch names nothing.
    for source in [
        "export function f(keys: (\"a\" | \"b\")[]) { const acc = {}; keys.forEach((k) => { acc[k] = true; }); return acc; }",
        "export function f(k: \"a\") { const acc: Record<string, boolean> = {}; acc[k] = true; return acc; }",
        "export function f(k: number) { return { [k]: 1 }; }",
    ] {
        let (before, keys, after) = typed_keys(source);
        assert!(!before.intact(Timer), "patch before:\n{source}");
        assert!(!keys.is_empty(), "{source}");
        assert!(
            everything_intact(&after),
            "intact once told:\n{source}\n{after:?}"
        );
    }
    // A told key leaves every other route as it was.
    for source in [
        "export const f = (i: number, xs: any) => [xs[i], eval(xs)];",
        "export const f = (i: number, xs: any, k: any) => [xs[i], xs[k + \"\"]];",
        "export const f = (i: number, xs: any) => { setTimeout = xs; return xs[i]; };",
    ] {
        let (_, keys, after) = typed_keys(source);
        assert_eq!(keys.len(), 1, "{source}");
        assert!(!everything_intact(&after), "still not intact:\n{source}");
    }
}

/// R4b's refusals: keys whose type may not be their value's, each beside the told twin
/// above. Each guard, removed, makes its row ask.
#[test]
fn keys_the_type_layer_may_not_tell() {
    for source in [
        // The binding: a parameter with a default, written, a `let`, an annotated or
        // asserted `const`, a destructured one, an import, a catch's, a global, a
        // redeclared `var`.
        "export const f = (i = 0, xs: any) => xs[i];",
        "export const f = (i: number, xs: any) => { i = xs.k; return xs[i]; };",
        "export const f = (i: number, xs: any) => { i = xs.k as any; return xs[i]; };",
        "export function f(s: any, xs: any) { let i = s.k(); return xs[i]; }",
        "export function f(s: string, xs: any) { const i: number = JSON.parse(s); return xs[i]; }",
        "export function f(s: any, xs: any) { const i = s.k as number; return xs[i]; }",
        "export function f(s: any, xs: any) { const i = (s.k as any) + 1 > 0 ? s.j : 0; return xs[i]; }",
        "export function f(s: any, xs: any) { const { i } = s; return xs[i]; }",
        "import { k } from \"./keys\";\nexport const f = (xs: any) => xs[k];",
        "export function f(xs: any) { try { g(); } catch (e) { return xs[e]; } }",
        "export const f = (xs: any) => xs[name];",
        "export function f(s: any, xs: any) { var i = s.k; var i = s.j; return xs[i]; }",
        "export function f(i: number, xs: any) { function i() {} return xs[i]; }",
        // A user type guard may narrow the member's or the callee's root.
        "export function f(seg: any, m: any) { if (isKey(seg)) return m[seg.type]; }",
        "export function f(seg: any, m: any) { assertKey(seg.inner); return m[seg.inner.type]; }",
        "export function f(seg: any, m: any) { if (seg.isKey()) return m[seg.type]; }",
        "export function f(t: any, xs: any) { if (t.is()) return xs[t.index()]; }",
        "export function f(t: any, xs: any) { for (;;) { const v = xs[t.index()]; if (t.is()) return v.k(); } }",
        "export function f(at: any, xs: any) { if (isNumber(at)) return xs[at()]; }",
        "export function f(seg: any, m: any) { g(...seg); return m[seg.type]; }",
        // Shapes no token types: `this`'s member, a computed member, a call of a call, an
        // operator, a template, a `new`.
        "export class C { k = 0; f(m: any) { return m[this.k]; } }",
        "export const f = (o: any, k: number, m: any) => m[o[k]];",
        "export const f = (g: any, m: any) => m[g()()];",
        "export const f = (a: string, b: string, m: any) => m[a + b];",
        "export const f = (a: string, m: any) => m[`${a}`];",
        "export const f = (m: any) => m[new K()];",
    ] {
        let (before, keys, _) = typed_keys(source);
        let outer: Vec<_> = keys
            .iter()
            .filter(|(text, _, _)| text != "k" || !source.contains("o[k]"))
            .collect();
        assert!(
            outer.is_empty(),
            "no key asked:\n{source}\n{keys:?} (before: {before:?})"
        );
    }
    // `<T>x` (a `.ts` file's assertion) produces the `const`; a `for … of`'s `const` has no
    // initializer of its own (its type is the iterable's element's).
    for (name, source) in [
        (
            "probe.ts",
            "export function f(s: any, xs: any) { const i = <number>s.k; return xs[i]; }",
        ),
        (
            "probe.tsx",
            "export function f(keys: number[], xs: any) { for (const k of keys) xs[k].x(); }",
        ),
    ] {
        let (_, keys, _) = typed_keys_in(name, source);
        assert!(keys.is_empty(), "no key asked:\n{source}\n{keys:?}");
    }
    // Review (R4): a JSDoc cast in checked JavaScript (`/** @type {T} */ (x)`) is `x as T`; a
    // callback's parameter holds what an asserted callee or argument gives it
    // (`(Object.keys(o) as K[]).forEach((k) => …)`).
    for (name, source) in [
        (
            "probe.jsx",
            "// @ts-check\nexport function f(s, xs) { const i = /** @type {number} */ (s); return xs[i]; }",
        ),
        (
            "probe.tsx",
            "export function f(o: object, m: any) { (Object.keys(o) as (\"a\" | \"b\")[]).forEach((k) => m[k]); }",
        ),
        (
            "probe.tsx",
            "export function f(o: object, m: any) { Array.from(o as Set<\"a\">, function (k) { return m[k]; }); }",
        ),
        (
            "probe.ts",
            "export function f(o: object, m: any) { (<(\"a\")[]>o).map((k: \"a\") => m[k]); }",
        ),
    ] {
        let (_, keys, _) = typed_keys_in(name, source);
        assert!(keys.is_empty(), "no key asked:\n{source}\n{keys:?}");
    }
    // Their twins are asked: a JSDoc parameter type, `as const`, a callback over no assertion.
    for (name, source) in [
        (
            "probe.jsx",
            "// @ts-check\n/** @param {number} i */\nexport function f(i, xs) { return xs[i]; }",
        ),
        (
            "probe.tsx",
            "export function f(m: any) { ([\"a\", \"b\"] as const).forEach((k) => m[k]); }",
        ),
        (
            "probe.tsx",
            "export function f(xs: string[], m: any) { xs.forEach((x, i) => m[i]); }",
        ),
    ] {
        let (_, keys, _) = typed_keys_in(name, source);
        assert_eq!(keys.len(), 1, "one key asked:\n{source}\n{keys:?}");
    }
}

/// R4b's walks are linear: n keys on one root's method (`xs[t.index()]`, each asking what
/// calls do with `t`, summarized in constant size), and n bindings each a key.
fn told(source: &str) -> bool {
    let (before, keys, after) = typed_keys(source);
    assert!(before.opaque() && !keys.is_empty() && everything_intact(&after));
    true
}

#[test]
fn n_keys_on_one_root_are_linear() {
    scaling::assert_linear(
        "Intrinsics::find_keys and find_told, n keys calling one root's method",
        1_000,
        |n| {
            let mut source = String::from("export function f(t: { index(): number }, xs: any) {\n");
            for _ in 0..n {
                source.push_str("xs[t.index()].x;\n");
            }
            source + "}\n"
        },
        |source: &String| told(source),
    );
}

#[test]
fn n_bound_keys_are_linear() {
    scaling::assert_linear(
        "Intrinsics::find_keys and find_told, n parameters each a key",
        1_000,
        |n| {
            let mut source = String::from("export function f(xs: any");
            for index in 0..n {
                source.push_str(&format!(", k{index}: number"));
            }
            source.push_str(") {\n");
            for index in 0..n {
                source.push_str(&format!("xs[k{index}].x;\n"));
            }
            source + "}\n"
        },
        |source: &String| told(source),
    );
}

/// #314: string code through a JSX spread of an object literal and through Solid's DOM helpers
/// imported directly. Solid 2.0.4's `assignProp` writes `innerHTML` as the property, an
/// `on…` key with a lower-case event (`onclick`) and `href` through `setAttribute` (jsdom 26:
/// `spread(img, { onerror: s })` runs `s`). Each opaque row has an intact twin a token apart.
#[test]
fn spreads_and_solid_dom_helpers() {
    let rows: Vec<(&str, Not)> = [
        "export const C = (p) => <div {...{ innerHTML: p.x }} />;",
        "export const C = (p) => <a {...{ href: p.x }} />;",
        "export const C = (p) => <div {...{ onclick: p.s }} />;",
        "export const C = (p) => <iframe {...{ srcdoc: p.s }} />;",
        "export const C = (p) => <div {...{ \"prop:innerHTML\": p.s }} />;",
        "export const C = (p) => <div {...{ textContent: p.s }} />;",
        "export const C = (p) => <div {...{ get onclick() { return p.s; } }} />;",
        "export const C = (p) => <div {...{ [p.k]: p.v }} />;",
        "export const C = (p) => <div {...{ [`on${p.k}`]: p.v }} />;",
        "export const C = (p) => <Dynamic {...{ component: \"a\" }} href={p.x} />;",
        "export const C = (p) => <A {...{ innerHTML: p.x }} />;",
        "import { setAttribute } from \"@solidjs/web\"; export const f = (el, s) => setAttribute(el, \"onclick\", s);",
        "import { setAttribute } from \"@solidjs/web\"; export const f = (el, s) => setAttribute(el, \"href\", s);",
        "import { setAttribute } from \"@solidjs/web\"; export const f = (el, n, s) => setAttribute(el, n, s);",
        "import { setAttributeNS } from \"@solidjs/web\"; export const f = (el, s) => setAttributeNS(el, \"x\", \"onclick\", s);",
        "import { setProperty } from \"@solidjs/web\"; export const f = (el, s) => setProperty(el, \"innerHTML\", s);",
        "import { spread } from \"@solidjs/web\"; export const f = (el, s) => spread(el, { onclick: s });",
        "import { assign } from \"@solidjs/web\"; export const f = (el, s) => assign(el, { innerHTML: s });",
        "import { ssrElement } from \"@solidjs/web\"; export const f = (s) => ssrElement(\"img\", { onerror: s });",
        "import { ssrAttribute } from \"@solidjs/web\"; export const f = (s) => ssrAttribute(\"onclick\", s);",
        "import { template } from \"@solidjs/web\"; export const f = (s) => template(s);",
        "import { template } from \"@solidjs/web\"; const t = template(\"<img onerror=go()>\");",
        "import { template } from \"@solidjs/web\"; const t = template(\"<a/ONCLICK = 'go()'>\");",
        "import { setAttribute as set } from \"solid-js/web\"; export const f = (el, s) => set(el, \"onclick\", s);",
        "import * as web from \"@solidjs/web\"; export const f = (el, s) => web.spread(el, { onclick: s });",
        "import * as web from \"@solidjs/web\"; export const f = (s) => web.template(s);",
        // Held other than as a direct callee: called with anything.
        "import { setAttribute } from \"@solidjs/web\"; export const set = setAttribute;",
        "import { spread } from \"@solidjs/web\"; export { spread };",
        // `<meta http-equiv="refresh">` navigates to its content's URL.
        "export const C = (p) => <meta http-equiv=\"refresh\" content={p.c} />;",
        "export const C = (p) => <meta http-equiv=\"refresh\" content={\"0;url=\" + p.u} />;",
        "export const C = (p) => <meta http-equiv={p.e} content={p.c} />;",
        "export const C = (p) => <meta {...p} content={p.c} />;",
    ]
    .iter()
    .map(|row| (*row, Opaque))
    .collect();
    check(&rows, find);
    intact_twins(&[
        "export const C = (p) => <div {...{ class: p.x }} />;",
        "export const C = (p) => <a {...{ href: \"/home\" }} />;",
        "export const C = (p) => <a {...{ href: `/user/${p.id}` }} />;",
        "export const C = (p) => <div {...{ onClick: p.s }} />;",
        "export const C = (p) => <div {...{ onclick: () => p.s() }} />;",
        "export const C = (p) => <div {...{ onclick: null }} />;",
        "export const C = (p) => <div {...{ onclick() {} }} />;",
        "export const C = (p) => <div {...{ [`data-${p.k}`]: p.v }} />;",
        "export const C = (p) => <div {...{ [0]: p.v }} />;",
        "export const C = (p) => <a {...{ style: p.s, ref: p.r, children: p.c }} />;",
        "export const C = (p) => <Dynamic {...{ component: \"a\" }} title={p.x} />;",
        "export const C = (p) => <A {...{ href: p.x, onerror: p.y }} />;",
        "import { setAttribute } from \"@solidjs/web\"; export const f = (el, s) => setAttribute(el, \"title\", s);",
        "import { setAttribute } from \"@solidjs/web\"; export const f = (el) => setAttribute(el, \"href\", \"/x\");",
        "import { setProperty } from \"@solidjs/web\"; export const f = (el, s) => setProperty(el, \"value\", s);",
        "import { spread } from \"@solidjs/web\"; export const f = (el, s) => spread(el, { title: s });",
        "import { template } from \"@solidjs/web\"; const t = template(\"<div class=on></div>\");",
        "import { template } from \"@solidjs/web\"; const t = template(\"<button>turn on</button>\");",
        "import { className } from \"@solidjs/web\"; export const f = (el, s) => className(el, s);",
        "import { setAttribute } from \"./web\"; export const f = (el, s) => setAttribute(el, \"onclick\", s);",
        "export const C = (p) => <meta name=\"viewport\" content={p.c} />;",
        "export const C = () => <meta http-equiv=\"refresh\" content=\"5\" />;",
        "export const C = () => <meta http-equiv=\"refresh\" content={\"0;url=/home\"} />;",
    ]);
}

/// #283 item 3: a spread object literal's `on…` key with a lower-case event is
/// `setAttribute`'s: given a string, an inline handler the module forms at runtime.
#[test]
fn a_spread_inline_handler() {
    check(
        &[
            (
                "export const C = () => <img {...{ onerror: \"go()\" }} />;",
                Opaque,
            ),
            (
                "export const C = (p) => <img {...{ onerror: p.s }} />;",
                Opaque,
            ),
            (
                "export const C = (p) => <img {...{ ONERROR: p.s }} />;",
                Opaque,
            ),
            (
                "export const C = (p) => <img {...{ title: p.t, onerror: p.s }} />;",
                Opaque,
            ),
        ],
        find,
    );
    intact_twins(&[
        "export const C = () => <img {...{ onError: \"go()\" }} />;",
        "export const C = (p) => <img {...{ onerror: undefined }} />;",
        "export const C = (p) => <img {...{ onerror: function () {} }} />;",
        // The spread writes `attr:onerror` as that attribute's name (no namespace of
        // `Namespaces`): no handler.
        "export const C = (p) => <img {...{ \"attr:onerror\": p.s }} />;",
    ]);
}

/// #348: the follow-ups of #342 and of the A1 review. `open` through a binding that holds it,
/// called (not `props.open` read: a component's flag); `Object.fromEntries` given pairs the
/// module builds another way, and `Object.groupBy`'s keys; a computed `prop:` key Solid's
/// spread may write as a window-reflecting handler; a JSX spread's `onload` string;
/// `navigation.navigate(u)` (Chrome 152 rejects a `javascript:` URL there; other engines
/// unverified); Node's `vm` reached (`process.getBuiltinModule("vm")`, an import, a
/// `require`); G6, `a.protocol = "javascript"` (jsdom 26 and Chrome 152: `a.href =
/// "x:go()"; a.protocol = "javascript"; a.click()` runs `go()`); an `<object>`'s `data` (Chrome
/// 152 does not run a `javascript:` URL there; other engines unverified: a navigation); and a
/// getter source `Object.assign` writes (`get innerHTML() {}`).
#[test]
fn follow_ups_of_342() {
    let opaque: Vec<(&str, Not)> = [
        // `open` held, then called.
        "export const f = (d, u, n, ft) => { const o = document.open; o.call(d, u, n, ft); };",
        "export const f = (d, u, n, ft) => { const o = d.open; return o.call(d, u, n, ft); };",
        "export const f = (d, u) => { const o = d.open; o.call(d, u); };",
        "export const f = (u) => { const { open } = document; open.call(document, u, \"\", \"\"); };",
        "export const f = (d, u) => { const o = document.open; o(u); };",
        "export const f = (w) => { const o = w.open; return o(\"/\", \"\", \"\"); };",
        "export const f = (w, u) => { const { open: o = null } = w; o.apply(w, [u]); };",
        "export const f = (w, u) => { let o; o = w.open; o(u); };",
        "export const f = (w, u) => { const o = w.open; Reflect.apply(o, w, [u]); };",
        "export const f = (w, u) => { const o = w.open; return o.bind(w); };",
        "export const Dialog = ({ open }, id) => { open(id); };",
        // A computed `prop:` key.
        "export const f = (k, h) => ({ [`prop:${k}`]: h });",
        "export const f = (k) => ({ [\"prop:on\" + k]: (e) => e.currentTarget });",
        "export const f = (k) => ({ [`prop:${k}`]() { return this; } });",
        // A JSX spread's `onload` string.
        "export const C = (p) => <img {...{ onload: p.s }} />;",
        "export const C = (p) => <body {...{ onload: p.s }} />;",
        // The Navigation API.
        "export const f = (u) => navigation.navigate(u);",
        "export const f = (u) => window.navigation.navigate(u, { history: \"push\" });",
        "export const f = (w, u) => w.navigation.navigate(u);",
        // Node's evaluator.
        "export const f = () => process.getBuiltinModule(\"vm\");",
        "export const f = () => process.getBuiltinModule(\"node:vm\").runInThisContext(\"1\");",
        "export const f = (m) => process.getBuiltinModule(m);",
        "import vm from \"node:vm\"; export const f = (s) => vm.runInThisContext(s);",
        "import { runInThisContext } from \"vm\"; export const f = (s) => runInThisContext(s);",
        "export { runInThisContext } from \"vm\";",
        "export const f = (s) => require(\"vm\").runInThisContext(s);",
        "export const f = async (s) => (await import(\"node:vm\")).runInThisContext(s);",
        // G6: a URL's scheme written.
        "export const f = (a) => { a.protocol = \"javascript\"; a.click(); };",
        "export const f = (a) => { a.protocol = \"JavaScript\"; };",
        "export const f = (a) => { a.protocol = \"java\\tscript\"; };",
        "export const f = (a, p) => { a.protocol = p; };",
        "export const f = (a, p) => { a[\"proto\" + \"col\"] = p; };",
        "export const f = (a, p) => { [a.protocol] = [p]; };",
        "export const f = (a) => Object.assign(a, { protocol: \"javascript\" });",
        "export const f = (a, p) => Object.assign(a, { protocol: p });",
        "export const C = () => <a prop:protocol=\"javascript\" />;",
        "export const C = (p) => <a prop:protocol={p.s} />;",
        "export const C = (p) => <a {...{ \"prop:protocol\": p.s }} />;",
        "import { setProperty } from \"@solidjs/web\"; export const f = (a) => setProperty(a, \"protocol\", \"javascript\");",
        // An `<object>`'s `data`.
        "export const C = (p) => <object data={p.d} />;",
        "export const C = (p) => <object attr:data={p.d} />;",
        "export const f = (o, s) => { o.data = s; };",
        "export const f = (o, s) => Object.assign(o, { data: s });",
        "export const f = (o, s) => o.setAttribute(\"data\", s);",
        // A getter source.
        "export const f = (el, s) => Object.assign(el, { get innerHTML() { return s; } });",
        "export const f = (el, s) => Object.assign(el, { ...s, innerHTML: \"\" });",
        "export const f = (el, s) => Object.assign(el, { get href() { return s; } });",
        "export const f = (el, s) => Object.assign(el, { set textContent(v) {} });",
    ]
    .iter()
    .map(|row| (*row, Opaque))
    .collect();
    check(&opaque, find);
    let patch = [
        "export const f = (k, f) => { const pairs = [[k, f]]; return Object.fromEntries(pairs); };",
        "export const f = (k, f) => { const pair = [k, f]; return Object.fromEntries([pair]); };",
        "export const f = (ks, f) => Object.fromEntries(ks.map((k) => [k, f]));",
        "export const f = (ks, f) => { const pairs = ks.map((k) => [k, f]); return Object.fromEntries(pairs); };",
        "export const f = (ks, f) => Object.fromEntries(new Map(ks.flatMap((k) => [[k, f]])));",
        "export const f = (ks, f) => Object.fromEntries(Array.from(ks, (k) => [k, f]));",
        "export const f = (xs) => Object.groupBy(xs, (x) => x.k);",
    ];
    for group in [Timer, Listener, Builtin::Conversions, Builtin::Error] {
        let rows: Vec<(&str, Not)> = patch.iter().map(|row| (*row, Intact(group))).collect();
        check(&rows, find);
    }
    intact_twins(&[
        // A component's `open` read, or a holder never called with a URL.
        "export const C = (props) => <div>{props.open ? \"a\" : \"b\"}</div>;",
        "export const f = (p) => { const o = p.open; return o; };",
        "export const Menu = ({ open, setOpen }) => <div onClick={() => setOpen(!open)}>{open ? 1 : 0}</div>;",
        "export const f = (p) => { const { open } = p; open(); };",
        "export const f = (p) => { const { open } = p; open(\"/home\"); };",
        "export const f = (p) => { const { opened } = p; opened(p.u); };",
        // Entries the module does not build: an unseen value's.
        "export const f = (entries) => Object.fromEntries(entries);",
        "export const f = (form) => Object.fromEntries(new FormData(form));",
        "export const f = (xs, by) => Object.groupBy(xs, by);",
        "export const f = (k, h) => ({ [`data-${k}`]: h, [`prop:x${k}`]: h });",
        "export const f = (u) => router.navigate(u);",
        "export const f = () => navigation.navigate(\"/home\");",
        "export const f = () => process.getBuiltinModule(\"fs\");",
        "import { readFile } from \"node:fs\"; export const f = (p) => readFile(p);",
        "export const f = (a) => { a.protocol = \"https\"; };",
        "export const f = (a) => { a.protocol = \"https:\"; };",
        "export const C = () => <a prop:protocol=\"https\" />;",
        "export const C = (p) => <a protocol={p.s} />;",
        "export const C = () => <object data=\"/movie.swf\" />;",
        "export const f = (s) => { s.data = 5; };",
        "export const f = (f) => { const o = {}; o.data = f; o.href = f; return o.data; };",
        "export const f = (s) => ({ get innerHTML() { return s; } });",
        "export const f = (s) => Object.assign({}, { get innerHTML() { return s; } });",
    ]);
}

/// Review of `fix/f4-holes-314-283-348`: a fresh literal's navigation is exempt only while
/// the literal is not spread onto an element (Solid's `assignProp` writes it there);
/// Solid's web namespace destructured or read by a spelled computed key; `ssr` and
/// `ssrElementAttribute`; props an arrow returns; `ssrElement` of an unspelled tag; Node's
/// `vm` by `export *`, by any call given its specifier, or `require` of one not spelled.
#[test]
fn review_f4_holes_followups() {
    let rows: Vec<(&str, Not)> = [
        "export const f = (p) => { const o = {}; o.href = p.u; return <a {...o} />; };",
        "export const f = (p) => { const o = []; o.src = p.u; return <iframe {...o} />; };",
        "import { spread } from \"@solidjs/web\"; export const f = (el, p) => { const o = {}; o.href = p.u; spread(el, o); };",
        "export const f = (p) => { const o = {}; o.href = p.u; const q = o; return <a {...q} />; };",
        "export const f = (p) => { const o = {}; o[\"href\"] = p.u; return <a {...{ ...o }} />; };",
        "export const o = {}; export const f = (p) => { o.href = p.u; };",
        "import * as web from \"@solidjs/web\"; export const f = (el, s) => { const { spread } = web; spread(el, { onclick: s }); };",
        "import * as web from \"@solidjs/web\"; export const f = (el, s) => { const { setAttribute: set } = web; set(el, \"onclick\", s); };",
        "import * as web from \"@solidjs/web\"; export const f = (el, s) => web[\"spread\"](el, { onclick: s });",
        "import { ssr } from \"@solidjs/web\"; export const f = (s) => ssr([\"<div>\", \"</div>\"], s);",
        "import { ssr } from \"@solidjs/web\"; export const f = (s) => ssr(s);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr(\"<img src=x onerror=go()>\");",
        "import { ssrElementAttribute } from \"@solidjs/web\"; export const f = (s) => ssrElementAttribute(\"onclick\", s);",
        "import { ssrElement } from \"@solidjs/web\"; export const f = (t, s) => ssrElement(t, {}, s);",
        "import { ssrElement } from \"@solidjs/web\"; export const f = (s) => ssrElement(\"img\", () => ({ onerror: s }));",
        "import { spread } from \"@solidjs/web\"; export const f = (el, s) => spread(el, () => ({ onclick: s }));",
        "export * from \"vm\";",
        "export * as vm from \"node:vm\";",
        "const vm = module.require(\"vm\"); export const x = 1;",
        "import { createRequire } from \"module\"; const vm = createRequire(import.meta.url)(\"node:vm\"); export const x = 1;",
        "const r = require; const vm = r(\"vm\"); export const x = 1;",
        "const vm = require(\"v\" + \"m\"); export const x = 1;",
        "export const load = (m) => require(m);",
    ]
    .iter()
    .map(|row| (*row, Every))
    .collect();
    check(&rows, find);
    intact_twins(&[
        "export const f = (p) => { const o = {}; o.href = p.u; return <a title={o.href} />; };",
        "export const f = (p) => { const o = {}; o.href = \"/x\"; return <a {...o} />; };",
        "export const f = (p) => { const o = { a: 1 }; o.href = p.u; return [o.a, o[\"href\"]]; };",
        "import { spread } from \"@solidjs/web\"; export const f = (el, p) => { const o = {}; o.title = p.u; spread(el, o); };",
        "import * as web from \"@solidjs/web\"; export const f = (el, s) => { const { spread } = web; spread(el, { title: s }); };",
        "import * as web from \"@solidjs/web\"; export const f = (el, s) => web[\"spread\"](el, { title: s });",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr(\"<!DOCTYPE html>\");",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<div>\", \"</div>\"]);",
        "import { ssrElementAttribute } from \"@solidjs/web\"; export const f = (s) => ssrElementAttribute(\"title\", s);",
        "import { ssrElement } from \"@solidjs/web\"; export const f = (s) => ssrElement(\"img\", () => ({ alt: s }));",
        "export * from \"./vm\";",
        "const fs = require(\"fs\"); export const x = 1;",
    ]);
    // Node's `vm` reached: the DOM globals stay judged by the strings the module spells only
    // where every use of it runs one (`vm.runInThisContext(s)` may install `document`).
    let document = |source: &str| find(source).dom_global_intact("document");
    for source in [
        "import vm from \"node:vm\"; export const f = (s) => vm.runInThisContext(s);",
        "import * as vm from \"vm\"; export const f = (s) => new vm.Script(s).runInThisContext();",
        "import { runInThisContext } from \"vm\"; export const f = (s) => runInThisContext(s);",
        "import { runInThisContext } from \"vm\"; export const run = runInThisContext;",
        "import vm from \"vm\"; export const f = (s) => { const run = vm.runInThisContext; run(s); };",
        "export const f = (s) => require(\"vm\").runInThisContext(s);",
        "export const f = async (s) => (await import(\"node:vm\")).runInThisContext(s);",
        "export const f = (s) => process.getBuiltinModule(\"vm\").runInThisContext(s);",
        "export const load = (m) => require(m);",
    ] {
        assert!(!document(source), "document installed expected:\n{source}");
    }
    for source in [
        "import vm from \"node:vm\"; vm.runInThisContext(\"globalThis.documen = {}\");",
        "import * as vm from \"vm\"; new vm.Script(\"1 + 1\").runInThisContext();",
        "export { runInThisContext } from \"vm\";",
    ] {
        assert!(document(source), "document intact expected:\n{source}");
    }
}

/// #350 review: a listener of a legacy mutation event (`DOMAttrModified`, `DOMNodeInserted`, ...)
/// observes the DOM's writes synchronously, in order, with no built-in patched: an observer
/// like a `MutationObserver` (route 7), named in a string or a JSX `on:` attribute. Other event
/// names stay intact.
#[test]
fn a_mutation_event_is_an_observer() {
    check(
        &[
            (
                "document.addEventListener(\"DOMAttrModified\", (e) => log(e.attrName));",
                Intact(Dom),
            ),
            (
                "document.addEventListener(\"DOMNodeInserted\", f);",
                Intact(Dom),
            ),
            (
                "document.addEventListener(\"DOMNodeInsertedIntoDocument\", f, true);",
                Intact(Dom),
            ),
            (
                "document.addEventListener(\"DOMNodeRemoved\", f);",
                Intact(Dom),
            ),
            (
                "document.addEventListener(\"DOMSubtreeModified\", f);",
                Intact(Dom),
            ),
            (
                "document.addEventListener(\"DOMCharacterDataModified\", f);",
                Intact(Dom),
            ),
            (
                "export const A = () => <div on:DOMSubtreeModified={f}><p /></div>;",
                Intact(Dom),
            ),
        ],
        find,
    );
    twins(
        Dom,
        &[
            "document.addEventListener(\"DOMContentLoaded\", f);",
            "export const A = () => <div on:click={f}><p /></div>;",
        ],
    );
}

/// #348, what #342's follow-ups left (twins: `reviews/f4-348-probes/`, Chromium 159, jsdom 26,
/// Node 26). `open` through an alias of a binding that holds it (`o.call(document, u,
/// "_self", "")` runs a `javascript:` URL, Chromium), and the global `document`'s `open` held
/// other than called (`run(document.open, u)`: another function may call it so, Chromium); a
/// JSX spread or Solid's `spread` of a `const` holding an object literal, judged as the literal
/// written in place, with the `on…` members and the keys the module does not spell written on
/// it (`setAttribute("onclick", s)`, then a click, runs `s`: jsdom, Chromium); Node's
/// `Module#_compile` (runs its string: Node 26); a character reference in the markup
/// `template` or `ssr` is given, decoded as the HTML parser does (`java&#x73;cript:` is a
/// `javascript:` URL a click runs: Chromium, jsdom; a reference the decoder does not know,
/// `&colon;`, may be any character); a namespace of Solid's web module held (as a helper
/// held is); and `Object.fromEntries` given pairs pushed, filtered, concatenated, spread or
/// reduced.
///
/// Left, each with its twin: `navigation.navigate` through an alias (Chromium 159 throws
/// `NotSupportedError` for a `javascript:` URL: no code runs) and a `<meta http-equiv=refresh>`
/// written through a spread, `attr:`, `prop:`, `<Dynamic>` or the DOM (Chromium refuses to
/// refresh to a `javascript:` URL); an `open` read off a receiver the module cannot tell and
/// passed on (`setOpen(props.open)`: a component's flag, 14 corpus modules pass one).
#[test]
fn follow_ups_of_348() {
    let opaque: Vec<(&str, Not)> = [
        // `open` through an alias chain, in either order.
        "export const f = (d, u) => { const o = d.open; const o2 = o; o2(u, \"\", \"\"); };",
        "export const f = (d, u) => { const o = d.open; let o2; o2 = o; o2.call(d, u, \"\", \"\"); };",
        "function g(u) { const o2 = o; o2.call(document, u, \"_self\", \"\"); }\nconst o = document.open;\nexport { g };",
        // The global `document`'s `open` held, then passed on.
        "export const f = (u) => run(document.open, u);",
        "export const f = (u) => { const o = document.open; run(o, u); };",
        "export const f = (u) => { const { open } = document; run(open, u); };",
        "export const f = (u) => { const o = window.document.open; run(o, u); };",
        "export const f = (u) => { const o = document.open; const o2 = o; return [o2, u]; };",
        "export const f = () => document.open;",
        // A spread of a `const` holding an object literal.
        "export const C = (p) => { const o = { innerHTML: p.s }; return <div {...o} />; };",
        "export const C = (p) => { const o = { onload: p.s }; return <img {...o} />; };",
        "export const C = (p) => { const o = { href: p.s }; return <a {...o} />; };",
        "export const C = () => { const o = { onclick: \"go()\" }; const q = o; return <div {...q} />; };",
        "const o = { srcdoc: \"<script>go()</scr\" + \"ipt>\" }; export const C = () => <iframe {...o} />;",
        "import { spread } from \"@solidjs/web\"; export const f = (el, s) => { const o = { onclick: s }; spread(el, o); };",
        "export const C = (p) => { const o = {}; o.onload = p.s; return <img {...o} />; };",
        "export const C = (p) => { const o = {}; o[p.k] = p.s; return <img {...o} />; };",
        "export const C = (p) => { const o = { a: 1 }; o[\"on\" + \"click\"] = p.s; return <div {...o} />; };",
        // Node's `Module#_compile`.
        "import Module from \"node:module\"; export const f = (s) => new Module(\"x\")._compile(s, \"x.js\");",
        "export const f = (m, s) => m._compile(s, \"x.js\");",
        "export const f = (s) => module._compile(s, \"x.js\");",
        "export const f = (m) => { const { _compile } = m; return _compile; };",
        "export const f = (m, s) => m[\"_com\" + \"pile\"](s, \"x\");",
        // A character reference in `template`'s or `ssr`'s markup.
        "import { template } from \"@solidjs/web\"; export const t = template(\"<a href=java&#x73;cript:go()>x</a>\");",
        "import { template } from \"@solidjs/web\"; export const t = template(\"<a href=\\\"java&#X73;cript:go()\\\">x</a>\");",
        "import { template } from \"@solidjs/web\"; export const t = template(\"<a href=java&#115cript:go()>x</a>\");",
        "import { template } from \"@solidjs/web\"; export const t = template(\"<a href=javascript&colon;go()>x</a>\");",
        "import { template } from \"@solidjs/web\"; export const t = template(\"<a href=java&Tab;script:go()>x</a>\");",
        "import { template } from \"@solidjs/web\"; export const t = template(`<a href=\"java&#x0073;cript:go()\">x</a>`);",
        "import * as web from \"@solidjs/web\"; export const t = web.template(\"<a href=java&#x73;cript:go()>x</a>\");",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr(\"<a href=java&#x73;cript:go()>x</a>\");",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a href=java&#x73;cript:go()>x</a>\"]);",
        // A namespace of Solid's web module held.
        "import * as web from \"@solidjs/web\"; export { web };",
        "import * as web from \"solid-js/web\"; export const w = web;",
        "import * as web from \"@solidjs/web\"; run(web);",
        "import * as web from \"@solidjs/web\"; export const s = web.spread;",
        "import * as web from \"@solidjs/web\"; run(web.setAttribute);",
        "import * as web from \"@solidjs/web\"; export const f = () => { const { ...rest } = web; return rest; };",
    ]
    .iter()
    .map(|row| (*row, Opaque))
    .collect();
    check(&opaque, find);
    let patch = [
        "export const f = (k, f) => { const pairs = []; pairs.push([k, f]); return Object.fromEntries(pairs); };",
        "export const f = (k, f) => { const pairs = [[\"a\", 1]]; pairs.unshift([k, f]); return Object.fromEntries(pairs); };",
        "export const f = (k, f) => { const pairs = []; pairs.splice(0, 0, [k, f]); return Object.fromEntries(pairs); };",
        "export const f = (k, f, i) => { const pairs = [[\"a\", 1]]; pairs[i] = [k, f]; return Object.fromEntries(pairs); };",
        "export const f = (k, f) => Object.fromEntries([[k, f]].filter(Boolean));",
        "export const f = (k, f) => Object.fromEntries([[\"a\", 1]].concat([[k, f]]));",
        "export const f = (ks, f) => Object.fromEntries(ks.reduce((a, k) => [...a, [k, f]], []));",
        "export const f = (k, f) => { const pairs = [[k, f]]; return Object.fromEntries([...pairs]); };",
        "export const f = (k, f) => { const pairs = [[k, f]]; return Object.fromEntries(pairs.slice()); };",
        "export const f = (k, f) => Object.fromEntries(new Map([...[[k, f]]]));",
    ];
    for group in [Timer, Listener, Builtin::Conversions, Builtin::Error] {
        let rows: Vec<(&str, Not)> = patch.iter().map(|row| (*row, Intact(group))).collect();
        check(&rows, find);
    }
    intact_twins(&[
        // A component's `open` flag passed on, or `document.open` called.
        "export const C = (props) => { setOpen(props.open); return null; };",
        "export const f = (d, u) => { const o = d.open; const o2 = o; return o2 ? 1 : 0; };",
        "export const f = () => { document.open(); document.close(); };",
        "export const f = () => { const o = document.open; o.call(document); };",
        // A spread of a `const` literal whose keys write no code.
        "export const C = (p) => { const o = { class: \"a\", title: p.t, onClick: p.f }; return <div {...o} />; };",
        "export const C = (p) => { const o = {}; o.title = p.t; o.onClick = p.f; return <div {...o} />; };",
        "export const C = (p) => { const o = { href: \"/home\" }; return <a {...o} />; };",
        "export const C = (p) => { const o = { onclick: () => p.go() }; return <div {...o} />; };",
        // Not `_compile`.
        "export const f = (c, s) => c.compile(s);",
        "export const f = (s) => compile(s);",
        // References the parser decodes to text that runs nothing.
        "import { template } from \"@solidjs/web\"; export const t = template(\"<p>&nbsp;&amp;&lt;b&gt;</p>\");",
        "import { template } from \"@solidjs/web\"; export const t = template(\"<a href=\\\"/x?a=1&amp;b=2\\\">x</a>\");",
        "import { template } from \"@solidjs/web\"; export const t = template(\"<p>&#8230;</p>\");",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>a &amp; b\", \"</p>\"]);",
        // The namespace read for a member, called, or destructured.
        "import * as web from \"@solidjs/web\"; export const f = (el) => web.render(() => null, el);",
        "import * as web from \"@solidjs/web\"; export const s = web.isServer;",
        "import * as web from \"@solidjs/web\"; export const f = (el, s) => { const { spread } = web; spread(el, { title: s }); };",
        "import * as web from \"@solidjs/web\"; export const f = (el, s) => web.spread(el, { title: s });",
        "export * as web from \"@solidjs/web\";",
        "export * from \"@solidjs/web\";",
        // Entries the module does not build, or pairs of spelled keys.
        "export const f = (entries) => Object.fromEntries(entries.filter(Boolean));",
        "export const f = (entries) => Object.fromEntries([...entries]);",
        "export const f = () => { const pairs = [[\"a\", 1]]; pairs.push([\"b\", 2]); return Object.fromEntries(pairs); };",
        "export const f = (xs) => { const ys = []; ys.push(xs); return ys; };",
    ]);
}

/// Review of #348: a character reference split across two of `ssr`'s strings (twin:
/// `reviews/f4-ssr-split-probes/ssr-split.mjs`, @solidjs/web 2.0.4's server `ssr`, then
/// Chromium 159 parses the markup and clicks the link). A hole between them is joined in raw:
/// `""`, `null`, `undefined`, `false` or an escaped `""` completes `java&#x` + `73;cript:` into
/// a `javascript:` URL that runs (any hole is code, as a tagged call is). Given one argument,
/// `ssr` keeps its strings apart: rendered alone they are joined with `,` (`java&#x,73;cript:`
/// is no URL a click runs), and as another `ssr`'s hole only the first is emitted, the markup
/// after it appended: a string that ends inside a tag, a comment or a raw text element may be
/// completed by whatever follows (`<a href="java&#x` then `73;cript:go()">`), so it is code.
#[test]
fn ssr_strings_split_a_reference() {
    let opaque: Vec<(&str, Not)> = [
        // A hole between the two halves.
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a href=\\\"java&#x\", \"73;cript:go()\\\">x</a>\"], \"\");",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a href=\\\"java&#x\", \"73;cript:go()\\\">x</a>\"], null);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a href=\\\"java&#x\", \"73;cript:go()\\\">x</a>\"], undefined);",
        "import { ssr, escape } from \"@solidjs/web\"; export const f = (s) => ssr([\"<a href=\\\"java&#x\", \"73;cript:go()\\\">x</a>\"], escape(s, true));",
        "import { ssr } from \"solid-js/web\"; export const t = ssr([\"<a href=\\\"javascript&co\", \"lon;go()\\\">x</a>\"], false);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a href=\\\"java&#x\", \"73;cript:go()\\\">x</a>\"], ...[]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr`<a href=\"java&#x${\"\"}73;cript:go()\">x</a>`;",
        "import { ssr } from \"@solidjs/web\"; export const f = (v) => ssr`<a href=\"java&#x${v}73;cript:go()\">x</a>`;",
        "import * as web from \"@solidjs/web\"; export const t = web.ssr([\"<a href=\\\"java&#x\", \"73;cript:go()\\\">x</a>\"], \"\");",
        // Strings the module holds in a binding.
        "import { ssr } from \"@solidjs/web\"; const s = [\"<a href=\\\"java&#x\", \"73;cript:go()\\\">x</a>\"]; export const t = ssr(s);",
        // One argument: a string ending inside a tag, an attribute, a comment or a raw text
        // element, which the markup after it may complete.
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a href=\\\"java&#x\", \"</p>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr(\"<a href=\\\"java&#x\");",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a href=java&#x\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a href='java\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<a title=\\\">\\\" href=\\\"\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>x</p><a \"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>x</p><\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<!-- x\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<svg><![CDATA[ >\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>x</p><STYLE>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<noscript>x</p>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>a</p>\", \"<iframe x=1>\"]);",
        // The tokenizer's own ends: a comment closed by `--!>`, a `<style>` inside `<svg>`
        // (markup there), a script's `<!--` (its end tag escaped), an end tag's attribute.
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<!-- --!><a href=\\\"-->\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<svg><style><a href=\\\"</style>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<script><!--<script></script>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p></p x=\\\">\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>x</p><textarea>a</textareax>\"]);",
        // An open `<svg>` or `<math>` keeps the markup after it foreign: compiled JSX's raw
        // `<style>` text is tags there, its `<img>` an HTML one whose `onerror` runs (Chromium
        // 159, `reviews/f4-ssr-split-probes/ssr-open-foreign.mjs`). Any such start tag, closed
        // or not, is taken as code; and `<plaintext>`, which never ends.
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<svg>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr(\"<p>a</p><MATH>\");",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>a</p>\", \"<Svg/><path></svg>\"]);",
        "import { ssr } from \"@solidjs/web\"; const t = ssr([\"<svg>\"]); export const C = () => <div>{t}<style>{\"<img src=x onerror=go()>\"}</style></div>;",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<plaintext></plaintext>\"]);",
    ]
    .iter()
    .map(|row| (*row, Opaque))
    .collect();
    check(&opaque, find);
    intact_twins(&[
        // One argument: the strings never meet (`,` or the first alone), each closed.
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>java&#x\", \"73;cript:go()</p>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p title='a>b'>java&co\", \"lon;go()</p>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>a</p><!-- c -->\", \"<style>p{}</style><b>&#x\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr(\"<!DOCTYPE html>\");",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>a &amp; b\", \"</p>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<!---->a<!-->b<!--->c<p a=b\\\"c>d</p>\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"1 < 2 <3 </ x><?y?><textarea>a</TEXTAREA >\"]);",
        "import { ssr } from \"@solidjs/web\"; export const t = ssr([\"<p>a</p></svg><svgx></math>\"]);",
    ]);
}

#[test]
fn solid_web_namespace_typeof_does_not_pass_it_on() {
    intact_twins(&[
        "import * as web from \"@solidjs/web\"; export const t = typeof web;",
        "import * as web from \"solid-js/web\"; export const t = typeof (web as object);",
    ]);
    check(
        &[(
            "import * as web from \"@solidjs/web\"; export const t = [typeof web, web];",
            Opaque,
        )],
        find,
    );
}

#[test]
fn document_open_test_does_not_pass_it_on() {
    intact_twins(&[
        "export const t = typeof document.open;",
        "export const t = !!document.open;",
        "export const t = typeof document[\"open\"];",
    ]);
    check(
        &[
            (
                "export const t = [typeof document.open, document.open];",
                Opaque,
            ),
            ("export const t = +document.open;", Opaque),
            ("export const t = typeof document.open.valueOf();", Opaque),
        ],
        find,
    );
}

#[test]
fn own_compile_method_on_an_inline_literal() {
    intact_twins(&[
        "export const f = () => ({ _compile() {} })._compile();",
        "export const f = () => ({ _compile() {} })[\"_compile\"]();",
        "export class A { _compile() {} }",
    ]);
    check(
        &[
            (
                "export const f = (p, s) => ({ __proto__: p })._compile(s);",
                Opaque,
            ),
            (
                "export const f = (p, s) => ({ _compile() {}, ...p })._compile(s);",
                Opaque,
            ),
            (
                "export const f = (p, s) => ({ get _compile() { return p.f; } })._compile(s);",
                Opaque,
            ),
            (
                "export class A { _compile() {} run(s) { this._compile(s); } }",
                Opaque,
            ),
        ],
        find,
    );
}

/// Review of #348: a `let` literal's later keys, and every key written on a spread literal
/// judged as the spread writes it (Solid 2.0.4's `assignProp`: `prop:X` is `node[X] = v`,
/// `xlink:href` a navigating attribute); a namespace of Solid's web module read for a JSX
/// component (`<web.Portal>`, `<web.Dynamic>`: 2 solid-devtools corpus modules) or in a type
/// is not held.
#[test]
fn review_of_348() {
    let opaque: Vec<(&str, Not)> = [
        "export const C = (p) => { let o = {}; o.onclick = p.s; return <div {...o} />; };",
        "export const C = (p) => { const o = {}; o[\"prop:innerHTML\"] = p.s; return <div {...o} />; };",
        "export const C = (p) => { const o = {}; o[\"prop:href\"] = p.s; return <a {...o} />; };",
        "export const C = (p) => { const o = {}; o[\"xlink:href\"] = p.s; return <a {...o} />; };",
        "import { spread } from \"@solidjs/web\"; export const f = (el, s) => { const o = {}; o[\"prop:outerHTML\"] = s; spread(el, o); };",
        "import * as web from \"@solidjs/web\"; export const C = () => <web.template />;",
    ]
    .iter()
    .map(|row| (*row, Opaque))
    .collect();
    check(&opaque, find);
    intact_twins(&[
        "export const C = (p) => { let o = {}; o.onClick = p.f; o.title = p.t; return <div {...o} />; };",
        "export const C = (p) => { const o = {}; o[\"prop:value\"] = p.v; o[\"attr:onclick\"] = p.s; return <input {...o} />; };",
        "import * as web from \"@solidjs/web\"; export const C = (p) => <web.Portal mount={p.m}><web.Dynamic component={p.c} /></web.Portal>;",
        "import * as web from \"@solidjs/web\"; export type R = typeof web.render;",
        "import * as web from \"@solidjs/web\"; export const f = (x: typeof web) => x;",
    ]);
}

/// Review of the F4 precision follow-ups: an exemption reaches only the shape it names. A
/// namespace or `document.open` nested in a `typeof` or `!` operand that passes it on stays
/// held, and an inline literal's final method exempts `_compile` only when that method is
/// `_compile` itself.
#[test]
fn review_of_f4_precision() {
    intact_twins(&[
        "import * as web from \"@solidjs/web\"; export const t = `${typeof web}`;",
        "export const t = !(c ? document.open : 0);",
        "export const t = !(c || document.open);",
        "export const t = !(0, document.open);",
        "export const t = !document?.open;",
        "export const f = (p, s) => ({ ...p, __proto__: p, _compile() {} })._compile(s);",
        "export const f = (s) => ({ [\"_compile\"]() {} })?._compile(s);",
    ]);
    check(
        &[
            (
                "import * as web from \"@solidjs/web\"; export const t = typeof web === \"object\" && run(web);",
                Opaque,
            ),
            (
                "import * as web from \"@solidjs/web\"; export const t = `${typeof web}${web}`;",
                Opaque,
            ),
            (
                "import * as web from \"@solidjs/web\"; export const t = typeof run(web);",
                Opaque,
            ),
            (
                "import * as web from \"@solidjs/web\"; export const t = typeof (x = web);",
                Opaque,
            ),
            (
                "import * as web from \"@solidjs/web\"; export const t = typeof (c ? web : 0);",
                Opaque,
            ),
            (
                "let x; export const t = !!(x = document.open); x(u, 1, 2);",
                Opaque,
            ),
            (
                "export const t = !!document.open.call(document, u, 1, 2);",
                Opaque,
            ),
            ("export const t = !document?.open(u, 1, 2);", Opaque),
            ("export const t = !((x) => x)(document.open);", Opaque),
            (
                "export const t = typeof (c ? document.open : run(document.open));",
                Opaque,
            ),
            ("export const t = void document.open;", Opaque),
            ("export const f = (s) => ({ f() {} })._compile(s);", Opaque),
            (
                "export const f = (p, s) => ({ _compile() {}, _compile: p })._compile(s);",
                Opaque,
            ),
            (
                "export const f = (p, s) => ({ _compile() {}, __proto__: p })._compile(s);",
                Opaque,
            ),
            (
                "export const f = (p, s) => ({ set _compile(v) {} })._compile(s);",
                Opaque,
            ),
            (
                "export const f = (p, s) => ({ _compile: p })._compile(s);",
                Opaque,
            ),
            (
                "export const f = (p, s) => ({ __proto__: p, _compile(s) { return super._compile(s); } })._compile(s);",
                Opaque,
            ),
            (
                "export const f = (p, s) => Object.assign({ _compile() {} }, p)._compile(s);",
                Opaque,
            ),
        ],
        find,
    );
}

/// #232 part A: `innerHTML` or `textContent` spelled in place as text with no `<` and no `&`, on
/// a native element whose content is not code (not `script`, not `style`), writes that text and
/// nothing else: no code. Anything else stays opaque: a value not spelled in place, markup, a
/// character reference (it may decode to `<`), a `<script>` or `<style>`, a custom element, a
/// component's prop, `prop:innerHTML`, `outerHTML`.
#[test]
fn markup_free_text_in_innerhtml_is_no_code() {
    for source in [
        "export const A = () => <p innerHTML=\"Hello\" />;",
        "export const A = () => <p innerHTML={\"Hello\"} />;",
        "export const A = () => <p innerHTML={`Hello world`} />;",
        "export const A = () => <div innerHTML=\"a > b\" />;",
        "export const A = () => <p textContent=\"Hi\" />;",
        "export const A = () => <p innerHTML={5} />;",
        "export const A = () => <p innerHTML={(1e21)} />;",
        "export const A = () => <p innerHTML={-1.5} />;",
        "export const A = () => <p textContent={\"Hi\"} />;",
        "export const A = () => <template innerHTML=\"x\" />;",
    ] {
        assert!(all_intact(source), "every group intact expected:\n{source}");
    }
    check(
        &[
            (
                "export const A = () => <p innerHTML=\"<b>x</b>\" />;",
                Opaque,
            ),
            ("export const A = () => <p innerHTML=\"&lt;b>\" />;", Opaque),
            (
                "export const A = () => <p innerHTML={\"&lt;img>\"} />;",
                Opaque,
            ),
            ("export const A = () => <p innerHTML={html} />;", Opaque),
            ("export const A = () => <p innerHTML={5n} />;", Opaque),
            (
                "const t = \"Hello\"; export const A = () => <p innerHTML={t} />;",
                Opaque,
            ),
            ("export const A = () => <p innerHTML={`a${b}`} />;", Opaque),
            (
                "export const A = () => <style innerHTML=\"p{}\" />;",
                Opaque,
            ),
            (
                "export const A = () => <style textContent=\"x\" />;",
                Opaque,
            ),
            ("export const A = () => <x-a innerHTML=\"x\" />;", Opaque),
            ("export const A = () => <A innerHTML=\"x\" />;", Opaque),
            ("export const A = () => <p prop:innerHTML=\"x\" />;", Opaque),
            ("export const A = () => <p outerHTML=\"x\" />;", Opaque),
            ("export const A = () => <p innerhtml=\"x\" />;", Opaque),
            (
                "export const A = () => <p {...{ innerHTML: \"x\" }} />;",
                Opaque,
            ),
            ("export const A = () => <p textContent={t} />;", Opaque),
            // Review (opus-232): Solid's compiler emits a JSX attribute's string as a JS
            // string, so a backslash escape in it decodes there (`_el$.innerHTML = "<img …>"`).
            (
                "export const A = () => <p innerHTML=\"\\x3cimg src=x onerror=alert(1)\\x3e\" />;",
                Opaque,
            ),
            (
                "export const A = () => <p innerHTML=\"\\u003cb\\u003ex\" />;",
                Opaque,
            ),
        ],
        find,
    );
}

/// Review 3 of lane B, F2: a number key through TypeScript's runtime-free wrappers names no
/// built-in, written as read (`o[0 as const] ||= 1`).
#[test]
fn a_wrapped_number_key_names_no_built_in_review3_f2() {
    for source in [
        "const [w] = f(); w[0 as const] = 1;",
        "const [w] = f(); w[0 as const] ||= 1;",
        "const [w] = f(); w[0 satisfies number]++;",
        "const [w] = f(); delete w[1!];",
    ] {
        assert!(all_intact(source), "intact expected:\n{source}");
    }
}
