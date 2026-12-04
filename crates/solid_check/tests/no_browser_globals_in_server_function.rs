mod support;
use solid_check::types::{Answer, Ask};
use solid_kernel::SourceType;
use support::*;

const RULE: &str = "solid/no-browser-globals-in-server-function";

/// The rule where TypeScript accepts every token it asks about (the DOM library in a checked
/// file): what it reports.
fn reported(source: &str) -> Vec<&str> {
    let (diagnostics, _) = check_typed(RULE, source, |ask, token| {
        assert_eq!(
            (ask, token),
            (
                Ask::rejected(&[2304, 2349, 2351, 2552, 2584]).unwrap(),
                "document"
            )
        );
        Answer::No
    });
    spans(source, &diagnostics)
}

#[test]
fn reads_that_run_whenever_the_function_is_called() {
    for source in [
        r#"export async function title() { "use server"; return document.title; }"#,
        r#"export const title = async () => { "use server"; return document.title; };"#,
        r#"export const title = async function () { "use server"; return document?.title; };"#,
        r#"export async function set(v) { "use server"; document.cookie = v; return 1; }"#,
        r#"export async function f() { "use server"; const d = document; return d; }"#,
        r#"export async function f() { "use server"; await 0; return document.body; }"#,
        r#"export function make() { return async () => { "use server"; return document.title; }; }"#,
        r#"import { isServer } from "@solidjs/web";
export async function f() { "use server"; if (!isServer) return 1; return document.title; }"#,
        r#"export async function f() { "use server"; if (false) return 1; return document.title; }"#,
        r#"export async function f() { "use server"; return true && document.title; }"#,
        r#"export async function f() { "use server"; return null ?? document.title; }"#,
        r#"export async function f(x) { "use server"; switch (x) { case document.title: return 1; } return 2; }"#,
        r#"export async function f() { "use server"; const d = document as any; return d; }"#,
    ] {
        assert_eq!(reported(source), ["document"], "{source}");
    }
}

/// sol-pr21 P1 (unreachable reads) and its siblings: nothing.
#[test]
fn reads_the_server_may_not_run() {
    for source in [
        // The review's reproducers, with `document`.
        r#"export async function guarded(flag) { "use server"; if (flag && typeof document !== "undefined") return document.title; return "server"; }"#,
        r#"export async function coalesce() { "use server"; return false ?? document.title; }"#,
        r#"export async function hasCallback() { "use server"; const read = () => document.title; return typeof read === "function"; }"#,
        r#"export async function caught() { "use server"; try { return 1; } catch { return document.title; } }"#,
        r#"export async function cases(input) { "use server"; switch (input) { case input: return 1; case document.title: return 2; } return 3; }"#,
        r#"function browserTitle() { return document.title; }
export async function f() { "use server"; if (typeof window !== "undefined") return browserTitle(); return 1; }"#,
        // Guards and data.
        r#"export async function f() { "use server"; if (typeof document === "undefined") return 1; return document.title; }"#,
        r#"export async function f() { "use server"; return typeof document === "object" && document.title; }"#,
        r#"export async function f() { "use server"; if (process.env.BROWSER) return document.title; return 1; }"#,
        r#"export async function f(x) { "use server"; if (x) return document.title; return 1; }"#,
        r#"export async function f(x) { "use server"; if (!x) return 1; return document.title; }"#,
        r#"export async function f(xs) { "use server"; for (const x of xs) document.title = x; }"#,
        r#"import { isServer } from "@solidjs/web";
export async function f() { "use server"; if (isServer) return 1; return document.title; }"#,
        r#"export async function f() { "use server"; return 1; document.title; }"#,
        // Not a throwing read.
        r#"export async function f() { "use server"; return typeof document; }"#,
        r#"export async function f() { "use server"; return typeof document.title; }"#,
        r#"export async function f() { "use server"; document = 1; }"#,
        r#"export async function f() { "use server"; let x: typeof document; return x; }"#,
        // A binding, not the global.
        r#"export async function f() { "use server"; const document = { title: 1 }; return document.title; }"#,
        r#"import { document } from "./shim"; export async function f() { "use server"; return document.title; }"#,
        r#"export async function f() { "use server"; var x = document; var document = 1; return x; }"#,
        r#"declare const document: any; export async function f() { "use server"; return document; }"#,
        // Nested functions, classes, `try`, parameters.
        r#"export async function f() { "use server"; return [1].map(() => document.title); }"#,
        r#"export async function f() { "use server"; return class { x = document.title; }; }"#,
        r#"export async function f() { "use server"; try { return document.title; } catch { return 1; } }"#,
        r#"export async function f() { "use server"; try { return 1; } finally { document.title; } }"#,
        r#"export async function f(a = document.title) { "use server"; return a; }"#,
        // Not extracted: a method, an expression-bodied arrow, no directive, an escaped one.
        r#"export const api = { async save() { "use server"; return document.title; } };"#,
        r#"export const f = async () => document.title;"#,
        r#"export async function f() { return document.title; }"#,
        r#"export async function f() { "use\x20server"; return document.title; }"#,
        // A generator, JSX, a module that may install the global.
        r#"export async function* f() { "use server"; yield document.title; }"#,
        r#"export async function f() { "use server"; return <p>{document.title}</p>; }"#,
        r#"globalThis.document = makeDocument();
export async function f() { "use server"; return document.title; }"#,
        r#"global.document = makeDocument();
export async function f() { "use server"; return document.title; }"#,
        // opus-pr21-r2 B1: every other way the module may install it.
        r#"import "global-jsdom/register";
export async function f() { "use server"; return document.title; }"#,
        r#"import "./dom-setup";
export async function f() { "use server"; return document.title; }"#,
        r#"import {} from "./dom-setup";
export async function f() { "use server"; return document.title; }"#,
        r#"import { GlobalRegistrator } from "@happy-dom/global-registrator"; GlobalRegistrator.register();
export async function f() { "use server"; return document.title; }"#,
        r#"import { JSDOM } from "jsdom"; const dom = new JSDOM("");
export async function f() { "use server"; return document.title; }"#,
        r#"import { parseHTML } from "linkedom"; const page = parseHTML("");
export async function f() { "use server"; return document.title; }"#,
        r#"import domino from "domino"; const window = domino.createWindow("");
export async function f() { "use server"; return document.title; }"#,
        r#"import jsdomGlobal from "jsdom-global"; jsdomGlobal();
export async function f() { "use server"; return document.title; }"#,
        r#"Object.assign(global, { document: makeDocument() });
export async function f() { "use server"; return document.title; }"#,
        r#"Object.defineProperty(global, "document", { value: makeDocument() });
export async function f() { "use server"; return document.title; }"#,
        r#"Object.defineProperties(global, { document: { value: makeDocument() } });
export async function f() { "use server"; return document.title; }"#,
        r#"Reflect.set(global, "document", makeDocument());
export async function f() { "use server"; return document.title; }"#,
        r#"global["document"] = makeDocument();
export async function f() { "use server"; return document.title; }"#,
        r#"(global as any).document = makeDocument();
export async function f() { "use server"; return document.title; }"#,
        r#"(global).document = makeDocument();
export async function f() { "use server"; return document.title; }"#,
        r#"const g = global; g["document"] = makeDocument();
export async function f() { "use server"; return document.title; }"#,
        r#"function install(o) { o.document = makeDocument(); } install(global);
export async function f() { "use server"; return document.title; }"#,
        r#"Object.defineProperty(globalThis, "document", { value: makeDocument() });
export async function f() { "use server"; return document.title; }"#,
        r#"require("./dom-setup");
export async function f() { "use server"; return document.title; }"#,
        r#"export function install() { Object.defineProperty(global, "document", { value: makeDocument() }); }
export async function f() { "use server"; return document.title; }"#,
        r#"export async function f() { "use server"; await import("global-jsdom/register"); return document.title; }"#,
        r#"export async function f() { "use server"; require("./dom-setup"); return document.title; }"#,
        r#"export async function f() { "use server"; Object.defineProperty(global, "document", { value: makeDocument() }); return document.title; }"#,
        // A module-level directive (not followed).
        "\"use server\";\nexport async function f() { return document.title; }",
        // Other globals some server runtime defines (sol-pr21 P1).
        r#"export async function f() { "use server"; return window.location.href; }"#,
        r#"export async function f() { "use server"; return localStorage.getItem("x"); }"#,
        r#"export async function f() { "use server"; alert("x"); return caches; }"#,
        r#"export async function f() { "use server"; return location.href + navigator.userAgent; }"#,
    ] {
        assert_eq!(reported(source), Vec::<&str>::new(), "{source}");
    }
}

/// TypeScript's own diagnostics at the token (sol-pr21 P1, D12): asked, and reported only where
/// TypeScript is known to accept it.
#[test]
fn typescript_s_diagnostics_are_typescript_s() {
    let source = r#"export async function f() { "use server"; return document(); }"#;
    for (answer, expected) in [
        (Answer::Yes, Vec::<&str>::new()),
        (Answer::Unknown, Vec::new()),
        (Answer::No, vec!["document"]),
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, |_, _| answer);
        assert_eq!(spans(source, &diagnostics), expected, "{answer:?}");
        assert_eq!(pending.len(), 1);
    }
    // No type layer and a file TypeScript may check: nothing.
    assert_none(RULE, source);
    // A file TypeScript does not check: reported unasked.
    let unchecked = format!("// @ts-nocheck\n{source}");
    assert_eq!(spans(&unchecked, &check(RULE, &unchecked)), ["document"]);
    let script = r#"export async function f() { "use server"; return document.title; }"#;
    let unchecked = format!("// @ts-nocheck\n{script}");
    assert_eq!(
        spans(
            &unchecked,
            &check_in(RULE, &unchecked, false, SourceType::jsx())
        ),
        ["document"]
    );
}

/// opus-pr21-r2 B2: a test runner's module (`Host::test_module`): the runner's environment
/// (Vitest's `jsdom`) may define `document`.
#[test]
fn not_in_a_test_runner_s_module() {
    let source =
        "// @ts-nocheck\nexport async function f() { \"use server\"; return document.title; }";
    let hosted = |test_module| {
        check_hosted(
            RULE,
            source,
            false,
            SourceType::tsx(),
            &dom_render(),
            test_module,
        )
    };
    assert!(hosted(true).is_empty());
    assert_eq!(spans(source, &hosted(false)), ["document"]);
}

/// Where the host does not extract server functions, the function runs where it is written.
#[test]
fn only_where_the_host_extracts() {
    let source =
        "// @ts-nocheck\nexport async function f() { \"use server\"; return document.title; }";
    for directive in [
        solid_semantic::host::Known::Unknown,
        solid_semantic::host::Known::Known(None),
        solid_semantic::host::Known::Known(Some("use api".to_owned())),
    ] {
        let render = solid_semantic::host::RenderConfig {
            server_directive: directive,
            ..dom_render()
        };
        assert!(check_under(RULE, source, false, SourceType::tsx(), &render).is_empty());
    }
    let custom =
        "// @ts-nocheck\nexport async function f() { \"use api\"; return document.title; }";
    let render = solid_semantic::host::RenderConfig {
        server_directive: solid_semantic::host::Known::Known(Some("use api".to_owned())),
        ..dom_render()
    };
    assert_eq!(
        spans(
            custom,
            &check_under(RULE, custom, false, SourceType::tsx(), &render)
        ),
        ["document"]
    );
}

/// Linear in the number of server functions and in the reads of one (the work counter).
#[test]
fn linear() {
    use support::scaling::assert_linear;
    let functions = |n: usize| {
        let mut source = String::from("// @ts-nocheck\n");
        for i in 0..n {
            source.push_str(&format!(
                "export async function f{i}(x) {{ \"use server\"; document.title; if (x) return 1; return [1].map(() => document.title); }}\n"
            ));
        }
        source
    };
    let reads = |n: usize| {
        let mut source =
            String::from("// @ts-nocheck\nexport async function f(x) { \"use server\";\n");
        for _ in 0..n {
            source.push_str("document.title; if (x) document.body;\n");
        }
        source.push_str("}\n");
        source
    };
    for (name, shape) in [
        ("server functions", &functions as &dyn Fn(usize) -> String),
        ("reads in one server function", &reads),
    ] {
        assert_linear(name, 200, shape, |source| check(RULE, source).len());
    }
    assert_eq!(check(RULE, &functions(3)).len(), 3);
    assert_eq!(check(RULE, &reads(3)).len(), 3);
}

/// An `isServer` guard proves nothing where a redirect of Solid's packages may apply.
#[test]
fn not_through_a_redirected_solid() {
    use solid_semantic::host::{Alias, Known, RenderConfig};
    let source = "// @ts-nocheck\nimport { isServer } from \"@solidjs/web\";\nexport async function f() { \"use server\"; if (!isServer) return 1; return document.title; }";
    for alias in [
        Alias::Text {
            find: "@solidjs/web".to_owned(),
            replacement: "./compat.js".to_owned(),
        },
        Alias::Regex {
            source: "^@solidjs".to_owned(),
            flags: String::new(),
        },
        Alias::Opaque,
    ] {
        let render = RenderConfig {
            aliases: Known::Known(vec![alias]),
            ..dom_render()
        };
        assert!(check_under(RULE, source, false, SourceType::tsx(), &render).is_empty());
    }
    let render = RenderConfig {
        aliases: Known::Known(vec![Alias::Text {
            find: "@".to_owned(),
            replacement: "./src".to_owned(),
        }]),
        ..dom_render()
    };
    assert_eq!(
        spans(
            source,
            &check_under(RULE, source, false, SourceType::tsx(), &render)
        ),
        ["document"]
    );
}
