//! Component-shaped functions (`solid_semantic::components`) and server-only code
//! (`solid_semantic::server::ServerOnly`): the facts the lint rules decide which functions they
//! look at and where they report from.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::{ComponentShapes, ServerOnly, build_scoping};

fn shapes(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let _scoping = build_scoping(&module);
    let mut spans = ComponentShapes::find(&module.program).spans().to_vec();
    spans.sort_by_key(|span| span.start);
    spans
        .iter()
        .map(|span| source[span.start as usize..span.end as usize].to_owned())
        .collect()
}

/// The texts `source` holds that lie in server-only code, among `probes`.
fn server(source: &str, probes: &[&str]) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let only = ServerOnly::find(&module, &scoping, "use server");
    probes
        .iter()
        .filter(|probe| {
            let start = source.find(*probe).unwrap() as u32;
            only.holds(oxc_span::Span::new(start, start + probe.len() as u32))
        })
        .map(|probe| (*probe).to_owned())
        .collect()
}

#[test]
fn functions_holding_jsx_of_their_own() {
    assert_eq!(
        shapes(
            "function A() { return <div />; }\nconst B = () => <p />;\nfunction C() { return () => <i />; }"
        ),
        [
            "function A() { return <div />; }",
            "() => <p />",
            "() => <i />"
        ]
    );
    assert_eq!(
        shapes("export default function (props) { return <>{props.a}</>; }"),
        ["function (props) { return <>{props.a}</>; }"]
    );
}

#[test]
fn not_components() {
    // Lowercase names, render props, callbacks, IIFEs, methods and class fields.
    assert!(shapes("function row() { return <li />; }").is_empty());
    assert!(shapes("const row = () => <li />;").is_empty());
    assert!(shapes("<For each={xs}>{(x) => <li />}</For>;").is_empty());
    assert!(shapes("xs.map((x) => <li />);").is_empty());
    assert!(shapes("createMemo(() => <div />);").is_empty());
    assert!(shapes("(() => <div />)();").is_empty());
    assert!(
        shapes("const o = { render() { return <i />; }, get v() { return <b />; } };").is_empty()
    );
    assert!(shapes("class K { render() { return <i />; } field = () => <b />; }").is_empty());
    // A PascalCase call's argument is a component (a HOC's).
    assert_eq!(shapes("const W = HOC(() => <span />);"), ["() => <span />"]);
    // A function expression's own name wins over its declarator's.
    assert_eq!(
        shapes("const row = function Row() { return <li />; };"),
        ["function Row() { return <li />; }"]
    );
}

#[test]
fn server_functions_modules_and_what_only_they_call() {
    let source = "function markup(rows) { return <ul>{rows}</ul>; }\nfunction client() { return <p />; }\nexport function shared() { return <b />; }\nconst get = GET(async () => {\n  \"use server\";\n  return [markup(1), shared()];\n});\nconst view = client();";
    assert_eq!(
        server(
            source,
            &["<ul>{rows}</ul>", "<p />", "<b />", "return [markup(1)"]
        ),
        ["<ul>{rows}</ul>", "return [markup(1)"]
    );
    // To a fixed point: a helper only `markup` calls.
    let chained = format!(
        "function inner() {{ return <i />; }}\n{}",
        source.replace("<ul>{rows}</ul>", "<ul>{inner()}</ul>")
    );
    assert_eq!(server(&chained, &["<i />"]), ["<i />"]);
    // A module with the directive is server code throughout.
    assert_eq!(
        server(
            "\"use server\";\nexport function A() { return <a />; }",
            &["<a />"]
        ),
        ["<a />"]
    );
    // Without the directive, nothing is.
    assert!(server("function A() { return <a />; }", &["<a />"]).is_empty());
}

/// A walk that hands the finder only the nodes it reads finds what `find` finds.
#[test]
fn the_finder_reads_only_its_nodes() {
    use oxc_ast::AstKind;
    use oxc_ast_visit::Visit;
    use solid_semantic::components::Finder;
    struct Only(Finder, Vec<oxc_span::Span>);
    impl<'a> Visit<'a> for Only {
        fn enter_node(&mut self, kind: AstKind<'a>) {
            if Finder::reads(kind) {
                self.0.enter(kind);
            }
        }
        fn leave_node(&mut self, kind: AstKind<'a>) {
            if Finder::reads(kind) && self.0.leave(kind) {
                self.1.push(oxc_span::GetSpan::span(&kind));
            }
        }
    }
    let source = "export default (p, r) => <a>{(x) => <b />}</a>;\nconst o = { m() { return <i />; }, f: () => <u />, F: () => <v /> };\ncall({ f: () => <w /> });\nclass K { g = () => <s />; }\nconst row = function Row() { return HOC(() => <q />); };\nxs.map((x) => <li />);";
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let _scoping = build_scoping(&module);
    let mut only = Only(Finder::default(), Vec::new());
    only.visit_program(&module.program);
    assert_eq!(only.1, ComponentShapes::find(&module.program).spans());
    // `F`, and `f` in the object passed to a call: a lowercase key elsewhere is a helper.
    assert_eq!(only.1.len(), 4);
}

/// Many server functions and many queries: each query is a binary search over the outermost
/// server spans, not a scan of all of them (40k × 40k scans took seconds). Counted work
/// (`solid_kernel::work`: each span a query looks at), never timed.
#[test]
fn server_only_queries_scale_with_many_server_functions() {
    /// A module parsed once (its allocator leaked), with its server-only spans.
    struct Found {
        source: String,
        only: ServerOnly,
    }
    scaling::assert_linear(
        "ServerOnly::holds, many server functions",
        2_000,
        |count| {
            let mut source = String::new();
            for index in 0..count {
                source.push_str(&format!(
                    "export async function s{index}() {{ \"use server\"; return {index}; }}\n"
                ));
            }
            let allocator: &'static Allocator = Box::leak(Box::default());
            let text: &'static str = Box::leak(source.clone().into_boxed_str());
            let document = Document::new(text, "test.tsx");
            let module = Box::leak(Box::new(solid_syntax::parse(allocator, &document).unwrap()));
            let scoping = build_scoping(module);
            let only = ServerOnly::find(module, &scoping, "use server");
            (Found { source, only }, count)
        },
        |(found, count)| {
            let mut inside = 0;
            for (at, _) in found.source.match_indices("return") {
                let at = at as u32;
                inside += usize::from(found.only.holds(oxc_span::Span::new(at, at + 6)));
                // Between two functions: no span holds it.
                assert!(
                    !found
                        .only
                        .holds(oxc_span::Span::new(at.saturating_sub(40), at))
                );
            }
            assert_eq!(inside, *count);
        },
    );
}

#[test]
fn nested_and_unreferenced_server_spans_answer_as_before() {
    let source = "async function a() { \"use server\"; const f = () => { \"use server\"; return 1; }; return f; }\nfunction helper() { return 2; }\nasync function b() { \"use server\"; return helper(); }\nconst c = 3;";
    assert_eq!(
        server(
            source,
            &[
                "return 1",
                "return f",
                "return 2",
                "return helper()",
                "const c"
            ]
        ),
        ["return 1", "return f", "return 2", "return helper()"]
    );
}
