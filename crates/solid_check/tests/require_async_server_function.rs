mod support;

use solid_kernel::SourceType;
use solid_semantic::host::{Alias, Known, RenderConfig};
use support::scaling::assert_linear;
use support::*;

const RULE: &str = "solid/require-async-server-function";

fn heads(source: &str) -> Vec<&str> {
    spans(source, &check(RULE, source))
}

#[test]
fn reports_value_returns() {
    for (source, head) in [
        (
            "export function getCount(n: number) { \"use server\"; return n + 1; }",
            "function getCount(n: number) ",
        ),
        (
            "export const getCount = (n: number) => { \"use server\"; return n > 1 ? `${n}` : null; };",
            "(n: number) => ",
        ),
        (
            "const get = function () { \"use server\"; if (Math.random()) return; return { a: 1, b: [-0, 1n, NaN, , \"x\"], c: { \"d\": null, 2: undefined, then: true } }; };\nexport async function caller() { return get(); }",
            "function () ",
        ),
        (
            "export function list() { \"use server\"; try { return [1]; } finally { console.log(1); } }",
            "function list() ",
        ),
        (
            "export function flag(x: unknown) { \"use server\"; return (!x || typeof x === \"string\") as boolean; }",
            "function flag(x: unknown) ",
        ),
        (
            "export function nothing() { \"use server\"; return undefined; }",
            "function nothing() ",
        ),
        (
            "export function nested() { \"use server\"; const f = () => Promise.resolve(1); class C { m() { return Promise.resolve(); } } return (f, 1); }",
            "function nested() ",
        ),
        // #204: an anonymous default export's function is extracted (as its expression).
        (
            "export default function (n: number) { \"use server\"; return n + 1; }",
            "function (n: number) ",
        ),
        // M15: a `const` holding a primitive literal holds it at every read.
        (
            "export function local() { \"use server\"; const n = 1; return [n]; }",
            "function local() ",
        ),
        // A site written as a returned expression: not read (only declarations and declarators).
        (
            "export function make() { return function inner() { \"use server\"; return 1; }; }",
            "",
        ),
    ] {
        let expected: Vec<&str> = if head.is_empty() { vec![] } else { vec![head] };
        assert_eq!(heads(source), expected, "{source}");
    }
}

#[test]
fn message_states_the_default_runtime() {
    let diagnostics = check(RULE, "export function f() { \"use server\"; return 1; }");
    assert_eq!(diagnostics.len(), 1);
    let message = &diagnostics[0].message;
    assert!(message.contains("not `async`"), "{message}");
    assert!(
        message.contains("default server-function runtime"),
        "{message}"
    );
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn silent_where_a_promise_may_be_returned() {
    for source in [
        // `async` functions and generators.
        "export async function f() { \"use server\"; return 1; }",
        "export const f = async () => { \"use server\"; return 1; };",
        "export function* f() { \"use server\"; yield 1; return 1; }",
        // A return that may be a Promise (sol-pr15 P1: `isServer` branches, calls, members).
        "import { isServer } from \"@solidjs/web\";\nexport function f() { \"use server\"; if (!isServer) return 0; return Promise.resolve(1); }",
        "export function f() { \"use server\"; return db.get(); }",
        "export function f(x: any) { \"use server\"; return x; }",
        "export function f(x: any) { \"use server\"; return x && 1; }",
        "export function f(x: any) { \"use server\"; return 1 || x; }",
        "export function f(x: any) { \"use server\"; return x ? 1 : x; }",
        "const work: () => void = async () => {};\nexport function run() { \"use server\"; return work(); }",
        // Values the runtime may treat as a Promise or a thenable.
        "export function f() { \"use server\"; return { then(r: any) { r(1); } }; }",
        "export function f() { \"use server\"; return { then: 1 }; }",
        "export function f(o: object) { \"use server\"; return { ...o }; }",
        "export function f(k: string) { \"use server\"; return { [k]: 1 }; }",
        "export function f(p: object) { \"use server\"; return { __proto__: p }; }",
        "export function f() { \"use server\"; return /ready/; }",
        "export function f() { \"use server\"; return () => 1; }",
        // A shadowed `undefined`.
        "export function f(undefined: any) { \"use server\"; return undefined; }",
        // No `return <value>` at all.
        "export function f() { \"use server\"; console.log(1); }",
        "export function f() { \"use server\"; return; }",
        "export function f() { \"use server\"; throw new Error(\"x\"); }",
        // Not a server function, or not extracted.
        "export function f() { return 1; }",
        "export function f() { \"use client\"; return 1; }",
        "export function f() { 'use\\x20server'; return 1; }",
        "const o = { m() { \"use server\"; return 1; } };",
    ] {
        assert_none(RULE, source);
    }
}

/// #287 P-1: a value Solid's runtime cannot encode (seroval rejects a function or a symbol
/// anywhere in it) makes the client's call reject, so there is no Promise of the value.
#[test]
fn silent_where_the_client_call_rejects() {
    for source in [
        "export function f() { \"use server\"; return { a: 1, m() {} }; }",
        "export function f() { \"use server\"; return [1, () => 2]; }",
        "export function f() { \"use server\"; return [function () {}]; }",
        "export function f() { \"use server\"; return { a: class {} }; }",
        "export function f() { \"use server\"; return { get a() { return () => 1; } }; }",
        "export function f() { \"use server\"; return { get a() { return 1; } }; }",
        "export function f() { \"use server\"; return { set a(v: number) {} }; }",
        "export function f() { \"use server\"; return { a: Symbol(\"s\") }; }",
        "export function f() { \"use server\"; return [Symbol.iterator]; }",
        "export function f() { \"use server\"; return { a: new Date() }; }",
        "export function f() { \"use server\"; return [/re/]; }",
        "export function f() { \"use server\"; return { a: { b: [{ c: () => 1 }] } }; }",
        "export function f(x: number) { \"use server\"; return x ? 1 : [() => x]; }",
        "export function f(x: number) { \"use server\"; if (x) return 1; return { m() {} }; }",
        // A binding the module may have bound to anything.
        "const handler = () => 1;\nexport function f() { \"use server\"; return { handler }; }",
        "export function f() { \"use server\"; const rows = load(); return { rows }; }",
        "export function f() { \"use server\"; let n = 1; return [n]; }",
        "import { db } from \"./db\";\nexport function f() { \"use server\"; return { db }; }",
        "export function f() { \"use server\"; return [this]; }",
        "export function f() { \"use server\"; return { a: globalThis }; }",
    ] {
        assert_none(RULE, source);
    }
}

/// A string at the top goes out as a `text/plain` body the client reads as UTF-8: a leading
/// U+FEFF is dropped and a lone surrogate becomes U+FFFD, so the client's string differs.
#[test]
fn strings_the_client_reads_back() {
    for source in [
        "export function f() { \"use server\"; return \"\\uFEFFx\"; }",
        "export function f() { \"use server\"; return \"a\\uD800\"; }",
        "export function f(x: number) { \"use server\"; return `\\uFEFF${x}`; }",
        "export function f(x: number) { \"use server\"; return `${x}\\uDC00`; }",
        "export function f(x: number) { \"use server\"; return x ? \"\\uFEFF\" : 1; }",
        // A later part starts the string when every part before it may be empty (Opus review
        // round 2, B2).
        "export function f() { \"use server\"; return `${\"\"}\\uFEFFx`; }",
        "export function f(n: number) { \"use server\"; return `${n > 5 ? \"a\" : \"\"}\\uFEFFx`; }",
        "export function f(n: number) { \"use server\"; return \"\\uFEFF\" + \"a,b\\n\" + n; }",
        "export function f() { \"use server\"; return \"\\uFEFF\" + \"x\"; }",
        "export function f(n: string) { \"use server\"; return n + \"\" + (\"\\uFEFF\" as string); }",
        "export function f(n: number) { \"use server\"; return \"a\\uD800\" + n; }",
        "export function f(n: number) { \"use server\"; return n + `${n}\\uDC00`; }",
        // Literal text in a substitution, a branch, a sequence or an array (round 3, B3).
        "export function f() { \"use server\"; return `${\"\\uFEFF\"}x`; }",
        "export function f() { \"use server\"; return `a${\"\\uD800\"}`; }",
        "export function f() { \"use server\"; return `a${`\\uD800`}`; }",
        "export function f(n: number) { \"use server\"; return \"\" + (n ? \"\\uFEFF\" : \"\") + \"x\"; }",
        "export function f(n: number) { \"use server\"; return \"a\" + (n && \"\\uD800\"); }",
        "export function f(c: string) { \"use server\"; return \"a\" + (c || \"\\uD800\"); }",
        "export function f() { \"use server\"; return \"a\" + (0, \"\\uD800\"); }",
        "export function f() { \"use server\"; return [\"\\uFEFF\"] + \"x\"; }",
        "export function f() { \"use server\"; return [null, \"\\uFEFF\"] + \"x\"; }",
        "export function f() { \"use server\"; return \"a\" + [\"\\uD800\"]; }",
        "export function f() { \"use server\"; return [...[\"\\uFEFF\"]] + \"x\"; }",
        "export function f() { \"use server\"; return ({ toString() { return \"\\uFEFF\"; } }) + \"x\"; }",
    ] {
        assert_none(RULE, source);
    }
    // A module holding a lone surrogate is opaque to F4 (`Intrinsics`), so silent whatever.
    assert_none(
        RULE,
        "export function f() { \"use server\"; return { s: \"\\uD800\" }; }",
    );
    for source in [
        // Not leading, or nested (JSON and seroval escape it).
        "export function f() { \"use server\"; return \"x\\uFEFF\\uD83D\\uDE00\"; }",
        "export function f() { \"use server\"; return { s: \"\\uFEFFx\", t: [\"\\uFEFF\"] }; }",
        "export function f(x: number) { \"use server\"; return `a${x}\\uFEFF`; }",
        "export function f(n: number) { \"use server\"; return \"a,b\" + \"\\uFEFF\" + n; }",
        "export function f(n: number) { \"use server\"; return 1 + \"\\uFEFF\" + n; }",
        "export function f(n: number) { \"use server\"; return n - 1 + 2; }",
        "export function f() { \"use server\"; return `a${\"\\uFEFF\"}`; }",
        "export function f(n: number) { \"use server\"; return \"a\" + (n ? \"\\uFEFF\" : \"\") + \"x\"; }",
        "export function f() { \"use server\"; return \"x\" + [\"\\uFEFF\", 1]; }",
    ] {
        assert_eq!(heads(source).len(), 1, "{source}");
    }
}

/// #335: a top-level string's text must be proven, part by part: a literal, a parameter (the
/// client's text), a primitive kind, a conversion of the realm. A string the module builds
/// otherwise may start with U+FEFF or hold a lone surrogate, which the client reads back
/// otherwise: silent.
#[test]
fn local_strings_at_the_top_are_unproven() {
    let f = |body: &str| format!("export function f(n: number) {{ \"use server\"; {body} }}");
    for body in [
        // The issue's shapes.
        "let s = \"\\u{FEFF}x\"; return `${s}`;",
        "return String.fromCharCode(0xFEFF) + \"\";",
        // Their twins: a local's method, a member, a call, a local in each position.
        "let s = \"\\u{FEFF}x\"; return s.normalize();",
        "let s = \"\\u{FEFF}x\"; return s.normalize() + \"\";",
        "return \"x\\u{FEFF}y\".slice(1) + \"\";",
        "return `${\"x\\u{FEFF}y\".slice(1)}`;",
        "let s = \"a\\uD800\"; return \"x\" + s;",
        "let s = \"\\u{FEFF}x\"; return String(s);",
        "let s = \"\\u{FEFF}x\"; return [s] + \"\";",
        "let s = \"\\u{FEFF}x\"; return n ? s + \"\" : \"y\";",
        "const o = { p: \"\\u{FEFF}x\" }; return `${o.p}`;",
        "const o = { p: \"\\u{FEFF}x\" }; return `${o?.p}`;",
        "const g = () => \"\\u{FEFF}x\"; return `${g()}`;",
        "return `${String.fromCodePoint(0xFEFF)}x`;",
        "return `${[\"\\u{FEFF}\"].join(\"\")}x`;",
        // A parameter the module changes.
        "n = \"\\u{FEFF}x\" as any; return `${n}`;",
        "(n as any).toString = () => \"\\u{FEFF}x\"; return `${n}`;",
        // A conversion that is not the realm's, or whose text is not proven.
        "const Number = (x: number) => \"\\u{FEFF}\" + x; return `${Number(n)}`;",
        "const String = (x: number) => \"\\u{FEFF}\" + x; return String(n) + \"\";",
        "return `${String(\"\\u{FEFF}x\")}`;",
        "return JSON.stringify([1, 2], null, \"\\uD800\");",
        "return JSON.stringify([1, 2], null, \"123456789\\u{1F600}\");",
        "const space: any = \"\\uD800\"; return JSON.stringify([1, 2], null, space);",
        "const a: any = [[1], null, \"\\uD800\"]; return JSON.stringify(...a);",
    ] {
        let source = f(body);
        assert!(heads(&source).is_empty(), "{source}");
    }
    for body in [
        // A parameter (the client's text), a primitive kind, a global, a literal const.
        "return `${n}`;",
        "return \"x\" + n + `${n}`;",
        "return `${undefined}${NaN}${Infinity}`;",
        "const s = \"x\"; return `${s}`;",
        "const s = \"x\"; return s + n;",
        // The realm's conversions.
        "return String(n);",
        "return `${String(1)}x`;",
        "return Number(n) + \"\";",
        "return `${Boolean(n)}`;",
        "return `${JSON.stringify(n)}`;",
        "return JSON.stringify([1, 2], null, 2);",
        "return JSON.stringify([1, 2], null, \"\\t\\u{FEFF}\");",
        // Nested, a local's text is escaped: only the kind matters (a call: refused by
        // `serializable`, as before).
        "return [String(n), `${n}`];",
    ] {
        let source = f(body);
        assert_eq!(heads(&source).len(), 1, "{source}");
    }
    let source = "import { isServer } from \"@solidjs/web\";\nexport function f() { \"use server\"; return `${isServer}`; }";
    assert_eq!(heads(source).len(), 1, "{source}");
    // A conversion read only as a part (`never_a_promise` does not see it) still needs F4's
    // `Conversions` intact.
    for prelude in [
        "(globalThis as any).Number = (x: number) => \"\\u{FEFF}\" + x;",
        "(globalThis as any).String = (x: number) => \"\\u{FEFF}\" + x;",
        "(JSON as any).stringify = (x: number) => \"\\u{FEFF}\" + x;",
    ] {
        for ret in ["`${Number(n)}`", "`${String(n)}`", "`${JSON.stringify(n)}`"] {
            let source = format!("{prelude}\n{}", f(&format!("return {ret};")));
            assert!(heads(&source).is_empty(), "{source}");
        }
    }
}

/// The parts of a top-level string are an allow-list (round 4, B5): each kind of operand in
/// `"" + (…) + "x"`, refused unless listed.
#[test]
fn string_parts_are_an_allow_list() {
    let module = |operand: &str| {
        format!(
            "declare function tag(...a: any[]): string;\ndeclare const o: {{ p: string }};\nexport function f(n: number) {{ \"use server\"; let s: any; return \"\" + ({operand}) + \"x\"; }}"
        )
    };
    for operand in [
        "s = \"x\"",
        "s += \"x\"",
        "s ??= \"x\"",
        "class { static toString() { return \"x\"; } }",
        "class {}",
        "function () {}",
        "() => 1",
        "{}",
        "{ a: 1 }",
        "new Date()",
        "tag`x`",
        "this",
        "/re/",
        "import.meta",
        "<div />",
        "[...[\"a\"]]",
        "[{}]",
        // A residual whose text is not proven (#335): a call, a member, a local binding.
        "tag(n)",
        "o.p",
        "o?.p",
        "s",
    ] {
        let source = module(operand);
        assert!(heads(&source).is_empty(), "{operand}: {source}");
    }
    for operand in [
        "\"a\"",
        "`a${n}`",
        "1",
        "1n",
        "true",
        "null",
        "n",
        "typeof n",
        "undefined",
        "String(n)",
        "Number(n)",
        "Boolean(n)",
        "JSON.stringify(n)",
        "-n",
        "void 0",
        "n - 1",
        "n > 1",
        "n ? \"a\" : \"b\"",
        "n || \"a\"",
        "(0, \"a\")",
        "[\"a\", 1, null, , n]",
        "(\"a\" as string)",
    ] {
        let source = module(operand);
        assert_eq!(heads(&source).len(), 1, "{operand}: {source}");
    }
}

/// The module's own conversions, for every report (round 4, B6): a prototype written through,
/// a `join`, or a member named `toString`, `valueOf` or `toJSON` anywhere.
#[test]
fn silent_where_the_module_writes_a_conversion() {
    for source in [
        "const join = Array.prototype.join;\nArray.prototype.join = function (this: any, s?: string) { return \"\\uFEFF\" + join.call(this, s); };\nexport function f(n: number) { \"use server\"; return [\"q7\", n] + \"x\"; }",
        "Object.defineProperty(Array.prototype, \"toJSON\", { value() { return \"zz\"; } });\nexport function f(n: number) { \"use server\"; return [4242]; }",
        "(Reflect.get(Array, \"prototype\") as any).toJSON = function () { return \"zz\"; };\nexport function f(n: number) { \"use server\"; return [n]; }",
        "(Reflect.get(Array, \"prototype\") as any).toJSON = function () { return \"zz\"; };\nexport function f(x: any) { \"use server\"; return [x]; }",
        "const box: any = {};\nbox.toJSON = () => 1;\nexport function f() { \"use server\"; return 1; }",
        "Function.prototype.toString = () => \"\";\nexport function f() { \"use server\"; return 1; }",
    ] {
        assert_none(RULE, source);
    }
    // A write the conversions never read.
    let source = "const box: any = {};\nbox.label = () => 1;\nexport function f() { \"use server\"; return 1; }";
    assert_eq!(heads(source).len(), 1);
}

/// A parameter in a returned value: what the client sent and the server decoded, unless the
/// module may have changed it.
#[test]
fn parameters_the_module_cannot_change() {
    for (source, head) in [
        (
            "export function f(id: string) { \"use server\"; return { id }; }",
            "function f(id: string) ",
        ),
        (
            "export const f = (x: number) => { \"use server\"; if (x > 1 && !x) return [x]; return x === 2 ? { x, y: `${x}` } : null; };",
            "(x: number) => ",
        ),
        (
            "export function f(x: number, y: number) { \"use server\"; while (x < y) x; switch (typeof x) { default: return [x, y + 1, (x || y), (x as number)]; } }",
            "function f(x: number, y: number) ",
        ),
        (
            "export function f(x: number) { \"use server\"; const g = () => x + 1; return [x, g]; }",
            "",
        ),
        // Siblings read only inertly, or with a default never read.
        (
            "export function f(a: any, b: any, c = 1) { \"use server\"; if (b > 1) return [a]; return { a, b }; }",
            "function f(a: any, b: any, c = 1) ",
        ),
    ] {
        let expected: Vec<&str> = if head.is_empty() { vec![] } else { vec![head] };
        assert_eq!(heads(source), expected, "{source}");
    }
    for source in [
        // Changed, or possibly: written, mutated, handed on, aliased, captured and returned.
        "export function f(x: any) { \"use server\"; x = () => 1; return [x]; }",
        "export function f(x: any) { \"use server\"; x.m = () => 1; return { x }; }",
        "export function f(x: any) { \"use server\"; x[0] = () => 1; return { x }; }",
        "export function f(x: any) { \"use server\"; Object.assign(x, { m() {} }); return [x]; }",
        "export function f(x: any) { \"use server\"; mutate(x); return [x]; }",
        "export function f(x: any) { \"use server\"; x.push(() => 1); return [x]; }",
        "export function f(x: any) { \"use server\"; const y = x; y.m = () => 1; return [x]; }",
        "export function f(x: any) { \"use server\"; const y = [x]; y[0].m = () => 1; return [x]; }",
        "export function f(x: any) { \"use server\"; setTimeout(() => { x.m = () => 1; }); return [x]; }",
        "export function f(x: any) { \"use server\"; for (x.m of [() => 1]); return [x]; }",
        "export function f(x: any) { \"use server\"; ({ m: x.m } = { m: () => 1 }); return [x]; }",
        "export function f(x: any) { \"use server\"; x++; return [x]; }",
        "class C { static [Symbol.hasInstance](v: any) { v.m = () => 1; return true; } }\nexport function f(x: any) { \"use server\"; if (x instanceof C) return [x]; return 1; }",
        "export function f(x: any) { \"use server\"; tag`${x}`; return [x]; }",
        "export function f(x: any) { \"use server\"; return [x, x.m = () => 1]; }",
        "export function f(x: any) { \"use server\"; try { return [x]; } finally { x.m = () => 1; } }",
        // A sibling may be the same object (rich arguments keep identity: `f(o, o)`).
        "export function f(a: any, b: any) { \"use server\"; b.m = () => 1; return [a]; }",
        "export function f(a: any, b: any) { \"use server\"; b.o.m = () => 1; return { a }; }",
        "export function f(a: any, b: any) { \"use server\"; g(b); return [a]; }",
        "export function f(a: any, b: any) { \"use server\"; b = () => 1; return [a]; }",
        "export function f(a: any, b = a) { \"use server\"; return [a]; }",
        "export function f(a: any, b = (a.m = () => 1)) { \"use server\"; return [a]; }",
        "export function f(a: any, { o }: any) { \"use server\"; o.m = () => 1; return [a]; }",
        "export function f(a: any, { o }: any) { \"use server\"; return [a, o]; }",
        "export function f(a: any, ...r: any[]) { \"use server\"; r[0].m = () => 1; return [a]; }",
        "export function f(a: any, ...r: any[]) { \"use server\"; return [a]; }",
        // A built-in prototype written: an inert read may run the replaced method (round 2, N1).
        "Object.prototype.valueOf = function () { (this as any).m = () => 1; return 0; };\nexport function f(x: any) { \"use server\"; if (x > 1) return 0; return [x]; }",
        "Object.prototype.toString = function () { (this as any).m = () => 1; return \"\"; };\nexport function f(a: any, b: any) { \"use server\"; if (b in {}) return 0; return [a]; }",
        "Object.defineProperty(Object.prototype, Symbol.toPrimitive, { value() { return 0; } });\nexport function f(x: any) { \"use server\"; return [x, `${x}`]; }",
        // A prototype reached through reflection (round 3, B4): any `toString`, `valueOf` or
        // `join` written, wherever.
        "const ts = Array.prototype.toString;\nReflect.get(Array, \"prototype\").toString = function (this: any) { return ts.call(this); };\nexport function f(x: any) { \"use server\"; if (x > 1) return 0; return [x]; }",
        "({} as any).__lookupGetter__(\"__proto__\").call({}).valueOf = function () { return 0; };\nexport function f(a: any, b: any) { \"use server\"; if (b > 1) return 0; return [a]; }",
        "Reflect.get(Array, \"prototype\").join = function () { return \"\"; };\nexport function f(x: any) { \"use server\"; if (`${x}`) return 0; return [x]; }",
        "const box: any = {};\nbox.valueOf = () => 0;\nexport function f(x: any) { \"use server\"; if (x > 1) return 0; return [x]; }",
        // Not a plain parameter: a default, a pattern, a rest, `arguments`, a redeclaration.
        "export function f(x = () => 1) { \"use server\"; return [x]; }",
        "export function f({ x }: any) { \"use server\"; return [x]; }",
        "export function f(...x: any[]) { \"use server\"; return [x]; }",
        "export function f(x: any) { \"use server\"; arguments[0].m = () => 1; return [x]; }",
        "export function f(x: any) { \"use server\"; const g = () => { arguments[0].m = () => 1; }; g(); return [x]; }",
        "export function f(x: any) { \"use server\"; var x = () => 1; return [x]; }",
        "export function f(x: any) { \"use server\"; function x() {} return [x]; }",
        // Another function's parameter.
        "export function outer(x: any) { const f = function () { \"use server\"; return [x]; }; return f; }",
        // Directly: it may be a Promise (rich arguments), as before.
        "export function f(x: any) { \"use server\"; return x; }",
    ] {
        assert_none(RULE, source);
    }
    // A direct `eval` may name it (the pass also refuses a module that refers to `eval`).
    assert_none(
        RULE,
        "export function f(x: any) { \"use server\"; eval(\"x.m = () => 1\"); return [x]; }",
    );
    // A classic script: a sloppy function's `f.arguments` lets any callee change it, and `with`
    // turns a name into a member.
    for source in [
        "function f(x) { \"use server\"; helper(); return [x]; }\nfunction helper() { f.arguments[0].m = () => 1; }",
        "function f(x) { \"use server\"; with (o) { m = () => 1; } return [x]; }",
        "function f(x) { \"use server\"; return [x]; }",
    ] {
        assert!(
            check_in(RULE, source, false, SourceType::cjs()).is_empty(),
            "{source}"
        );
    }
    let source = "function f() { \"use server\"; return [1]; }";
    assert_eq!(check_in(RULE, source, false, SourceType::cjs()).len(), 1);
}

#[test]
fn silent_where_typescript_has_an_expected_return_type() {
    for source in [
        // A written return type: TypeScript checks the `return`s against it (TS2322).
        "export function f(): number { \"use server\"; return 1; }",
        "export const f = (): Promise<number> | number => { \"use server\"; return 1; };",
        // A contextual type (sol-pr15 P1: `const get: () => number = …`).
        "export const f: () => Promise<number> = () => { \"use server\"; return 1 as any; };",
        "export const f = (() => { \"use server\"; return 1; }) as () => number;",
        "export const f = (() => { \"use server\"; return 1; }) satisfies () => number;",
        "declare function query<T>(f: () => T): T;\nexport const f = query(() => { \"use server\"; return 1; });",
        "export const o = { f: () => { \"use server\"; return 1; } };",
        "export default () => { \"use server\"; return 1; };",
        // Overload signatures.
        "export function f(): Promise<number>;\nexport function f() { \"use server\"; return 1; }",
    ] {
        assert_none(RULE, source);
    }
    // A JSDoc type tag anywhere in a JavaScript module.
    for source in [
        "/** @returns {Promise<number>} */\nexport function f() { \"use server\"; return 1; }",
        "/** @type {() => Promise<number>} */\nexport const f = () => { \"use server\"; return 1; };",
        "/** @satisfies {() => Promise<number>} */\nexport const f = () => { \"use server\"; return 1; };",
    ] {
        assert!(
            check_in(RULE, source, false, SourceType::jsx()).is_empty(),
            "{source}"
        );
    }
    let source = "export function f() { \"use server\"; return 1; }";
    assert_eq!(check_in(RULE, source, false, SourceType::jsx()).len(), 1);
}

#[test]
fn host() {
    let source = "export function f() { \"use server\"; return 1; }";
    // No server-function pass on the module, or the host does not say.
    for server_directive in [Known::Known(None), Known::Unknown] {
        let render = RenderConfig {
            server_directive,
            ..dom_render()
        };
        assert!(check_under(RULE, source, false, SourceType::tsx(), &render).is_empty());
    }
    // Another directive: the host's.
    let render = RenderConfig {
        server_directive: Known::Known(Some("use rpc".to_owned())),
        ..dom_render()
    };
    assert!(check_under(RULE, source, false, SourceType::tsx(), &render).is_empty());
    let rpc = "export function f() { \"use rpc\"; return 1; }";
    assert_eq!(
        check_under(RULE, rpc, false, SourceType::tsx(), &render).len(),
        1
    );
    // A redirect of Solid's packages may replace the runtime.
    for alias in [
        Alias::Text {
            find: "@solidjs/web".to_owned(),
            replacement: "./shim.js".to_owned(),
        },
        Alias::Opaque,
    ] {
        let render = RenderConfig {
            aliases: Known::Known(vec![alias]),
            ..dom_render()
        };
        assert!(check_under(RULE, source, false, SourceType::tsx(), &render).is_empty());
    }
}

/// eslint-plugin-solid 0.20.1's `require-async-server-function` suite (MIT): its valid cases
/// stay silent; its invalid ones return `db.get(id)`, which may be a Promise, so are not
/// reported, and are once the return is a value.
#[test]
fn eslint_plugin_solid_suite() {
    for source in [
        "export async function getUser(id) {\n  \"use server\";\n  return db.get(id);\n}",
        "export const getUser = async (id) => {\n  \"use server\";\n  return db.get(id);\n};",
        "export function getUser(id) {\n  return db.get(id);\n}",
        "export function getUser(id) {\n  \"use client\";\n  return db.get(id);\n}",
        "export function getUser(id) {\n  \"use server\";\n  return db.get(id);\n}",
        "export const getUser = (id) => {\n  \"use server\";\n  return db.get(id);\n};",
        "export const getUser = function (id) {\n  \"use server\";\n  return db.get(id);\n};",
    ] {
        assert_none(RULE, source);
    }
    let source = "export const getUser = function (id) {\n  \"use server\";\n  return { id };\n};";
    assert_eq!(heads(source), ["function (id) "]);
}

/// Many sites, or many `return`s, cost one walk (the operands are read by a worklist, and
/// nesting past the depth gate is silent).
#[test]
fn linear() {
    assert_linear(
        "require-async-server-function, many server functions",
        128,
        |n| {
            (0..n)
                .map(|i| {
                    format!(
                        "export function f{i}(x: number) {{ \"use server\"; if (x) return [x]; const g = () => Promise.resolve({i}); return x > {i} ? 1 : `${{x}}`; }}\n"
                    )
                })
                .collect::<String>()
        },
        |source| check(RULE, source).len(),
    );
    assert_linear(
        "require-async-server-function, one server function with many returns",
        128,
        |n| {
            let returns: String = (0..n)
                .map(|i| format!("if (x === {i}) return x > {i} ? [x] : {{ a: {i} }};\n"))
                .collect();
            format!("export function f(x: number) {{ \"use server\";\n{returns}return 0; }}\n")
        },
        |source| check(RULE, source).len(),
    );
    // Each parameter's references are read once, whichever `return`s hold it.
    assert_linear(
        "require-async-server-function, one server function returning many parameters",
        128,
        |n| {
            let params: Vec<String> = (0..n).map(|i| format!("p{i}: number")).collect();
            let returns: String = (0..n)
                .map(|i| format!("if (p{i} > {i}) return [p{i}, {{ p{i} }}, `${{p{i}}}`];\n"))
                .collect();
            format!(
                "export function f({}) {{ \"use server\";\n{returns}return 0; }}\n",
                params.join(", ")
            )
        },
        |source| check(RULE, source).len(),
    );
}

/// Ruling M on the client build (#265): silent where the client never creates the reference
/// (`CheckCx::dead` at the head), and where a helper only server code calls creates it (#287 P-2);
/// each twin, a token apart, reported. `solid_equiv`'s `server_functions_dead` runs both builds.
#[test]
fn silent_where_the_client_never_creates_the_reference() {
    let site = "function get() { \"use server\"; return 1; }";
    let run = |wrap: &str| {
        format!(
            "import {{ isServer }} from \"@solidjs/web\";\nfunction boom() {{ throw 1; }}\nexport function run() {{ let v = 0; {} return v; }}",
            wrap.replace("@", &format!("{{ {site} v = get(); }}"))
        )
    };
    for (wrap, reported) in [
        ("@", true),
        ("if (false) { @ }", false),
        ("if (true) { @ }", true),
        ("false && (() => { @ })();", false),
        ("true && (() => { @ })();", true),
        ("return v; @", false),
        ("try { throw 0; @ } catch {}", false),
        ("try { (() => { throw 0; })(); @ } catch {}", false),
        ("try { (() => {})(); @ } catch (e) { throw e; }", true),
        ("try { boom(); @ } catch {}", false),
        ("const never = () => { @ };", false),
        ("const once = () => { @ }; once();", true),
        ("const later = () => { @ }; if (false) later();", false),
        ("[].forEach(() => { @ });", false),
        ("[0].forEach(() => { @ });", true),
        ("if (isServer) { @ }", false),
        ("if (!isServer) { @ }", true),
    ] {
        let source = run(wrap);
        assert_eq!(!heads(&source).is_empty(), reported, "{source}");
    }
    let helper = |caller: &str| {
        format!(
            "function helper() {{ function inner() {{ \"use server\"; return 1; }} return inner(); }}\nexport async function outer() {{ \"use server\"; return helper(); }}\n{caller}"
        )
    };
    assert_eq!(heads(&helper("")), Vec::<&str>::new());
    let shared = helper("export function run() { return helper(); }");
    assert_eq!(heads(&shared), ["function inner() "], "{shared}");
}

/// M15 (value kinds for returns, #265 recall): Solid's `isServer` (a boolean in every entry of
/// `@solidjs/web` 2.0.4 and `solid-js/web` 1.x), a `const` declared with a primitive literal,
/// and a call of the realm's `String`/`Number`/`Boolean`/`JSON.stringify` (F4 `Conversions`
/// intact) give a primitive whenever they give anything. Each reported shape has a silent twin
/// a token apart. `solid_equiv`'s `require_async_server_function` runs the reported shapes.
#[test]
fn value_kinds_for_returns() {
    let f = |prelude: &str, ret: &str| {
        format!("{prelude}\nexport function f(n: number) {{ \"use server\"; return {ret}; }}")
    };
    let head = "function f(n: number) ";
    for (prelude, ret, reported) in [
        // `isServer`, by name from either module, aliased, nested.
        (
            "import { isServer } from \"@solidjs/web\";",
            "isServer",
            true,
        ),
        (
            "import { isServer } from \"solid-js/web\";",
            "isServer",
            true,
        ),
        (
            "import { isServer as s } from \"@solidjs/web\";",
            "{ s, t: [s] }",
            true,
        ),
        // Twins: another module's, Solid's core (no such export), the namespace member (not
        // read), a local shadowing it, a type-only import.
        ("import { isServer } from \"./env\";", "isServer", false),
        ("import { isServer } from \"solid-js\";", "isServer", false),
        (
            "import { isServer } from \"@solidjs/signals\";",
            "isServer",
            false,
        ),
        (
            "import * as web from \"@solidjs/web\";",
            "web.isServer",
            false,
        ),
        (
            "import { isServer as s } from \"@solidjs/web\";",
            "isServer",
            false,
        ),
        (
            "import { isServer } from \"@solidjs/web\";\nconst g = () => { const isServer = Promise.resolve(1); return isServer; };",
            "g()",
            false,
        ),
        (
            "import { isServer } from \"@solidjs/web\";\nexport function h() { \"use server\"; const isServer = () => 1; return isServer; }",
            "1",
            true,
        ),
        (
            "import { isServer } from \"@solidjs/web\";\nexport function h() { \"use server\"; const isServer = 1; return isServer; }",
            "1",
            true,
        ),
        // A `const` with a primitive literal: at the module, exported, any kind of literal.
        ("const N = 1;", "N", true),
        ("export const N = \"x\";", "N", true),
        (
            "const N = `t`, M = null, B = 1n, T = true as boolean;",
            "[N, M, B, T]",
            true,
        ),
        ("const N = (-1);", "N", false),
        // Twins: `let`/`var`, an object (mutable), a function, a template with a substitution,
        // a destructured binding, `declare` (no binding at run time), a namespace's (a property
        // of the namespace object once compiled), a lone surrogate or a leading U+FEFF (the
        // client reads the string back otherwise).
        ("let N = 1;", "N", false),
        ("var N = 1;", "N", false),
        ("const N = { a: 1 };", "N", false),
        ("const N = () => 1;", "N", false),
        ("const N = `${1}`;", "N", false),
        ("const [N] = [1];", "N", false),
        ("declare const N = 1;", "N", false),
        (
            "namespace NS { export const N = 1; }\nimport N = NS.N;",
            "N",
            false,
        ),
        ("const N = \"\\uD800\";", "[N]", false),
        ("const N = \"\\u{FEFF}x\";", "N", false),
        ("const N = \"x\\u{FEFF}\";", "N", true),
        // Conversions of the realm: a parameter's (read as a template or `+` reads it), a
        // literal's, `JSON.stringify` with literal arguments (a string or `undefined`).
        ("", "String(n)", true),
        ("", "[Number(n), Boolean(n), String(n, n)]", true),
        ("", "JSON.stringify({ a: [1] }, null, 2)", true),
        ("", "JSON.stringify(undefined)", true),
        // `String(…)` at the top is a string the client reads back: its argument's text as a
        // substitution's (a leading U+FEFF is dropped); nested, escaped.
        ("", "String(\"\\u{FEFF}x\")", false),
        ("", "`${String([\"\\u{FEFF}x\"])}`", false),
        ("", "[String(\"\\u{FEFF}x\")]", true),
        // Parentheses around the callee are the same call.
        ("", "(String)(1)", true),
        // Twins: a binding of the name, the global written (F4), `new`, an optional call or
        // member, `BigInt` and `JSON.parse` (not read). A conversion's kind does not depend
        // on its argument (`JSON.stringify(n)`, `String(n)` with `n` written: a string or a
        // throw); only a parameter returned as well must be one the module cannot change: a
        // conversion reads it as a template does, but `JSON.stringify`'s replacer may be
        // handed its parts (not marked).
        (
            "const String = (x: unknown) => Promise.resolve(x);",
            "String(n)",
            false,
        ),
        (
            "String = (x: unknown) => Promise.resolve(x);",
            "String(1)",
            false,
        ),
        (
            "globalThis.String = (x: unknown) => Promise.resolve(x);",
            "String(1)",
            false,
        ),
        (
            "JSON.stringify = (x: unknown) => Promise.resolve(x);",
            "JSON.stringify(1)",
            false,
        ),
        ("", "new String(n)", false),
        ("", "String?.(n)", false),
        ("", "JSON?.stringify(1)", false),
        ("", "BigInt(1)", false),
        ("", "JSON.parse(\"1\")", false),
        ("", "JSON.stringify(n)", true),
        ("", "[String(n.toFixed)]", true),
        // At the top its text is the client's to read back: a member's text is not proven
        // (#335).
        ("", "String(n.toFixed)", false),
        ("", "[n, String(n), Number(n), Boolean(n)]", true),
        ("", "[n, JSON.stringify(n)]", false),
    ] {
        let source = f(prelude, ret);
        let found = heads(&source);
        let expected: Vec<&str> = if reported { vec![head] } else { vec![] };
        // The shadowing twins: `h` returns the local (a function: silent; a literal: reported).
        if prelude.contains("function h()") {
            let h: &[&str] = if prelude.contains("isServer = 1") {
                &["function h() ", head]
            } else {
                &[head]
            };
            assert_eq!(found, h, "{source}");
            continue;
        }
        assert_eq!(found, expected, "{source}");
    }
    // A parameter converted, and written elsewhere: nested, the kind holds whatever it holds;
    // returned as well, or read as a top-level string's text (#335: `n.toString = …` would give
    // it), the module may have changed it.
    let written =
        "export function f(n: { a: number }) { \"use server\"; n.a = 2; return [String(n)]; }";
    assert_eq!(heads(written), ["function f(n: { a: number }) "]);
    assert!(heads(&written.replace("[String(n)]", "[n, String(n)]")).is_empty());
    assert!(heads(&written.replace("[String(n)]", "String(n)")).is_empty());
    assert!(heads(&written.replace("[String(n)]", "`${n}`")).is_empty());
    assert_eq!(
        heads(&written.replace("n.a = 2; return [String(n)]", "return String(n)")),
        ["function f(n: { a: number }) "]
    );
    // Sloppy code (a classic script) holds no closed `const` (`with` may turn the name into
    // a member).
    let script = "const N = 1;\nfunction f() { \"use server\"; return N; }";
    assert!(check_in(RULE, script, false, SourceType::jsx().with_script(true)).is_empty());
    assert_eq!(
        check_in(
            RULE,
            &script.replace("return N", "return 1"),
            false,
            SourceType::jsx().with_script(true)
        )
        .len(),
        1
    );
    assert_eq!(check_in(RULE, script, false, SourceType::jsx()).len(), 1);
    // The corpus's `.ts` modules (solid-start `apps/tests/src/functions`), which the delta
    // gate's check pass does not read (it checks `.tsx`/`.jsx`): `isServer` from
    // `solid-js/web` beside an anonymous default export is reported; under a module-level
    // directive it is too (RASF-1: the file's exports are the server functions).
    let anonymous = "import { isServer } from \"solid-js/web\";\n\nexport function serverFnWithIsServer() {\n  \"use server\";\n  return isServer;\n}\n\nexport default function () {\n  return null;\n}\n";
    assert_eq!(check_in(RULE, anonymous, false, SourceType::ts()).len(), 1);
    // The corpus file verbatim (`functions/use-is-server.ts`).
    let module_level = "\"use server\";\n\nimport { isServer } from \"solid-js/web\";\nimport { keepAlive } from \"~/utils/keep-alive-util\";\n\nconst serverSecret = \"MyServerSuperSecretUniqueString2\";\n\nexport function serverFnWithIsServer() {\n  keepAlive(serverSecret);\n  return isServer;\n}\n";
    assert_eq!(
        check_in(RULE, module_level, false, SourceType::ts()).len(),
        1
    );
    // A namespace's exported `const` compiles into a property of the namespace object, which
    // any code may write (`NS.N = 2`): silent; its twin outside a namespace is reported.
    let namespace = "namespace NS { export const N = 1; export function f() { \"use server\"; return N; } }\n(NS as any).N = 2;";
    assert!(heads(namespace).is_empty(), "{namespace}");
    let plain = "const N = 1;\nexport function f() { \"use server\"; return N; }";
    assert_eq!(heads(plain).len(), 1);
    // A binding named `String` in any scope, which F4 does not count as a write of the global.
    for shadow in [
        "export function f(String: (x: number) => unknown) { \"use server\"; return String(1); }",
        "export function f() { \"use server\"; const String = (x: number) => Promise.resolve(x); return String(1); }",
        "export function f() { \"use server\"; const JSON = { stringify: (x: number) => Promise.resolve(x) }; return JSON.stringify(1); }",
    ] {
        assert!(heads(shadow).is_empty(), "{shadow}");
    }
}

/// M15: an `isServer` the host proves re-exports Solid's (`Exported::IsServer`) is one; the
/// same import unproven is not.
#[test]
fn value_kinds_reexported_is_server() {
    use solid_kernel::Severity;
    use solid_semantic::AnalysisOptions;
    use solid_semantic::host::{AskImport, Host};
    use solid_semantic::values::Exported;
    let source = "import { isServer } from \"./env\";\nexport function f() { \"use server\"; return isServer; }";
    let run = |imported: &dyn Fn(&str, &str) -> Option<Exported>| {
        let allocator = oxc_allocator::Allocator::default();
        let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
        let render = dom_render();
        let options = AnalysisOptions {
            host: Host {
                render: &render,
                ask_import: Some(AskImport(imported)),
                ..Host::default()
            },
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let check = solid_check::rule(RULE).unwrap();
        solid_check::run(
            &module,
            &facts,
            None,
            &options,
            &[solid_check::RuleSetting::new(check, Severity::Warning)],
        )
        .len()
    };
    let reexport = |source: &str, name: &str| {
        (source == "./env" && name == "isServer").then_some(Exported::IsServer)
    };
    assert_eq!(run(&reexport), 1);
    assert_eq!(run(&|_: &str, _: &str| None), 0);
    // Another constant the host proves is not read (a follow-up).
    let constant = |_: &str, _: &str| Some(Exported::Environment);
    assert_eq!(run(&constant), 0);
}

/// RASF-1 (#93): a module-level directive file's exports are the server functions. The pass
/// registers each export's traced value and the client build is a reference per export, whose
/// call fetches: a top-level function declaration (exported in place, by a specifier or renamed)
/// and a top-level declarator's function initializer, traced through an alias.
#[test]
fn module_level_exports() {
    let ts = |source: &str| -> Vec<String> {
        let diagnostics = check_in(RULE, source, false, SourceType::ts());
        spans(source, &diagnostics)
            .into_iter()
            .map(str::to_owned)
            .collect()
    };
    for (source, expected) in [
        // The corpus site (solid-start `apps/tests/src/functions/use-server-function-meta.ts`).
        (
            "\"use server\";\n\nimport { getServerFunctionMeta } from \"@solidjs/start\";\n\nexport function serverFnWithMeta() {\n  return typeof getServerFunctionMeta()?.id;\n}\n",
            vec!["function serverFnWithMeta() "],
        ),
        (
            "'use server';\nexport const f = (n: number) => { return n + 1; };",
            vec!["(n: number) => "],
        ),
        (
            "\"use server\";\nexport const f = function () { return [1]; };",
            vec!["function () "],
        ),
        (
            "\"use server\";\nfunction f() { return 1; }\nexport { f };",
            vec!["function f() "],
        ),
        (
            "\"use server\";\nfunction g() { return 1; }\nexport { g as f };",
            vec!["function g() "],
        ),
        (
            "\"use server\";\nconst g = () => { return 1; };\nexport const f = g;",
            vec!["() => "],
        ),
        // Each export once; a function no export reaches is no server function.
        (
            "\"use server\";\nfunction helper() { return 1; }\nexport function a() { return 2; }\nexport async function b() { return helper(); }",
            vec!["function a() "],
        ),
        // Every other export proven a function (the server build loads the module): a
        // wrapped function and an anonymous default export (no sites themselves), an async
        // export, a function expression traced through an alias.
        (
            "\"use server\";\nexport const g = (() => { return 1; }) as any;\nexport default function () { return 2; }\nexport async function h() { return 3; }\nconst k = function () { return 4; };\nexport const j = k;\nexport function f() { return 1; }",
            vec!["function () ", "function f() "],
        ),
        // The pass registers the initializer in place: a later write of the binding does not
        // change the registered function.
        (
            "\"use server\";\nexport let f = () => { return 1; };\nf = async () => 2;",
            vec!["() => "],
        ),
    ] {
        assert_eq!(ts(source), expected, "{source}");
    }
    for source in [
        // `async`, a generator, a return that may be a Promise, no `return <value>`.
        "\"use server\";\nexport async function f() { return 1; }",
        "\"use server\";\nexport const f = async () => { return 1; };",
        "\"use server\";\nexport function* f() { return 1; }",
        "\"use server\";\nexport function f() { return db.get(); }",
        "\"use server\";\nexport function f() { console.log(1); }",
        // A function the file does not export, or a function nested in an export.
        "\"use server\";\nfunction g() { return 1; }\nexport async function f() { return g(); }",
        "\"use server\";\nexport async function f() { const g = function () { return 1; }; return g; }",
        // A wrapper's call registers what the wrapper returns, not the function read here.
        "\"use server\";\nexport const f = wrap(function () { return 1; });",
        // An expected return type (TypeScript may reject `return 1`).
        "\"use server\";\nexport const f: () => number = () => { return 1; };",
        "\"use server\";\nexport function f(): number { return 1; }",
        "\"use server\";\nconst g: () => number = () => { return 1; };\nexport const f = g;",
        "\"use server\";\nexport const f = (() => { return 1; }) satisfies () => number;",
        "\"use server\";\nexport function f(n: number): number;\nexport function f(n: any) { return 1; }",
        // The generated default binding (an anonymous default export): left out, as `export
        // default () => …` at function level.
        "\"use server\";\nexport default () => { return 1; };",
        // An export that is never a function: the server build throws when it loads the
        // module, so every client call rejects.
        "\"use server\";\nexport const x = 1;\nexport function f() { return 1; }",
        // An export not proven a function (a call, a `new`, a member, a class, an import's
        // alias): if it is none, `registerServerReference` throws in the same way.
        "\"use server\";\nexport const db = createDb();\nexport function f() { return 1; }",
        "\"use server\";\nexport const m = new Map();\nexport function f() { return 1; }",
        "\"use server\";\nexport const c = process.env.X;\nexport function f() { return 1; }",
        "\"use server\";\nexport const c = cond ? () => 1 : 2;\nexport function f() { return 1; }",
        "\"use server\";\nexport default createDb();\nexport function f() { return 1; }",
        "\"use server\";\nconst g = createDb();\nexport const h = g;\nexport function f() { return 1; }",
        "\"use server\";\nexport const q = query(async () => 1, \"q\");\nexport function f() { return 1; }",
        "\"use server\";\nexport const C = class {};\nexport function f() { return 1; }",
        // The pass rejects the file (a re-export): the compile fails, nothing registers.
        "\"use server\";\nexport { y } from \"./y\";\nexport function f() { return 1; }",
        // Not a directive: a statement comes first.
        "import \"./x\";\n\"use server\";\nexport function f() { return 1; }",
    ] {
        assert!(ts(source).is_empty(), "{source}");
    }
    // The host's pass: none, unknown, or another directive.
    let source = "\"use server\";\nexport function f() { return 1; }";
    for server_directive in [
        Known::Known(None),
        Known::Unknown,
        Known::Known(Some("use rpc".to_owned())),
    ] {
        let render = RenderConfig {
            server_directive,
            ..dom_render()
        };
        assert!(check_under(RULE, source, false, SourceType::ts(), &render).is_empty());
    }
    // The host's directive where the analysis options' differ: `CheckCx::server_module` is
    // found under the options' (the default `use server`), so nothing.
    let render = RenderConfig {
        server_directive: Known::Known(Some("use rpc".to_owned())),
        ..dom_render()
    };
    let rpc = "\"use rpc\";\nexport function f() { return 1; }";
    assert!(check_under(RULE, rpc, false, SourceType::ts(), &render).is_empty());
    // A redirect of Solid's packages may replace the runtime.
    let render = RenderConfig {
        aliases: Known::Known(vec![Alias::Opaque]),
        ..dom_render()
    };
    assert!(check_under(RULE, source, false, SourceType::ts(), &render).is_empty());
}
