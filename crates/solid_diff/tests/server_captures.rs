//! The server-function capture check (`solid_semantic::server::captures`), through
//! `transformDirectives` in both modes: what a server function may read where it is extracted
//! to, and what it may not. Each accepted case was executed under Solid 2.0.4 as emitted
//! (`registerServerReference` at module top level) and behaves as it did in place; each
//! rejected one fails there.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

/// The outcome in `mode`: the output and how many functions were extracted, or the error.
fn compile(source: &str, mode: &str) -> Result<(String, usize), String> {
    let options = TransformDirectivesOptions {
        filename: Some("/app/src/module.ts".into()),
        root: Some("/app".into()),
        mode: Some(mode.into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .map(|out| (out.code, out.functions.len()))
        .map_err(|error| error.reason)
}

/// Extracted in both modes, `functions` functions; the server output.
#[track_caller]
fn accepted(source: &str, functions: usize) -> String {
    let client = compile(source, "client");
    assert_eq!(
        client.as_ref().map(|out| out.1),
        Ok(functions),
        "client: {client:?}"
    );
    let (code, extracted) = compile(source, "server").expect("server");
    assert_eq!(extracted, functions, "{code}");
    code
}

/// Rejected in both modes, with the same error containing `expected`.
#[track_caller]
fn rejected(source: &str, expected: &str) {
    let server = compile(source, "server").expect_err("server");
    assert!(server.contains(expected), "{server}");
    assert_eq!(compile(source, "client"), Err(server));
}

#[test]
fn a_bubbled_declaration_reads_its_own_name() {
    let code = accepted(
        "export function make() {
  async function fib(n) {
    \"use server\";
    return n < 2 ? n : (await fib(n - 1)) + (await fib(n - 2));
  }
  return fib;
}",
        1,
    );
    assert!(code.contains("async function fib(n)"), "{code}");
    // Any read: `typeof`, a member, a nested function.
    accepted(
        "export function make() {
  async function f() {
    \"use server\";
    const again = () => f;
    return [typeof f, f.length, again() === f];
  }
  return f;
}",
        1,
    );
}

#[test]
fn an_assigned_declaration_name_is_a_capture() {
    // Written inside: the extracted name is read-only.
    rejected(
        "export function make() {
  async function f() {
    \"use server\";
    f = null;
  }
  return f;
}",
        "`f` is declared in an enclosing function",
    );
    // Written outside: in place the body reads whatever the binding holds by then.
    rejected(
        "export function make(other) {
  async function f() {
    \"use server\";
    return f;
  }
  f = other;
  return f;
}",
        "`f` is declared in an enclosing function",
    );
    // Another nested declaration's name is still a capture.
    rejected(
        "export function make() {
  function helper() {}
  async function f() {
    \"use server\";
    return helper;
  }
  return f;
}",
        "`helper` is declared in an enclosing function",
    );
}

#[test]
fn an_arrow_outside_every_function_reads_the_module_this() {
    accepted(
        "export const top = async () => { \"use server\"; return this; };",
        1,
    );
    accepted(
        "export const make = () => () => async () => { \"use server\"; return this; };",
        1,
    );
    // Under a `function` or a class body, `this` is that function's or instance's.
    rejected(
        "export function make() { return async () => { \"use server\"; return this; }; }",
        "cannot capture `this` from an enclosing function",
    );
    rejected(
        "export class A { f = async () => { \"use server\"; return this; }; }",
        "cannot capture `this` from an enclosing function",
    );
    rejected(
        "export const o = { m() { return async () => { \"use server\"; return this; }; } };",
        "cannot capture `this` from an enclosing function",
    );
}

#[test]
fn module_level_arguments_is_still_an_error_worded_for_it() {
    rejected(
        "export const top = async () => { \"use server\"; return arguments.length; };",
        "cannot read `arguments` outside a function: this one is an arrow at module level",
    );
    rejected(
        "export function make() { return async () => { \"use server\"; return arguments; }; }",
        "cannot capture `arguments` from an enclosing function",
    );
}

#[test]
fn a_reference_that_never_runs_is_no_capture() {
    for body in [
        "return false && x;",
        "return 0 || null || (\"\" && x);",
        "return 1 || x;",
        "return \"a\" ?? x;",
        "return (void 0) ? x : 1;",
        "return !true ? x : 1;",
        "if (false) { return x; } return 1;",
        "if (1) { return 1; } else { return x; }",
        "return 1; console.log(x);",
        "throw new Error(); x;",
        "for (;;) { break; x; } return 1;",
        "return 1; console.log(this);",
        "return false && this;",
        // A template is its cooked value: a line continuation is empty.
        "return `\\\n` && x;",
        // A loop whose literal test is false never runs its body or update.
        "while (false) { console.log(x); } return 42;",
        "for (; 0; x++) { console.log(x); } return 42;",
        // An `if` whose literal test takes an abrupt branch ends its list.
        "if (true) return 42; return x;",
        "if (1) { return 42; } return x;",
        "if (0) {} else throw new Error(); return x;",
        // Regexp, array and object literals are truthy.
        "return /x/ ? 42 : x;",
        "return [] || x;",
        "return ({}) ? 42 : x;",
        // A `const` nothing writes, folded (the constants).
        "const off = false; return off && x;",
        "const on = 1 + 1 === 2; if (on) return 1; return x;",
        // After a block or an `if` that always leaves.
        "{ return 1; } return x;",
        "if (Math.random()) return 1; else return 2; return x;",
        "switch (0) { case 0: return 1; case 1: return x; }",
        "switch (0) { case 0: break; default: return 1; case 2: return x; }",
        // A finalizer that always leaves cancels the jump through it.
        "while (true) { try { break; } finally { return 1; } } return x;",
        "try { return 1; } finally {} return x;",
        // A nested function declaration nothing references never runs.
        "function unused() { return x; } return 42;",
        "{ function unused() { return x; } } return 42;",
    ] {
        accepted(
            &format!(
                "export function make(x) {{ return async () => {{ \"use server\"; {body} }}; }}"
            ),
            1,
        );
    }
}

#[test]
fn a_reference_that_may_run_is_a_capture() {
    for body in [
        // The globals nobody can write fold: these operands run.
        "return async () => { \"use server\"; return undefined ?? x; };",
        "return async () => { \"use server\"; return NaN || x; };",
        // A literal that does not short-circuit.
        "return async () => { \"use server\"; return true && x; };",
        "return async () => { \"use server\"; return null ?? x; };",
        "return async () => { \"use server\"; return 1 ? x : 0; };",
        "return async () => { \"use server\"; if (true) return x; };",
        // One branch may complete normally.
        "return async () => { \"use server\"; if (Math.random()) return 1; return x; };",
        // A hoisted declaration after `return` can still be called.
        "return async () => { \"use server\"; return f(); function f() { return x; } };",
        // Dead code around the server function does not make its body dead.
        "return false && (async () => { \"use server\"; return x; });",
        // A template is its cooked value: a line continuation is empty, so falsy.
        "return async () => { \"use server\"; return `\\\n` || x; };",
        "return async () => { \"use server\"; return `\\\n` ? 1 : x; };",
        // A loop whose test may be true, and a `do` body, run.
        "return async () => { \"use server\"; while (true) { return x; } };",
        "return async () => { \"use server\"; do { return x; } while (false); };",
        "return async () => { \"use server\"; for (; true; ) { return x; } };",
        // An `if` whose taken branch may complete normally.
        "return async () => { \"use server\"; if (true) { void 0; } return x; };",
        "return async () => { \"use server\"; if (true) {} else return 1; return x; };",
        // sol-pr76 §1: a case's test runs though nothing matches it.
        "return async () => { \"use server\"; switch (0) { case (x, 1): break; } };",
        "return async () => { \"use server\"; switch (1) { case 0: break; default: return 1; case (x, 2): return 2; } };",
        // sol-pr76 §2: a function declared in a case is created with the `switch`.
        "return async () => { \"use server\"; switch (0) { case 0: return f(); case 1: function f() { return x; } } };",
        // sol-pr76 §3: a fold through a built-in a program may replace is no proof.
        "return async () => { \"use server\"; if (String(\"\")) return x; };",
        "return async () => { \"use server\"; if (\" \".trim()) return x; };",
        "return async () => { \"use server\"; if ([].join(\"\")) return x; };",
        "return async () => { \"use server\"; if ([0].filter(Boolean).length) return x; };",
        "return async () => { \"use server\"; if ([] + \"\") return x; };",
        "return async () => { \"use server\"; if (`${[]}`) return x; };",
        "return async () => { \"use server\"; const EMPTY = String(\"\"); const VIA = EMPTY + \"\"; return VIA && x; };",
        "return async () => { \"use server\"; switch (String(1)) { case \"2\": return x; } };",
        // sol-pr76 §6: a finalizer's jump overrides the block's `return` or `continue`.
        "return async () => { \"use server\"; out: { try { return 1; } finally { break out; } } return x; };",
        "return async () => { \"use server\"; while (true) { try { continue; } finally { break; } } return x; };",
        "return async () => { \"use server\"; while (true) { try { break; } finally { if (Math.random()) return 1; } } return x; };",
        // A loop over items may run no iteration.
        "return async () => { \"use server\"; for (const y of [1]) { return y; } return x; };",
        // A labeled `break` inside the taken branch ends only the labeled statement.
        "return async () => { \"use server\"; out: { if (true) break out; } return x; };",
        // A nested declaration referenced anywhere (even from code that never runs) may run.
        "return async () => { \"use server\"; function used() { return x; } return used(); };",
        "return async () => { \"use server\"; return 1; function used() { return x; } used(); };",
        "return async () => { \"use server\"; function self() { return self, x; } return 1; };",
        "return async () => { \"use server\"; function typed() { return x; } let t: typeof typed; return 1; };",
        // Only a declaration: a named expression is a value that may be called.
        "return async () => { \"use server\"; const f = function unused() { return x; }; return f(); };",
    ] {
        rejected(
            &format!("export function make(x) {{ {body} }}"),
            "`x` is declared in an enclosing function",
        );
    }
}

#[test]
fn class_heritage_keys_and_decorators_read_the_enclosing_this() {
    for class in [
        "class X extends this.B {}",
        "class X { [this.key]() {} }",
        "class X { [this.key] = 1; }",
        "class X { static [this.key] = 1; }",
        "class X { accessor [this.key] = 1; }",
        "class X { get [this.key]() { return 1; } }",
        "const X = class extends (this ?? Object) {};",
        "class X { [(() => this)()]() {} }",
        "@(this.decorate) class X {}",
        "class X { @(this.decorate) m() {} }",
    ] {
        rejected(
            &format!(
                "export function make() {{ return async () => {{ \"use server\"; {class} return X; }}; }}"
            ),
            "cannot capture `this` from an enclosing function",
        );
    }
    rejected(
        "export function make() { return async () => { \"use server\"; class X extends arguments[0] {} return X; }; }",
        "cannot capture `arguments` from an enclosing function",
    );
    // A nested class's members see the outer class's own `this` in a computed key.
    accepted(
        "export function make() { return async () => { \"use server\"; class A { m() { class B { [this.k]() {} } return B; } } return A; }; }",
        1,
    );
    // The class's own `this` everywhere it binds one.
    accepted(
        "export function make() { return async () => { \"use server\"; class X { static a = this.name; b = this; static { this.c = 1; } m() { return [this, arguments]; } get g() { return this; } } return X; }; }",
        1,
    );
}

#[test]
fn new_target_and_super_of_an_enclosing_function_are_captures() {
    rejected(
        "export function make() { return async () => { \"use server\"; return new.target; }; }",
        "cannot capture `new.target` from an enclosing function",
    );
    // A syntax error extracted, so even where it never runs.
    rejected(
        "export function make() { return async () => { \"use server\"; return false && new.target; }; }",
        "cannot capture `new.target` from an enclosing function",
    );
    rejected(
        "export class A extends Object { f = async () => { \"use server\"; return new.target; }; }",
        "cannot capture `new.target` from an enclosing function",
    );
    for member in [
        "m() { return async () => { \"use server\"; return super.m(); }; }",
        "f = async () => { \"use server\"; return super.x; };",
        "static f = async () => { \"use server\"; return super[\"x\"]; };",
        "m() { return async () => { \"use server\"; class B { [super.k]() {} } return B; }; }",
    ] {
        rejected(
            &format!("export class A extends Object {{ {member} }}"),
            "cannot capture `super` from an enclosing function",
        );
    }
    rejected(
        "export const o = { m() { return async () => { \"use server\"; return super.x; }; } };",
        "cannot capture `super` from an enclosing function",
    );
    // A marked function, and functions and classes inside the server function, bind their own.
    accepted(
        "export const f = async function () { \"use server\"; return new.target; };",
        1,
    );
    accepted(
        "export function make() { return async () => { \"use server\"; function g() { return new.target; } class B extends Object { m() { return super.toString(); } static { super.x; } } return [g, B]; }; }",
        1,
    );
}

#[test]
fn a_private_name_of_an_enclosing_class_is_a_capture() {
    for (members, body) in [
        ("#x = 1;", "return o.#x;"),
        ("#x = 1;", "return o?.#x;"),
        ("#x = 1;", "return #x in o;"),
        ("#m() {}", "return o.#m();"),
        ("static #s = 1;", "return A.#s;"),
        ("get #g() { return 1; }", "return o.#g;"),
        // An early error, so even where it never runs.
        ("#x = 1;", "return false && o.#x;"),
        // A nested class's computed key sees the enclosing names, not its own.
        (
            "#x = 1;",
            "class B extends (o.#x ? Object : Object) {} return B;",
        ),
    ] {
        rejected(
            &format!(
                "export class A {{ {members} make() {{ return async (o) => {{ \"use server\"; {body} }}; }} }}"
            ),
            "cannot use `#",
        );
    }
    // A marked function too: extracted the same way.
    rejected(
        "export class A { #x = 1; f = async function (o) { \"use server\"; return o.#x; }; }",
        "cannot use `#x` of an enclosing class",
    );
    // Its own classes' names, in their keys, bodies and `in` checks.
    accepted(
        "export function make() { return async () => { \"use server\"; class B { #v = 1; [Symbol.iterator]() {} static has(o) { return #v in o; } read() { return this.#v; } } return new B().read(); }; }",
        1,
    );
    // The same name declared again inside is the inner class's own.
    accepted(
        "export class A { #x = 1; make() { return async () => { \"use server\"; class B { #x = 2; get() { return this.#x; } } return new B().get(); }; } }",
        1,
    );
}

#[test]
fn the_directive_is_its_literal_text() {
    let escaped =
        "export function make(x) { return async () => { \"use\\x20server\"; return x; }; }";
    // Not the directive: nothing is extracted, nothing validated, with or without the text
    // elsewhere in the file.
    for source in [escaped.to_owned(), format!("// use server\n{escaped}")] {
        for mode in ["server", "client"] {
            let (code, functions) = compile(&source, mode).expect("not validated");
            assert_eq!(functions, 0, "{code}");
            assert!(code.contains("return x;"), "{code}");
        }
    }
    // Nor at module level.
    let (_, functions) = compile(
        "\"use\\u0020server\";\nexport async function f() {}",
        "server",
    )
    .unwrap();
    assert_eq!(functions, 0);
    // Either quote is the literal text.
    accepted(
        "export const f = async () => { 'use server'; return 1; };",
        1,
    );
    accepted("'use server';\nexport async function f() {}", 1);
}

#[test]
fn a_direct_eval_that_sees_enclosing_locals_is_a_capture() {
    for source in [
        "export function make(x) { return async () => { \"use server\"; return eval(\"x\"); }; }",
        "export function make(x) { return async () => { \"use server\"; return (eval)(\"x\"); }; }",
        "export function make(x) { return async () => { \"use server\"; const run = () => eval(\"x\"); return run(); }; }",
        // A block at module level is enclosing too.
        "{ const x = 1; globalThis.get = async () => { \"use server\"; return eval(\"x\"); }; }",
        // So is a class: the code could read its `this`.
        "export class C { f = async () => { \"use server\"; return eval(\"this\"); }; }",
    ] {
        rejected(
            source,
            "server functions cannot call `eval` directly: this one sees the variables of an enclosing",
        );
    }
}

#[test]
fn an_eval_that_sees_only_the_module_is_no_capture() {
    // Indirect: global scope wherever it is.
    for source in [
        "export function make(x) { return async () => { \"use server\"; return (0, eval)(\"1\"); }; }",
        "export function make(x) { return async () => { \"use server\"; return eval?.(\"1\"); }; }",
    ] {
        accepted(source, 1);
    }
    // No capture either: at module top level, where the function is extracted to, it sees the
    // same scopes; or it never runs. But a direct `eval` could read the bindings the pass adds
    // to the module, so the pass bails (pass hygiene) with an error that is not the capture.
    for source in [
        "const x = 1; export const get = async () => { \"use server\"; return eval(\"x\"); };",
        "export function make(x) { return async () => { \"use server\"; return false && eval(\"x\"); }; }",
    ] {
        rejected(
            source,
            "server functions cannot be compiled in a module that refers to `eval`",
        );
    }
}

/// One class in a server function with `n` private fields, each used once.
fn private_names_source(n: usize) -> String {
    let fields: String = (0..n).map(|i| format!("#p{i} = {i}; ")).collect();
    let uses: String = (0..n).map(|i| format!("this.#p{i}, ")).collect();
    format!(
        "export function make() {{ return async () => {{ \"use server\"; class C {{ {fields} sum() {{ return [{uses}].length; }} }} return new C().sum(); }}; }}"
    )
}

#[test]
fn private_name_lookups_are_linear() {
    // Each use (and each declaration) once scanned every declared name: 8x the names took 64x
    // the time. Indexed by name, the compile's work (`solid_kernel::work`, counted, never
    // timed) is linear in the names.
    scaling::assert_linear(
        "server captures, private names",
        1_000,
        private_names_source,
        |source| compile(source, "server").expect("accepted"),
    );
}
