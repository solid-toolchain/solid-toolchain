//! `solid_semantic::server::invalid_captures`: the server-function pass's capture check, every
//! error rather than the first, and the first one the pass's.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::server::{CaptureError, Implicit, ServerOptions, invalid_captures};
use solid_semantic::{AnalysisOptions, Needs, analyze, build_scoping};

/// Each capture as `name@reference text`.
fn captures(source: &str, directive: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.ts");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let options = ServerOptions {
        directive,
        ..ServerOptions::default()
    };
    invalid_captures(&module, &scoping, &options, None)
        .into_iter()
        .map(|error| match error {
            CaptureError::Binding {
                name,
                reference,
                declared_in_function,
                ..
            } => format!(
                "{name}@{}{}",
                &source[reference.start as usize..reference.end as usize],
                if declared_in_function { "" } else { " (block)" }
            ),
            CaptureError::Implicit { name, .. } => match name {
                Implicit::This => "this".to_owned(),
                Implicit::Arguments => "arguments".to_owned(),
                Implicit::NewTarget => "new.target".to_owned(),
                Implicit::Super => "super".to_owned(),
            },
            CaptureError::PrivateName { name, .. } => format!("#{name}"),
            CaptureError::Method { name, .. } => format!("method {name}"),
            CaptureError::DirectEval { .. } => "eval".to_owned(),
        })
        .collect()
}

/// The pass's own error (`ServerFacts::error`): the first capture.
fn first(source: &str) -> Option<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.ts");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let facts = analyze(&module, Needs::SERVER, &AnalysisOptions::default());
    match facts.server().error.as_ref()? {
        solid_semantic::server::ServerError::Capture(CaptureError::Binding { name, .. }) => {
            Some(name.clone())
        }
        _ => Some("other".to_owned()),
    }
}

#[test]
fn every_capture_the_first_the_pass_s() {
    let source = r#"function make(table, key) {
  const local = 1;
  return async (id) => {
    "use server";
    return db.get(table, key, local, table);
  };
}"#;
    assert_eq!(
        captures(source, "use server"),
        ["table@table", "key@key", "local@local", "table@table"]
    );
    assert_eq!(first(source).as_deref(), Some("table"));
}

#[test]
fn kinds() {
    assert_eq!(
        captures(
            r#"if (DEV) { const label = "dev"; window.save = async () => { "use server"; return label; }; }"#,
            "use server"
        ),
        ["label@label (block)"]
    );
    assert_eq!(
        captures(
            r#"function f() { return async () => { "use server"; return this.x + arguments[0]; }; }"#,
            "use server"
        ),
        ["this", "arguments"]
    );
    assert_eq!(
        captures(
            r#"function C() { const s = 1; return { async leak() { "use server"; return s; } }; }"#,
            "use server"
        ),
        ["method `leak`"]
    );
}

#[test]
fn none() {
    for source in [
        // Module-level directive files keep their closures.
        "\"use server\";\nexport function mk() { let n = 0; return async () => ++n; }",
        // Its own name, its locals and parameters, module bindings, globals.
        r#"const T = 1; export const f = async function self(n) { "use server"; const k = n; return self(k + T, window); };"#,
        // A `function` binds its own `this`.
        r#"function f() { return async function () { "use server"; return this; }; }"#,
        // Inside a server function, a nested directive changes nothing.
        r#"export async function outer(id) { "use server"; const rows = 1; const pick = async () => { "use server"; return rows; }; return pick(); }"#,
        // No directive.
        "function f(a) { return async () => a; }",
    ] {
        assert_eq!(
            captures(source, "use server"),
            Vec::<String>::new(),
            "{source}"
        );
    }
    // Type-only references are erased.
    assert_eq!(
        captures(
            r#"function makeApi() { interface User { name: string } return async (raw: unknown) => { "use server"; return raw as User; }; }"#,
            "use server"
        ),
        Vec::<String>::new()
    );
}

#[test]
fn the_configured_directive() {
    let source = r#"function make(t) { return async () => { "use remote"; return t; }; }"#;
    assert_eq!(captures(source, "use remote"), ["t@t"]);
    assert_eq!(captures(source, "use server"), Vec::<String>::new());
}

/// Where no server-function pass runs on the module (server functions off, or the module
/// outside their filter), the directive's functions stay in place: nothing is captured.
#[test]
fn not_extracted() {
    let source = r#"function make(t) { return async () => { "use server"; return t; }; }"#;
    let allocator = Allocator::default();
    let document = Document::new(source, "test.ts");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let options = ServerOptions {
        extracted: false,
        ..ServerOptions::default()
    };
    assert!(invalid_captures(&module, &scoping, &options, None).is_empty());
    assert_eq!(captures(source, "use server"), ["t@t"]);
}

/// The pass's dead-code proof is the mode facts' (`solid_semantic::modes`): what never runs in
/// the server build, where the extracted function runs, captures nothing.
#[test]
fn references_the_server_build_never_runs_capture_nothing() {
    let source = r#"import { isServer } from "@solidjs/web";
export function outer(c: boolean) {
  const x = 1;
  const DEBUG = false;
  return async () => {
    "use server";
    if (!isServer) x;
    if (DEBUG) x;
    isServer || x;
    if (typeof window !== "undefined") x;
    { return; }
    x;
  };
}
export function both(c: boolean) {
  const y = 1;
  return async () => {
    "use server";
    if (c) { return; } else { return; }
    y;
  };
}
"#;
    // The tests themselves run: `DEBUG` and `c` are captures; of the `x`s, only the one under
    // `typeof window`, which the server build does not fold.
    assert_eq!(
        captures(source, "use server"),
        ["DEBUG@DEBUG", "x@x", "c@c"]
    );
}
