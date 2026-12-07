//! `solid/components-return-once`'s dead forms (#260, ruling M), shared by its rule tests
//! (`solid_check/tests/components_return_once.rs`) and its runtime proof
//! (`solid_equiv/tests/components_return_once.rs`): one table, so the two never drift.

/// The probe of [`DEAD_FORMS`]: `C` returns early under a signal `App` writes (`EARLY`, the
/// `if` holding `SITE` then the reported `return`). `BODY` is the component's code around
/// `EARLY` (before it when it does not name it), `IN` the code in the `if` before `SITE`, `APP`
/// renders `C` where it names `TAG`, `MODULE` and `POST` the module's code before `C` and at its
/// end. `SITE` and `HOST` are the runtime's reach markers (`solid_equiv`), removed here.
pub fn dead_form_probe([module, body, inside, app, post]: [&str; 5]) -> String {
    let early = format!("if (on()) {{\n    {inside}\n    SITE\n    return <b>early</b>;\n  }}");
    let body = if body.contains("EARLY") {
        body.replace("EARLY", &early)
    } else {
        format!("{body}\n  {early}")
    };
    let button = "<button onClick={() => setOn(!on())}>t</button>";
    let app = match app {
        "APP_NULL" | "APP_VOID" => {
            let first = if app == "APP_NULL" {
                "null.x"
            } else {
                "void null"
            };
            format!(
                "export const App = () => {{\n  {first};\n  return <main>TAG{button}</main>;\n}};"
            )
        }
        app => format!("export const App = () => <main>{app}{button}</main>;"),
    };
    format!(
        "// @ts-nocheck\nimport {{ createSignal, For, Match, Show, Switch }} from \"solid-js\";\nimport {{ isServer }} from \"@solidjs/web\";\nconst [on, setOn] = createSignal(true);\n{module}\nconst C = () => {{\n  {body}\n  return <i>late</i>;\n}};\n{app}\n{post}\nHOST\n"
    )
    .replace("TAG", "<C />")
}

/// #260, ruling M: reported unless the facts prove the return never runs in either build
/// (`CheckCx::dead`); silent, so never fixed, there. Each dead form beside a twin a token apart
/// that runs, reported. `solid_equiv/tests/components_return_once.rs`
/// (`dead_forms_never_return`) runs each under Solid 2.0.4. `([MODULE, BODY, IN, APP, POST]` of
/// the dead form, of the twin`)`.
pub const DEAD_FORMS: &[([&str; 5], [&str; 5])] = &[
    // S1: Solid's control flow with a literal condition, a folded path.
    (
        ["", "", "", "<Show when={false}>TAG</Show>", ""],
        ["", "", "", "<Show when={true}>TAG</Show>", ""],
    ),
    (
        ["", "", "", "{false && TAG}", ""],
        ["", "", "", "{true && TAG}", ""],
    ),
    (
        ["", "", "", "{false ? TAG : null}", ""],
        ["", "", "", "{true ? TAG : null}", ""],
    ),
    (
        [
            "",
            "",
            "",
            "<Switch><Match when={false}>TAG</Match></Switch>",
            "",
        ],
        [
            "",
            "",
            "",
            "<Switch><Match when={true}>TAG</Match></Switch>",
            "",
        ],
    ),
    // S1, the bank audit's (#260): a loop never entered.
    (
        ["", "while (false) { EARLY break; }", "", "TAG", ""],
        ["", "while (true) { EARLY break; }", "", "TAG", ""],
    ),
    (
        ["", "for (; false; ) { EARLY break; }", "", "TAG", ""],
        ["", "for (; true; ) { EARLY break; }", "", "TAG", ""],
    ),
    // S2, the bank audit's (#260): after `break label;`, a caught `throw`, a caught throwing
    // IIFE.
    (
        ["", "l: { break l; EARLY }", "", "TAG", ""],
        ["", "l: { if (false) break l; EARLY }", "", "TAG", ""],
    ),
    (
        ["", "try { throw 0; EARLY } catch {}", "", "TAG", ""],
        ["", "try { void 0; EARLY } catch {}", "", "TAG", ""],
    ),
    (
        [
            "",
            "try { (() => { throw 0; })(); EARLY } catch {}",
            "",
            "TAG",
            "",
        ],
        [
            "",
            "try { (() => { void 0; })(); EARLY } catch {}",
            "",
            "TAG",
            "",
        ],
    ),
    // S2: after a certain throw in the component, inside the branch, in a helper it calls, in
    // its parent.
    (
        ["", "null.x;", "", "TAG", ""],
        ["", "void null;", "", "TAG", ""],
    ),
    (
        ["", "", "null.x;", "TAG", ""],
        ["", "", "void null;", "TAG", ""],
    ),
    (
        ["", "", "throw new Error(\"x\");", "TAG", ""],
        ["", "", "if (false) throw new Error(\"x\");", "TAG", ""],
    ),
    (
        [
            "const boom = () => { throw new Error(\"x\"); };",
            "boom();",
            "",
            "TAG",
            "",
        ],
        [
            "const boom = () => { if (false) throw new Error(\"x\"); };",
            "boom();",
            "",
            "TAG",
            "",
        ],
    ),
    (["", "", "", "APP_NULL", ""], ["", "", "", "APP_VOID", ""]),
    // S3: a component nothing renders, a slot its parent never reads, an empty array's
    // callback, a function never called.
    (["", "", "", "", ""], ["", "", "", "TAG", ""]),
    (
        [
            "const Wrap = (p) => <div />;",
            "",
            "",
            "<Wrap>TAG</Wrap>",
            "",
        ],
        [
            "const Wrap = (p) => <div>{p.children}</div>;",
            "",
            "",
            "<Wrap>TAG</Wrap>",
            "",
        ],
    ),
    (
        ["", "", "", "<For each={[]}>{() => TAG}</For>", ""],
        ["", "", "", "<For each={[1]}>{() => TAG}</For>", ""],
    ),
    (
        ["const make = () => TAG;", "", "", "", ""],
        ["const make = () => TAG;", "", "", "{make()}", ""],
    ),
    // #237: a branch an `if`'s test never takes (`Evidence::taken`): a plain signal proven
    // never to change holds a literal (a setter used only where nothing runs it, writes of the
    // same literal, no setter), or every value it can take is falsy (`Calls::range`); the
    // `else` of a test always truthy; the issue's choice returned directly in the branch.
    (
        [
            "const [a, setA] = createSignal(false);\nfunction never() { setA(true); }",
            "if (a()) { EARLY }",
            "",
            "TAG",
            "",
        ],
        [
            "const [a, setA] = createSignal(true);\nfunction never() { setA(true); }",
            "if (a()) { EARLY }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "const [a, setA] = createSignal(false);\nsetTimeout(() => setA(false));",
            "if (a()) { EARLY }",
            "",
            "TAG",
            "",
        ],
        [
            "const [a, setA] = createSignal(true);\nsetTimeout(() => setA(false));",
            "if (a()) { EARLY }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(\"\"));",
            "if (a()) { EARLY }",
            "",
            "TAG",
            "",
        ],
        [
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(\"\"));",
            "if (a()) { EARLY }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "",
            "const [a] = createSignal(false);\n  if (a()) { EARLY }",
            "",
            "TAG",
            "",
        ],
        [
            "",
            "const [a] = createSignal(true);\n  if (a()) { EARLY }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "const [a, setA] = createSignal(true);\nfunction never() { setA(false); }",
            "if (a()) {} else { EARLY }",
            "",
            "TAG",
            "",
        ],
        [
            "const [a, setA] = createSignal(false);\nfunction never() { setA(false); }",
            "if (a()) {} else { EARLY }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "const [a, setA] = createSignal(false);\nfunction never() { setA(true); }",
            "if (a()) { EARLY return on() ? <s>x</s> : <u>y</u>; }",
            "",
            "TAG",
            "",
        ],
        [
            "const [a, setA] = createSignal(true);\nfunction never() { setA(true); }",
            "if (a()) { EARLY return on() ? <s>x</s> : <u>y</u>; }",
            "",
            "TAG",
            "",
        ],
    ),
    // #326: code after an `if` whose test is proven to take a branch that always leaves the
    // component (`Evidence::branch` in `always_abrupt`): no setter, `!` of one, a setter only
    // where nothing runs it, every value truthy (`Calls::range`), the `else`, in a labelled
    // block and a `case` (the list cut); twins: the literal flipped, a path that falls
    // through, a `catch` that completes, a later `case`.
    (
        [
            "",
            "const [a] = createSignal(true);\n  if (a()) return <s>x</s>;",
            "",
            "TAG",
            "",
        ],
        [
            "",
            "const [a] = createSignal(false);\n  if (a()) return <s>x</s>;",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "const [a] = createSignal(false);",
            "if (!a()) { return <s>x</s>; }",
            "",
            "TAG",
            "",
        ],
        [
            "const [a] = createSignal(true);",
            "if (!a()) { return <s>x</s>; }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "const [a, setA] = createSignal(true);\nfunction never() { setA(false); }",
            "if (a()) { if (Math.random() < 2) return <s>x</s>; else throw new Error(\"x\"); }",
            "",
            "TAG",
            "",
        ],
        [
            "const [a, setA] = createSignal(true);\nfunction never() { setA(false); }",
            "if (a()) { if (Math.random() > 2) return <s>x</s>; }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));",
            "if (a()) { try { return <s>x</s>; } finally { void 0; } }",
            "",
            "TAG",
            "",
        ],
        [
            "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(\"\"));",
            "if (a()) { try { return <s>x</s>; } finally { void 0; } }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "",
            "const [a] = createSignal(false);\n  if (a()) { void 0; } else { return <s>x</s>; }",
            "",
            "TAG",
            "",
        ],
        [
            "",
            "const [a] = createSignal(true);\n  if (a()) { void 0; } else { return <s>x</s>; }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "",
            "const [a] = createSignal(true);\n  if (a()) { try { return <s>x</s>; } catch { return <u>y</u>; } }",
            "",
            "TAG",
            "",
        ],
        [
            "",
            "const [a] = createSignal(true);\n  if (a()) { try { void 0; } catch { return <u>y</u>; } }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "",
            "const [a] = createSignal(true);\n  l: { if (a()) return <s>x</s>; EARLY }",
            "",
            "TAG",
            "",
        ],
        [
            "",
            "const [a] = createSignal(false);\n  l: { if (a()) return <s>x</s>; EARLY }",
            "",
            "TAG",
            "",
        ],
    ),
    (
        [
            "",
            "const [a] = createSignal(true);\n  switch (1) { case 1: if (a()) return <s>x</s>; EARLY }",
            "",
            "TAG",
            "",
        ],
        [
            "",
            "const [a] = createSignal(true);\n  switch (1) { case 0: if (a()) return <s>x</s>; case 1: EARLY }",
            "",
            "TAG",
            "",
        ],
    ),
];

/// Still reported, where no fact proves the return never runs in both builds, with the
/// return's runs (client DOM, SSR, hydratable SSR, hydration; `solid_equiv` checks them): a TDZ
/// read before (never at runtime here, but Vite's default build deletes the read), a sibling that
/// throws (solid-refresh may catch it), the server's alone, the client's alone, a loop over an
/// empty array literal (its iterator is not proven the built-in), a module that throws at load
/// where no bundler is attested (`a_module_that_throws_at_load`).
pub const STILL_REPORTED: &[([&str; 5], [bool; 4])] = &[
    (
        ["", "later;\n  const later = 1;", "", "TAG", ""],
        [false; 4],
    ),
    (
        [
            "const Boom = () => { throw new Error(\"x\"); };",
            "",
            "",
            "<Boom />TAG",
            "",
        ],
        [false; 4],
    ),
    (
        ["", "", "", "{isServer ? TAG : null}", ""],
        [false, true, true, false],
    ),
    (
        ["", "", "", "{!isServer ? TAG : null}", ""],
        [true, false, false, true],
    ),
    (
        ["", "for (const _ of []) { EARLY }", "", "TAG", ""],
        [false; 4],
    ),
    (["", "", "", "TAG", "null.x;"], [false; 4]),
    (["", "", "", "{[C].map((F) => <F />)}", ""], [true; 4]),
];
