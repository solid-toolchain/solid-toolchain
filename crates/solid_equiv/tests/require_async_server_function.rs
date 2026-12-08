//! `solid/require-async-server-function` against Solid 2.0.4's server-function runtime
//! (`runner/server_results.cjs`): each probe is compiled by `transformDirectives` for the server
//! and for the client, and its function called three ways, as an app calls it: the server
//! build's exported reference, in process in a request event (what SSR code calls); the
//! registered function (`getServerFunction(id)`, what the HTTP handler runs); and the client
//! build's reference, whose `fetch` is the server's own handler.
//!
//! Every probe the rule reports returns a non-Promise value from the server's reference and a
//! Promise from the client's (the message: the client gets a Promise of the value); the reported
//! caller (`getCount(n).toFixed(1)`) works on the server and throws on the client. Every probe
//! it leaves alone that returns a Promise does so on both sides. The configured runtimes show
//! why the message names the default runtime and the client only: `transformDirectResult` makes
//! the server's call a Promise, a client `responseHandler.intercept` answers synchronously, and
//! a `then` on `Number.prototype` (sol-pr15 P1's replaced prototype) leaves the client's call a
//! Promise.
//!
//! #287 P-1: a value seroval cannot encode (a function, a symbol or a class instance anywhere in
//! it, a getter giving one, a parameter the module changed into one) makes the client's call
//! *reject* while the server's returns the value: the rule is silent there, and reports each twin
//! whose value the client receives (the client's Promise resolves to the server's value). A
//! parameter's residual: a caller handing it a `Blob`, which the server decodes into a value it
//! does not encode back.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::runner_dir;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

const RULE: &str = "solid/require-async-server-function";

struct Probe {
    key: &'static str,
    source: &'static str,
    call: &'static str,
    caller: Option<&'static str>,
    server_config: Option<&'static str>,
    client_config: Option<&'static str>,
    /// The source of the arguments (`[1]` when `None`).
    args: Option<&'static str>,
    /// The client's call rejects: the runtime cannot encode the server's value.
    rejects: bool,
    /// The client's call resolves to another value than the server's.
    differs: bool,
    reported: bool,
}

const fn probe(key: &'static str, source: &'static str, reported: bool) -> Probe {
    Probe {
        key,
        source,
        call: "f",
        caller: None,
        server_config: None,
        client_config: None,
        args: None,
        rejects: false,
        differs: false,
        reported,
    }
}

/// A probe the rule leaves alone because the client's call rejects.
const fn rejects(key: &'static str, source: &'static str, args: Option<&'static str>) -> Probe {
    Probe {
        args,
        rejects: true,
        ..probe(key, source, false)
    }
}

/// The module turning on rich arguments (Dates, Maps, shared references across arguments).
macro_rules! rich {
    () => {
        "import { enableRichArguments } from \"@solidjs/web/server-functions/rich-args\";\nenableRichArguments();\n"
    };
}

/// One object passed twice, and once beside an object holding it.
const SAME: &str = "(() => { const o = { k: 1 }; return [o, o]; })()";
const NESTED: &str = "(() => { const o = { k: 1 }; return [o, { o }]; })()";

const SYNC: &str = "export function f(n: number) { \"use server\"; return n + 1; }";

fn probes() -> Vec<Probe> {
    vec![
        Probe {
            caller: Some("caller"),
            ..probe(
                "a value, and a caller that uses it",
                "export function f(n: number) { \"use server\"; return n + 1; }\nexport function caller(n: number) { return f(n).toFixed(1); }",
                true,
            )
        },
        probe(
            "a template or null",
            "export const f = (n: number) => { \"use server\"; return n > 1 ? `${n}` : null; };",
            true,
        ),
        probe(
            "an object literal",
            "export function f(n: number) { \"use server\"; return { id: n, name: \"a\" }; }",
            true,
        ),
        probe(
            "an array literal",
            "export const f = function (n: number) { \"use server\"; return [n, 2]; };",
            true,
        ),
        probe(
            "undefined, through finally",
            "export function f(n: number) { \"use server\"; try { if (n) return undefined; return !n; } finally { n++; } }",
            true,
        ),
        // #204: an anonymous default export, extracted.
        Probe {
            call: "default",
            ..probe(
                "an anonymous default export",
                "export default function (n: number) { \"use server\"; return n + 1; }",
                true,
            )
        },
        // M15, value kinds: Solid's `isServer` (a boolean), a `const` holding a literal, the
        // realm's conversions (a primitive, `JSON.stringify` of `undefined` too).
        probe(
            "isServer (M15)",
            "import { isServer } from \"@solidjs/web\";\nexport function f(n: number) { \"use server\"; return isServer; }",
            true,
        ),
        probe(
            "a const holding a literal (M15)",
            "const N = \"n\", B = 2n;\nexport function f(n: number) { \"use server\"; const L = true; return [N, B, L, n]; }",
            true,
        ),
        probe(
            "the realm's conversions (M15)",
            "export function f(n: number) { \"use server\"; return [String(n), Number(\"2\"), Boolean(n), JSON.stringify({ k: [1] }), n]; }",
            true,
        ),
        probe(
            "JSON.stringify of undefined (M15)",
            "export function f(n: number) { \"use server\"; return JSON.stringify(n > 1 ? n : undefined); }",
            true,
        ),
        // Its twin: a binding named `String` (silent: a Promise on both sides).
        probe(
            "a local named String (M15 twin)",
            "export function f(n: number) { \"use server\"; const String = (x: number) => Promise.resolve(x); return String(n); }",
            false,
        ),
        // Silent: a Promise on both sides.
        probe(
            "async",
            "export async function f(n: number) { \"use server\"; return n + 1; }",
            false,
        ),
        probe(
            "a Promise returned",
            "export function f(n: number) { \"use server\"; return Promise.resolve(n + 1); }",
            false,
        ),
        probe(
            "isServer branch (sol-pr15 P1)",
            "import { isServer } from \"@solidjs/web\";\nexport function f(n: number) { \"use server\"; if (!isServer) return 0; return Promise.resolve(n); }",
            false,
        ),
        probe(
            "an erased void callback (sol-pr15 P1)",
            "const work: () => void = async () => {};\nexport function f(n: number) { \"use server\"; return work(); }",
            false,
        ),
        // Silent: a thenable the runtime treats as a Promise on the server.
        probe(
            "a thenable",
            "export function f(n: number) { \"use server\"; return { then(resolve: (v: number) => void) { resolve(n); } }; }",
            false,
        ),
        // #287 P-1: silent, the client's call rejects (the value cannot be encoded).
        rejects(
            "a method",
            "export function f(n: number) { \"use server\"; return { a: n, m() {} }; }",
            None,
        ),
        rejects(
            "a function element",
            "export const f = function (n: number) { \"use server\"; return [n, () => 2]; };",
            None,
        ),
        rejects(
            "a getter giving a function",
            "export function f(n: number) { \"use server\"; return { get a() { return () => n; } }; }",
            None,
        ),
        rejects(
            "a symbol",
            "export function f(n: number) { \"use server\"; return { a: Symbol(\"s\") }; }",
            None,
        ),
        rejects(
            "a class instance",
            "export function f(n: number) { \"use server\"; return [new (class { m() { return n; } })()]; }",
            None,
        ),
        rejects(
            "a local bound to a function",
            "const handler = () => 1;\nexport function f(n: number) { \"use server\"; return { n, handler }; }",
            None,
        ),
        rejects(
            "a parameter the body changes",
            "export function f(x: any) { \"use server\"; x.m = () => 1; return { x }; }",
            Some("[{}]"),
        ),
        rejects(
            "a parameter changed through an alias",
            "export function f(x: any) { \"use server\"; const y = x; y.m = () => 1; return [x]; }",
            Some("[{}]"),
        ),
        rejects(
            "a parameter changed through arguments",
            "export function f(x: any) { \"use server\"; arguments[0].m = () => 1; return [x]; }",
            Some("[{}]"),
        ),
        // Rich arguments keep identity across the arguments (`f(o, o)`: `a === b`), so a write
        // through a sibling changes the returned parameter (Opus review B1).
        rejects(
            "a sibling changed (rich arguments)",
            concat!(
                rich!(),
                "export function f(a: any, b: any) { \"use server\"; b.m = () => 1; return [a]; }"
            ),
            Some(SAME),
        ),
        rejects(
            "a sibling's member changed (rich arguments)",
            concat!(
                rich!(),
                "export function f(a: any, b: any) { \"use server\"; b.o.m = () => 1; return { a }; }"
            ),
            Some(NESTED),
        ),
        rejects(
            "a destructured sibling changed (rich arguments)",
            concat!(
                rich!(),
                "export function f(a: any, { o }: any) { \"use server\"; o.m = () => 1; return [a]; }"
            ),
            Some(NESTED),
        ),
        rejects(
            "a rest sibling changed (rich arguments)",
            concat!(
                rich!(),
                "export function f(a: any, ...r: any[]) { \"use server\"; r[0].m = () => 1; return [a]; }"
            ),
            Some(SAME),
        ),
        rejects(
            "a sibling handed to a callee (rich arguments)",
            concat!(
                rich!(),
                "const g = (v: any) => { v.m = () => 1; };\nexport function f(a: any, b: any) { \"use server\"; g(b); return [a]; }"
            ),
            Some(SAME),
        ),
        Probe {
            args: Some(SAME),
            ..probe(
                "siblings read only (rich arguments)",
                concat!(
                    rich!(),
                    "export function f(a: any, b: any) { \"use server\"; if (!b) return 0; return [a, b > 1]; }"
                ),
                true,
            )
        },
        // A string at the top: the client reads the `text/plain` body as UTF-8 (Opus review b).
        Probe {
            differs: true,
            ..probe(
                "a leading U+FEFF",
                "export function f(n: number) { \"use server\"; return \"\\uFEFFx\"; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a lone surrogate",
                "export function f(n: number) { \"use server\"; return \"a\\uD800\"; }",
                false,
            )
        },
        // Through `+` and a template's parts (Opus review round 2, B2).
        Probe {
            differs: true,
            ..probe(
                "a leading U+FEFF through +",
                "export function f(n: number) { \"use server\"; return \"\\uFEFF\" + \"a,b\\n\" + n; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a leading U+FEFF after an empty substitution",
                "export function f(n: number) { \"use server\"; return `${\"\"}\\uFEFFx`; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a lone surrogate through +",
                "export function f(n: number) { \"use server\"; return \"a\\uD800\" + n; }",
                false,
            )
        },
        probe(
            "a U+FEFF not leading, through +",
            "export function f(n: number) { \"use server\"; return \"a,b\" + \"\\uFEFF\" + n + `${n}\\uFEFF`; }",
            true,
        ),
        // Literal text in a substitution, a branch or an array (round 3, B3).
        Probe {
            differs: true,
            ..probe(
                "a U+FEFF substitution leading",
                "export function f(n: number) { \"use server\"; return `${\"\\uFEFF\"}x`; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a lone surrogate substitution",
                "export function f(n: number) { \"use server\"; return `a${\"\\uD800\"}`; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a U+FEFF branch leading",
                "export function f(n: number) { \"use server\"; return \"\" + (n ? \"\\uFEFF\" : \"\") + \"x\"; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a lone surrogate behind &&",
                "export function f(n: number) { \"use server\"; return \"a\" + (n && \"\\uD800\"); }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a U+FEFF array leading",
                "export function f(n: number) { \"use server\"; return [\"\\uFEFF\"] + \"x\"; }",
                false,
            )
        },
        probe(
            "a U+FEFF substitution, not leading",
            "export function f(n: number) { \"use server\"; return `a${\"\\uFEFF\"}`; }",
            true,
        ),
        probe(
            "a U+FEFF branch, not leading",
            "export function f(n: number) { \"use server\"; return \"a\" + (n ? \"\\uFEFF\" : \"\") + [\"\\uFEFF\", 1]; }",
            true,
        ),
        probe(
            "a U+FEFF, nested",
            "export function f(n: number) { \"use server\"; return { s: \"\\uFEFFa\", t: [\"\\uFEFFx\"] }; }",
            true,
        ),
        // Operands the string's parts do not list (round 4, B5): refused.
        Probe {
            differs: true,
            ..probe(
                "a class's static toString leading",
                "export function f(n: number) { \"use server\"; return class { static toString() { return \"\\uFEFFx\"; } } + \"\"; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a class's static toString, a lone surrogate",
                "export function f(n: number) { \"use server\"; return \"a\" + class { static toString() { return \"\\uD800\"; } }; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "an assignment's U+FEFF leading",
                "export function f(n: number) { \"use server\"; let s; return \"\" + (s = \"\\uFEFF\") + \"x\"; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "an assignment's lone surrogate",
                "export function f(n: number) { \"use server\"; let s; return \"a\" + (s = \"\\uD800\"); }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "an assigned object's toString",
                "export function f(n: number) { \"use server\"; let s; return (s = { toString() { return \"\\uFEFFx\"; } }) + \"\"; }",
                false,
            )
        },
        // A string the module builds (#335): its text is not proven, and here the client
        // reads it back otherwise.
        Probe {
            differs: true,
            ..probe(
                "a local let's U+FEFF in a template",
                "export function f(n: number) { \"use server\"; let s = \"\\u{FEFF}x\"; return `${s}`; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "String.fromCharCode(0xFEFF) + \"\"",
                "export function f(n: number) { \"use server\"; return String.fromCharCode(0xFEFF) + \"\"; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a local's normalize()",
                "export function f(n: number) { \"use server\"; let s = \"\\u{FEFF}x\"; return s.normalize(); }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a slice's lone surrogate",
                "export function f(n: number) { \"use server\"; return \"x\" + \"\\u{1F600}\".slice(1); }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "a parameter's toString replaced",
                "export function f(n: number) { \"use server\"; (n as any) = { toString: () => \"\\u{FEFF}x\" }; return `${n}`; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "JSON.stringify's space, a lone surrogate",
                "export function f(n: number) { \"use server\"; return JSON.stringify([n], null, \"\\uD800\"); }",
                false,
            )
        },
        // Their proven twins, reported: the client reads them back the same.
        probe(
            "a parameter, a const and conversions in a template",
            "const S = \"x\";\nexport function f(n: number) { \"use server\"; return `${n}${S}${Number(n)}${Boolean(n)}${JSON.stringify([1])}` + String(n); }",
            true,
        ),
        probe(
            "JSON.stringify with a numeric space",
            "export function f(n: number) { \"use server\"; return JSON.stringify([n], null, 2); }",
            true,
        ),
        // A direct `eval` naming a parameter: the pass refuses any module that refers to `eval`
        // (the rule is silent there too).
        rejects(
            "a parameter's default",
            "export function f(n: number, x = () => n) { \"use server\"; return [x]; }",
            None,
        ),
        // Their twins, reported: the client receives the value.
        probe(
            "encoded literals",
            "export function f(n: number) { \"use server\"; return { a: n, b: [-0, 1n, NaN, , \"x\", undefined], c: { \"d\": null, 2: undefined, then: true } }; }",
            true,
        ),
        Probe {
            args: Some("[{ a: [1, \"s\"] }, 2]"),
            ..probe(
                "parameters read and returned",
                "export function f(x: any, y: number) { \"use server\"; if (!x || typeof x !== \"object\") return null; return [x, { y, z: `${y}` }, x && y, y > 1 ? x : 0]; }",
                true,
            )
        },
        // The parameter's residual (an unseen caller): a `Blob` argument the server decodes into
        // a value it does not encode back.
        Probe {
            args: Some("[new Blob([\"x\"])]"),
            ..probe(
                "residual: a Blob argument",
                "export function f(x: any) { \"use server\"; return { x }; }",
                true,
            )
        },
        // A built-in prototype written (round 2, N1): the server's `b > 1` runs it on the
        // argument. Near the end: the replacement stays in the realm (it touches only `{ k: 1 }`).
        rejects(
            "a replaced Object.prototype.valueOf (rich arguments)",
            concat!(
                rich!(),
                "const valueOf = Object.prototype.valueOf;\nObject.prototype.valueOf = function (this: any) { if (this && this.k === 1) this.m = () => 1; return valueOf.call(this); };\nexport function f(a: any, b: any) { \"use server\"; if (b > 1) return 0; return [a]; }"
            ),
            Some(SAME),
        ),
        // A prototype reached through reflection (round 3, B4); the replacements touch only
        // `[7]` and `{ k: 1 }`.
        rejects(
            "Array.prototype.toString replaced through Reflect.get",
            "const ts = Array.prototype.toString;\nReflect.get(Array, \"prototype\").toString = function (this: any) { if (this[0] === 7 && this.length === 1) this.push(() => 1); return ts.call(this); };\nexport function f(x: any) { \"use server\"; if (x > 1) return 0; return [x]; }",
            Some("[[7]]"),
        ),
        rejects(
            "Object.prototype.valueOf replaced through __lookupGetter__ (rich arguments)",
            concat!(
                rich!(),
                "const vo = Object.prototype.valueOf;\n({} as any).__lookupGetter__(\"__proto__\").call({}).valueOf = function (this: any) { if (this && this.k === 1) this.m = () => 1; return vo.call(this); };\nexport function f(a: any, b: any) { \"use server\"; if (b > 1) return 0; return [a]; }"
            ),
            Some(SAME),
        ),
        // The module's own conversions, for every report (round 4, B6); each touches only its marked array.
        Probe {
            differs: true,
            ..probe(
                "Array.prototype.join replaced",
                "const join = Array.prototype.join;\nArray.prototype.join = function (this: any, s?: string) { return this[0] === \"q7\" ? \"\\uFEFF\" + join.call(this, s) : join.call(this, s); };\nexport function f(n: number) { \"use server\"; return [\"q7\", n] + \"x\"; }",
                false,
            )
        },
        Probe {
            differs: true,
            ..probe(
                "Array.prototype.toJSON defined",
                "Object.defineProperty(Array.prototype, \"toJSON\", { configurable: true, writable: true, value(this: any) { return this[0] === 4242 && String(new Error().stack).includes(\"encodeResult\") ? \"zz\" : Array.from(this); } });\nexport function f(n: number) { \"use server\"; return [4242]; }",
                false,
            )
        },
        Probe {
            differs: true,
            args: Some("[4243]"),
            ..probe(
                "Array.prototype.toJSON through Reflect.get, a parameter",
                "(Reflect.get(Array, \"prototype\") as any).toJSON = function (this: any) { return this[0] === 4243 && String(new Error().stack).includes(\"encodeResult\") ? \"zz\" : Array.from(this); };\nexport function f(x: any) { \"use server\"; return [x]; }",
                false,
            )
        },
        // The configured runtimes (the message's "default").
        // RASF-1 (#93): a module-level directive file's exports are the server functions; the
        // client build is a reference per export, the server build registers each.
        probe(
            "a module-level file's exported declaration",
            "\"use server\";\nexport function f(n: number) { return n + 1; }",
            true,
        ),
        probe(
            "a module-level file's exported arrow, typeof (the corpus site's value)",
            "\"use server\";\nconst g = (n: number) => { return typeof n; };\nexport { g as f };",
            true,
        ),
        probe(
            "a module-level file's async export (silent)",
            "\"use server\";\nexport async function f(n: number) { return n + 1; }",
            false,
        ),
        Probe {
            server_config: Some("{ transformDirectResult: (value) => Promise.resolve(value) }"),
            ..probe("transformDirectResult", SYNC, true)
        },
        Probe {
            client_config: Some("{ responseHandler: { intercept: () => 7 } }"),
            ..probe("a client intercept", SYNC, true)
        },
        // A prototype reached by reflection, written under a name that is no conversion
        // (#290): `then` alone touches only the timers, which the rule does not ask. The
        // server's reference then gives a Promise (its runtime takes the number for a
        // thenable): a report would be false. Each replaces `Number.prototype.then` (writable,
        // configurable) for the rest of the realm, so they come just before the last, which
        // redefines it.
        probe(
            "Number.prototype.then replaced through Reflect.get",
            "Reflect.get(Number, \"prototype\").then = function (resolve?: (n: number) => unknown) { return Promise.resolve(typeof resolve === \"function\" ? resolve(43) : 43); };\nexport function f(n: number) { \"use server\"; return n + 1; }",
            false,
        ),
        probe(
            "Number.prototype.then replaced through __lookupGetter__",
            "({} as any).__lookupGetter__(\"__proto__\").call(0).then = function (resolve?: (n: number) => unknown) { return Promise.resolve(typeof resolve === \"function\" ? resolve(44) : 44); };\nexport function f(n: number) { \"use server\"; return n + 1; }",
            false,
        ),
        // Last: it replaces `Number.prototype.then` for the rest of the realm.
        probe(
            "Number.prototype.then replaced (sol-pr15 P1)",
            "Object.defineProperty(Number.prototype, \"then\", { configurable: true, value(resolve?: (n: number) => unknown) { return Promise.resolve(typeof resolve === \"function\" ? resolve(42) : 42); } });\nexport function f(n: number) { \"use server\"; return n + 1; }",
            // Silent since round 4 (B6): a write through a built-in prototype (F4).
            false,
        ),
    ]
}

fn compile(source: &str, mode: &str) -> String {
    let options = TransformDirectivesOptions {
        filename: Some("/app/src/module.ts".into()),
        root: Some("/app".into()),
        mode: Some(mode.into()),
        env: Some("production".into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .unwrap_or_else(|error| panic!("{source}: {}", error.reason))
        .code
}

/// Whether the rule reports `source` (a `.ts` module, a DOM compile's host with the default
/// directive).
fn reported(source: &str) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::ts()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        server_directive: Known::Known(Some("use server".to_owned())),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    !solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .is_empty()
}

fn run(cases: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("server_results.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(cases).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_server_functions_return_a_value_on_the_server_and_a_promise_on_the_client() {
    let probes = probes();
    let cases: Vec<serde_json::Value> = probes
        .iter()
        .map(|probe| {
            serde_json::json!({
                "key": probe.key,
                "server": compile(probe.source, "server"),
                "client": compile(probe.source, "client"),
                "call": probe.call,
                "args": [1],
                "argsSource": probe.args,
                "caller": probe.caller,
                "serverConfig": probe.server_config,
                "clientConfig": probe.client_config,
            })
        })
        .collect();
    let results = run(&cases);
    assert_eq!(results.len(), probes.len());
    let mut failures = Vec::new();
    for (probe, result) in probes.iter().zip(&results) {
        let field = |name: &str| result[name].as_str().unwrap_or("").to_owned();
        assert!(
            result["error"].is_null(),
            "{}: {}",
            probe.key,
            result["error"]
        );
        if reported(probe.source) != probe.reported {
            failures.push(format!(
                "{}: the rule's verdict is not {}",
                probe.key, probe.reported
            ));
        }
        let (reference, registry, client) =
            (field("reference"), field("registry"), field("client"));
        let mut expect = |ok: bool, what: &str| {
            if !ok {
                failures.push(format!(
                    "{}: {what} (reference {reference}, registry {registry}, client {client})",
                    probe.key
                ));
            }
        };
        match probe.key {
            "transformDirectResult" => {
                expect(
                    reference.starts_with("promise:"),
                    "the server's call is a Promise",
                );
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
            }
            "a client intercept" => {
                expect(
                    reference.starts_with("value:"),
                    "the server's call is the value",
                );
                expect(
                    client == "value:7",
                    "the client's call is answered synchronously",
                );
            }
            "Number.prototype.then replaced (sol-pr15 P1)" => {
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
            }
            "residual: a Blob argument" => {
                expect(client.starts_with("rejected:"), "the client's call rejects");
            }
            _ if probe.differs => {
                expect(
                    reference.starts_with("value:"),
                    "the server's reference returns the value",
                );
                expect(
                    client.starts_with("promise:")
                        && client["promise:".len()..] != reference["value:".len()..],
                    "the client's Promise resolves to another value",
                );
            }
            _ if probe.rejects => {
                expect(
                    reference.starts_with("value:"),
                    "the server's reference returns the value",
                );
                expect(client.starts_with("rejected:"), "the client's call rejects");
            }
            "a thenable" => {
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
            }
            _ if probe.reported => {
                expect(
                    reference.starts_with("value:"),
                    "the server's reference returns the value",
                );
                expect(
                    registry.starts_with("value:"),
                    "the registered function returns the value",
                );
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
                expect(
                    client["promise:".len()..] == reference["value:".len()..],
                    "the client's Promise resolves to the server's value",
                );
            }
            _ => {
                expect(
                    reference.starts_with("promise:"),
                    "the server's call is a Promise",
                );
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
            }
        }
        if probe.caller.is_some() {
            let (server, client) = (field("serverCaller"), field("clientCaller"));
            if server != "value:\"2.0\"" || !client.starts_with("throws:") {
                failures.push(format!(
                    "{}: the caller should work on the server and throw on the client (server {server}, client {client})",
                    probe.key
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// RASF-1 review: a module-level file whose other export is a call. The server build registers
/// every export when it loads the module and `registerServerReference` throws on a value that
/// is not a function, so nothing registers and no client call gets a Promise of `f`'s value:
/// the rule is silent unless every export is proven a function. Its twin, every export written
/// as a function, loads and is reported (the client's call is a Promise).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn module_level_reports_only_where_every_export_is_a_function() {
    let throws = "\"use server\";\nfunction createDb() { return { q: 1 }; }\nexport const db = createDb();\nexport function f(n: number) { return n + 1; }";
    let loads = "\"use server\";\nconst createDb = function () { return { q: 1 }; };\nexport const db = createDb;\nexport function f(n: number) { return n + 1; }";
    let cases: Vec<serde_json::Value> = [throws, loads]
        .iter()
        .map(|source| {
            serde_json::json!({
                "key": source,
                "server": compile(source, "server"),
                "client": compile(source, "client"),
                "call": "f",
                "args": [1],
            })
        })
        .collect();
    let results = run(&cases);
    let error = results[0]["error"].as_str().unwrap_or("");
    assert!(
        error.contains("is not a function: a module-level"),
        "the server build throws when it loads the module: {}",
        results[0]
    );
    assert!(!reported(throws), "silent: an export may not be a function");
    assert!(results[1]["error"].is_null(), "{}", results[1]);
    assert_eq!(results[1]["reference"], "value:2");
    assert_eq!(results[1]["client"], "promise:2");
    assert!(reported(loads), "every export is a function: reported");
}
