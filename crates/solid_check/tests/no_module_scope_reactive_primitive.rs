//! `solid/no-module-scope-reactive-primitive` on one module: the server build the host states
//! (an SSR compile), the call graph's primitive calls and setter uses, and the mode facts' reach
//! in the server build. The runtime's agreement (two requests on Solid 2.0.4's server build) is
//! `solid_equiv`'s (`tests/no_module_scope_reactive_primitive.rs`).

mod support;

use oxc_allocator::Allocator;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::Redirected;
use solid_semantic::host::{AskRedirects, Build, Host, Known, Platform, RenderConfig, Unbuilt};

const RULE: &str = "solid/no-module-scope-reactive-primitive";

/// An SSR compile's configuration (`solid_compile`): the server build, a server render.
fn ssr() -> RenderConfig {
    RenderConfig {
        build: Ok(Build::Server),
        server_render: Known::Known(true),
        generate: Known::Known(solid_semantic::host::OutputMode::Ssr),
        ..RenderConfig::UNKNOWN
    }
}

fn check(source: &str, render: &RenderConfig, redirects: Redirected) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let redirected = || redirects;
    let options = AnalysisOptions {
        host: Host {
            render,
            ask_redirects: Some(AskRedirects(&redirected)),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let rule = solid_check::rule(RULE).expect("a rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(rule, Severity::Warning)],
    )
    .iter()
    .map(|diagnostic| {
        assert_eq!(diagnostic.code, RULE);
        assert!(diagnostic.suggestions.is_empty(), "no fix");
        source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
    })
    .collect()
}

fn reported(source: &str) -> Vec<String> {
    check(source, &ssr(), Redirected::NONE)
}

#[track_caller]
fn silent(source: &str) {
    assert_eq!(reported(source), Vec::<String>::new(), "{source}");
}

const SIGNAL: &str = "import { createSignal, createStore } from \"solid-js\";\n";

/// A component the module renders, writing the module's state from its props.
fn leak(state: &str, write: &str) -> String {
    format!(
        "{SIGNAL}{state}\nfunction Child(props) {{\n  {write}\n  return <p>{{props.v}}</p>;\n}}\nexport function App(props) {{\n  return <div><Child v={{props.v}} /></div>;\n}}\n"
    )
}

#[test]
fn a_signal_a_rendered_component_writes() {
    let source = leak(
        "const [user, setUser] = createSignal(null);",
        "setUser(props.v);",
    );
    assert_eq!(reported(&source), ["createSignal(null)"]);
    let source = leak(
        "const [user, setUser] = createSignal({ name: \"\" });",
        "setUser(props.v);",
    );
    assert_eq!(reported(&source), ["createSignal({ name: \"\" })"]);
    // An exported setter: another module may write it back (sol-pr11 2).
    silent(&leak(
        "export const [user, setUser] = createSignal(null);",
        "setUser(props.user);",
    ));
    // Not a store: its server setter takes a draft function only (a value throws there).
    silent(&leak(
        "const [state, setState] = createStore({ items: [] });",
        "setState({ items: props.items });",
    ));
    silent(&leak(
        "const [state, setState] = createStore({ items: [] });",
        "setState((draft) => { draft.items = props.items; });",
    ));
    // In JSX.
    let source = format!(
        "{SIGNAL}const [a, setA] = createSignal(0);\nfunction Child(props) {{ return <p>{{setA(props.b)}}</p>; }}\nexport const App = (props) => <div><Child b={{props.b}} /></div>;\n"
    );
    assert_eq!(reported(&source), ["createSignal(0)"]);
    // A namespace import's member.
    let source = "import * as S from \"solid-js\";\nconst [a, setA] = S.createSignal(0);\nfunction Child(props) { setA(props.a); return <p />; }\nexport const App = (props) => <div><Child a={props.a} /></div>;\n";
    assert_eq!(reported(source), ["S.createSignal(0)"]);
}

/// Only an SSR compile proves the server build of a server render.
#[test]
fn only_in_the_server_build_of_a_server_render() {
    let source = leak(
        "const [user, setUser] = createSignal(null);",
        "setUser(props.v);",
    );
    let client = RenderConfig {
        build: Ok(Build::Client),
        ..RenderConfig::UNKNOWN
    };
    let project = RenderConfig {
        server_render: Known::Known(true),
        ..RenderConfig::UNKNOWN
    };
    // A Node build with no server render: the server entry, but no requests.
    let node = RenderConfig {
        server_render: Known::Known(false),
        ..RenderConfig::UNKNOWN
    }
    .resolved_with::<&str>(Platform::Node, None);
    assert_eq!(node.module_build(), Ok(Build::Server));
    let universal = RenderConfig {
        build: Err(Unbuilt::Universal),
        server_render: Known::Known(true),
        ..RenderConfig::UNKNOWN
    };
    for render in [
        client,
        project,
        node,
        universal,
        RenderConfig::UNKNOWN,
        RenderConfig {
            build: Ok(Build::Server),
            ..RenderConfig::UNKNOWN
        },
    ] {
        assert_eq!(
            check(&source, &render, Redirected::NONE),
            Vec::<String>::new(),
            "{render:?}"
        );
    }
    // A test runner's module: the build is the runner's.
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let render = ssr();
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            test_module: true,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let rule = solid_check::rule(RULE).unwrap();
    let found = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(rule, Severity::Warning)],
    );
    assert!(found.is_empty(), "{found:#?}");
}

/// Identity: Solid's own primitive, not redirected by the host.
#[test]
fn solid_s_primitive_only() {
    let source = leak(
        "const [user, setUser] = createSignal(null);",
        "setUser(props.v);",
    );
    assert_eq!(
        check(
            &source,
            &ssr(),
            Redirected::NONE.with(solid_semantic::calls::SolidPackage::SolidJs)
        ),
        Vec::<String>::new()
    );
    silent(
        "import { createSignal } from \"./solid\";\nconst [a, setA] = createSignal(0);\nfunction Child(props) { setA(props.a); return <p />; }\nexport const App = (props) => <div><Child a={props.a} /></div>;\n",
    );
    // A local alias of the primitive, a shadowed name.
    silent(
        "import { createSignal } from \"solid-js\";\nconst make = createSignal;\nconst [a, setA] = make(0);\nfunction Child(props) { setA(props.a); return <p />; }\nexport const App = (props) => <div><Child a={props.a} /></div>;\n",
    );
    silent(
        "import { createSignal } from \"solid-js\";\nconst [a, setA] = createSignal(0);\nfunction Child(props) { const setA = (v) => v; setA(props.a); return <p />; }\nexport const App = (props) => <div><Child a={props.a} /></div>;\n",
    );
}

/// Created once, at the top level, where the server build runs it.
#[test]
fn created_at_the_top_level_in_the_server_build() {
    // Per render: no shared state.
    silent(&format!(
        "{SIGNAL}function Child(props) {{ const [a, setA] = createSignal(0); setA(props.a); return <p />; }}\nexport const App = (props) => <div><Child a={{props.a}} /></div>;\n"
    ));
    // Not in the server build, or not proven to run there.
    for state in [
        "import { isServer } from \"@solidjs/web\";\nlet setA = (v) => {};\nif (!isServer) { [, setA] = createSignal(0); }",
        "import { isServer } from \"@solidjs/web\";\nconst [a, setA] = isServer ? [() => 0, (v) => {}] : createSignal(0);",
        "if (import.meta.env.SSR) { throw 0; }\nconst [a, setA] = createSignal(0);",
        "if (globalThis.flag) { throw 0; }\nconst [a, setA] = createSignal(0);",
        // A derived signal (a memo on the server), and a value that may be a function.
        "const [a, setA] = createSignal(() => 0);",
        "const [a, setA] = createSignal(initial);",
        // Not the standard tuple shape.
        "const pair = createSignal(0); const setA = pair[1];",
        "let [a, setA] = createSignal(0);",
        // Not a state primitive.
        "import { createOptimistic } from \"solid-js\";\nconst [a, setA] = createOptimistic(0);",
        // Through a helper or an IIFE (not followed).
        "const [a, setA] = (() => createSignal(0))();",
    ] {
        silent(&leak(state, "setA(props.v);"));
    }
}

/// Written where the server renders a request: a component's own body or JSX, rendered by a
/// tag M proves runs in the server build.
#[test]
fn written_by_a_server_render() {
    let state = "import { isServer } from \"@solidjs/web\";\nimport { createEffect, onSettled } from \"solid-js\";\nconst [a, setA] = createSignal(0);";
    for write in [
        // Client only, or later.
        "if (!isServer) setA(props.v);",
        "if (isServer) return <p />; setA(props.v);",
        "const click = () => setA(props.v);",
        "setTimeout(() => setA(props.v));",
        "createEffect(() => props.v, (v) => setA(v));",
        "onSettled(() => setA(props.v));",
        // Data decides, or a nested function.
        "if (props.flag) setA(props.v);",
        "[1].forEach(() => setA(props.v));",
        // The same value for every request, or an updater (not followed).
        "setA(1);",
        "setA(\"a\" + 1);",
        "setA((c) => c + 1);",
        // A spread, no argument.
        "setA(...props.list);",
        "setA();",
    ] {
        silent(&leak(state, write));
    }
    // A handler attribute.
    silent(&format!(
        "{SIGNAL}const [a, setA] = createSignal(0);\nfunction Child(props) {{ return <button onClick={{() => setA(props.v)}} />; }}\nexport const App = (props) => <div><Child v={{props.v}} /></div>;\n"
    ));
}

/// Research C1: `props.v` that every render site this module shows passes as one primitive the
/// constants know (or leaves absent: `undefined`) writes that constant on every request, as
/// `setA("seen")` does: silent, by the same decision. Two values, a value not known, a site not
/// seen or hiding its keys, a props object written, aliased or merged: reported as before.
#[test]
fn a_prop_every_site_passes_as_one_constant() {
    let module = |child: &str, app: &str| {
        format!(
            "{SIGNAL}const [a, setA] = createSignal(\"none\");\nconst K = \"seen\";\nfunction Child(props) {{ {child} return <p />; }}\nexport function App(props) {{ return <div>{app}</div>; }}\n"
        )
    };
    for (child, app) in [
        ("setA(props.v);", "<Child v=\"seen\" />"),
        (
            "setA(props.v);",
            "<Child v=\"seen\" /><Child v={\"seen\"} /><Child v={K} />",
        ),
        ("setA((props.v));", "<Child v={`seen`} />"),
        ("setA(props.v);", "<Child v={1} /><Child v={1} />"),
        ("setA(props.v);", "<Child v=\"x\" {...{ v: \"seen\" }} />"),
        // Absent at every site: `undefined`, as `setA(undefined)`.
        ("setA(props.w);", "<Child v={props.v} />"),
        // A key `Object.prototype` holds, passed at every site.
        ("setA(props.toString);", "<Child toString=\"seen\" />"),
    ] {
        silent(&module(child, app));
    }
    for (child, app) in [
        // Two values, or one site not known.
        ("setA(props.v);", "<Child v=\"a\" /><Child v=\"b\" />"),
        ("setA(props.v);", "<Child v=\"seen\" /><Child />"),
        (
            "setA(props.v);",
            "<Child v=\"seen\" /><Child v={props.v} />",
        ),
        // A new object at each render; a `let`; a value a condition chooses.
        ("setA(props.v);", "<Child v={{ n: 1 }} />"),
        ("setA(props.v);", "<Child v={[1]} />"),
        ("setA(props.v);", "<Child v={props.on ? \"a\" : \"b\"} />"),
        // An absent key `Object.prototype` holds: the prototype's.
        ("setA(props.toString);", "<Child />"),
        // The props object aliased first.
        ("const p = props; setA(p.v);", "<Child v=\"seen\" />"),
        // The value read is not `props.v` itself.
        (
            "setA(props.v + props.x);",
            "<Child v=\"seen\" x={props.v} />",
        ),
    ] {
        let source = module(child, app);
        assert_eq!(reported(&source), ["createSignal(\"none\")"], "{source}");
    }
    // The props object written, merged or reassigned before the write, or read through a
    // parameter's pattern: C1 does not follow them, but silent now (research F1, #267): a step
    // before the write that the shared completion list does not prove completes (a call, a
    // member write or read, `+`, a destructuring pattern), so the write is not proven to run.
    // Recall losses: each write runs.
    for (child, app) in [
        (
            "props.v = String(Math.random()); setA(props.v);",
            "<Child v=\"seen\" />",
        ),
        (
            "Object.assign(props, { v: props.x }); setA(props.v);",
            "<Child v=\"seen\" x={props.v} />",
        ),
        (
            "Object.defineProperty(props, \"v\", { value: props.x }); setA(props.v);",
            "<Child v=\"seen\" x={props.v} />",
        ),
        (
            "const q = arguments[0]; q.v = q.x; setA(props.v);",
            "<Child v=\"seen\" x={props.v} />",
        ),
        (
            "props = { v: String(Math.random()) }; setA(props.v);",
            "<Child v=\"seen\" />",
        ),
        (
            "if (props.x) props = { v: props.x }; setA(props.v);",
            "<Child v=\"seen\" x={props.v} />",
        ),
        (
            "arguments[0] = { v: props.x }; setA(props.v);",
            "<Child v=\"seen\" x={props.v} />",
        ),
    ] {
        silent(&module(child, app));
    }
    silent(&format!(
        "{SIGNAL}const [a, setA] = createSignal(\"none\");\nfunction Child({{ v }}) {{ setA(v); return <p />; }}\nexport function App(props) {{ return <div><Child v=\"seen\" /></div>; }}\n"
    ));
    // Also rendered by a row callback: each row its own value.
    let source = format!(
        "{SIGNAL}const [a, setA] = createSignal(\"none\");\nconst ROWS = [{{ v: \"seen\" }}, {{ v: \"seen\" }}];\nfunction Child(props) {{ setA(props.v); return <p />; }}\nexport function App(props) {{ return <div><Child v=\"seen\" />{{ROWS.map(Child)}}</div>; }}\n"
    );
    assert_eq!(reported(&source), ["createSignal(\"none\")"]);
}

/// The component runs in a server render: rendered by a tag the server build runs, and nothing
/// else runs it.
#[test]
fn rendered_by_a_server_tag() {
    let state = format!(
        "{SIGNAL}import {{ isServer }} from \"@solidjs/web\";\nimport {{ Show }} from \"solid-js\";\nconst [a, setA] = createSignal(0);\nfunction ok() {{ return 1; }}\nfunction Child(props) {{ setA(props.v); return <p />; }}\n"
    );
    for app in [
        // Exported: another module renders it (not followed).
        "export { Child };",
        "export const App = (props) => Child(props);",
        // Never rendered.
        "export const App = (props) => <div />;",
        // A tag the client alone renders, in a handler, or a component's children.
        "export const App = (props) => <div>{isServer ? null : <Child v={props.v} />}</div>;",
        "export const App = (props) => <button onClick={() => <Child v={props.v} />} />;",
        "export const App = (props) => <Show when={props.on}><Child v={props.v} /></Show>;",
        // A native element's `ref` beside a spread whose evaluation calls nothing: the server
        // drops it with the JSX in it (official 2.0.3 and the Babel plugin alike).
        "export const App = (props) => <div {...props} ref={<Child v={props.v} />} />;",
        "export const App = (props) => <div ref={<Child v={props.v} />} {...props} />;",
        "export const App = (props) => <div {...props} ref={props.on ? <Child v={props.v} /> : undefined} />;",
        // One that calls something the server keeps (`ssrElement`'s last argument, run after
        // the spread's attributes), but #276: the spread, and a call of a prop (`props.f` may
        // be absent: a throw, `Child` never runs; official 2.0.3 under 2.0.4, solid_equiv), are
        // steps before the tag no fact proves complete. Silent; the spread a recall loss.
        "export const App = (props) => <div {...props} ref={(props.f(), <Child v={props.v} />)} />;",
        "export const App = (props) => <div {...props} ref={(ok(), <Child v={props.v} />)} />;",
        "export const App = (props) => <div ref={(props.f(), <Child v={props.v} />)} />;",
    ] {
        silent(&format!("{state}{app}\n"));
    }
    // The server evaluates one without a spread, or one that calls something proven to return.
    for app in [
        "export const App = (props) => <div ref={<Child v={props.v} />} />;",
        "export const App = (props) => <div ref={(ok(), <Child v={props.v} />)} />;",
    ] {
        assert_eq!(
            reported(&format!("{state}{app}\n")),
            ["createSignal(0)"],
            "{app}"
        );
    }
}

/// Nothing in server-only code (`"use server"`).
#[test]
fn not_in_server_only_code() {
    silent(
        "\"use server\";\nimport { createSignal } from \"solid-js\";\nconst [a, setA] = createSignal(0);\nfunction Child(props) { setA(props.v); return <p />; }\nexport const App = (props) => <div><Child v={props.v} /></div>;\n",
    );
}

#[test]
fn message() {
    let source = leak(
        "const [user, setUser] = createSignal(null);",
        "setUser(props.v);",
    );
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let render = ssr();
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let rule = solid_check::rule(RULE).unwrap();
    let found = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(rule, Severity::Error)],
    );
    assert_eq!(found.len(), 1);
    assert!(
        found[0]
            .message
            .contains("for every render it runs (each request, or each page it prerenders)")
    );
    assert_eq!(found[0].severity, Severity::Error);
}

/// The tag's holder is a component the module renders or an export: not a callback passed
/// anywhere, not the module body.
#[test]
fn the_tag_s_holder_is_rendered() {
    let state = format!(
        "{SIGNAL}const [a, setA] = createSignal(0);\nfunction Child(props) {{ setA(props.v); return <p />; }}\n"
    );
    for app in [
        "export const App = (props) => <div>{noop(() => <Child v={props.v} />)}</div>;",
        "const el = <Child v={1} />;\nexport const App = () => el;",
        "function Unused(props) { return <Child v={props.v} />; }",
    ] {
        silent(&format!("{state}{app}\n"));
    }
    // Two levels: the component between is not proven to run (sol-pr11 1: it may be in a dead
    // branch, a handler or a detached cycle), so silent even where it does.
    silent(&format!(
        "{state}function Middle(props) {{ return <section><Child v={{props.v}} /></section>; }}\nexport default function App(props) {{ return <div><Middle v={{props.v}} /></div>; }}\n"
    ));
}

fn many(n: usize, item: impl Fn(usize) -> String, separator: &str) -> String {
    (0..n).map(item).collect::<Vec<_>>().join(separator)
}

/// n top-level signals, each written by its own component, all rendered by one export; n
/// writes of one setter in one component rendered at n tags (each component's sites are read
/// once, not once per write).
#[test]
fn many_signals_writes_and_tags_cost_linear_work() {
    support::scaling::assert_linear(
        "signals, each with a writer",
        32,
        |n| {
            format!(
                "{SIGNAL}{}\n{}\n{}\n",
                many(
                    n,
                    |i| format!("const [a{i}, setA{i}] = createSignal({i});"),
                    "\n"
                ),
                many(
                    n,
                    |i| format!("function C{i}(props) {{ setA{i}(props.v); return <p />; }}"),
                    "\n"
                ),
                // #276: one export each, as a component tag before another's may throw.
                many(
                    n,
                    |i| format!(
                        "export const App{i} = (props) => <div><C{i} v={{props.v}} /></div>;"
                    ),
                    "\n"
                )
            )
        },
        |source| {
            assert_eq!(
                reported(source).len(),
                source.matches("createSignal(").count()
            )
        },
    );
    support::scaling::assert_linear(
        "writes and tags of one component",
        32,
        |n| {
            format!(
                "{SIGNAL}const [a, setA] = createSignal(0);\nfunction Child(props) {{ {} return <p />; }}\nexport const App = (props) => <div>{}</div>;\n",
                many(n, |i| format!("setA(props.v{i});"), " "),
                many(n, |_| "<Child v={props.v} />".to_owned(), "")
            )
        },
        // More than one write: silent (sol-pr11 2), the uses still read once.
        |source| silent(source),
    );
}

/// sol-pr11's reproducers: each is silent.
#[test]
fn review_reproducers_are_silent() {
    let head = "import { createSignal, onCleanup } from \"solid-js\";\nconst [a, setA] = createSignal(\"none\");\n";
    for rest in [
        // 1. A writer under a component no chain from the export proves runs.
        "function Child(p) { setA(p.v); return <i>{a()}</i>; }\nfunction Parent(p) { return <Child v={p.v}/>; }\nexport function App(p) { return <main><b>{a()}</b>{false && <Parent v={p.v}/>}</main>; }",
        "function Child(p) { setA(p.v); return <i>{a()}</i>; }\nfunction Left(p) { return <><Child v={p.v}/><Right v={p.v}/></>; }\nfunction Right(p) { return <Left v={p.v}/>; }\nexport function App(p) { return <main>{a()}{p.v}</main>; }",
        "function Child(p) { setA(p.v); return <i>{a()}</i>; }\nfunction Middle(p) { return <section><Child v={p.v}/></section>; }\nexport function App(p) { return <main><button onClick={() => <Middle v={p.v}/>}/></main>; }",
        "function Child(p) { setA(p.v); return <i>{a()}</i>; }\nfunction Parent(p) { return <Child v={p.v}/>; }\nexport async function rpc(p) { \"use server\"; return <Parent v={p.v}/>; }\nexport function App(p) { return <main><b>{a()}</b>{p.v}</main>; }",
        // 2. The signal written back in the same render.
        "function Child(p) {\n  try { setA(p.v); return <i>{a()}</i>; }\n  finally { setA(\"none\"); }\n}\nexport function App(p) { return <main><b>{a()}</b><Child v={p.v}/></main>; }",
        "function Child(p) { setA(p.v); return <i>{a()}</i>; }\nexport function App(p) { setA(\"none\"); return <main><b>{a()}</b><Child v={p.v}/></main>; }",
        "function Child(p) { onCleanup(() => setA(\"none\")); setA(p.v); return <i>{a()}</i>; }\nexport function App(p) { return <main><Child v={p.v}/></main>; }",
        // 3. A value not proven to change the signal: an updater bound to a name, the current
        // value, a helper's result, an asserted updater.
        "const keep = x => x;\nfunction Child() { setA(keep); return <i>{a()}</i>; }\nexport function App() { return <Child/>; }",
        "function Child() { setA(a()); return <i>{a()}</i>; }\nexport function App() { return <Child/>; }",
        "function getFixed() { return a(); }\nfunction Child() { setA(getFixed()); return <i>{a()}</i>; }\nexport function App() { return <Child/>; }",
        "function Child() { setA(((x: string) => x) as any); return <i>{a()}</i>; }\nexport function App() { return <Child/>; }",
    ] {
        silent(&format!("{head}{rest}\n"));
    }
}

/// The rule under a project host that answers which builds load the module
/// (`Host::answers_loaded`): its reports, and the questions of each case left to the host.
fn asked(
    render: &RenderConfig,
    test_module: bool,
    source: &str,
) -> (Vec<String>, Vec<Vec<solid_check::types::Ask>>) {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let options = AnalysisOptions {
        host: Host {
            render,
            test_module,
            answers_loaded: true,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let rule = solid_check::rule(RULE).expect("a rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(rule, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    let text = |span: solid_kernel::Span| source[span.start as usize..span.end as usize].to_owned();
    (
        checked.diagnostics.iter().map(|d| text(d.span)).collect(),
        checked
            .pending
            .iter()
            .map(|case| {
                assert_eq!(
                    case.yes.iter().map(|d| text(d.span)).collect::<Vec<_>>(),
                    ["createSignal(null)"]
                );
                for question in &case.questions {
                    // `Ask::Rendered` names the exported function holding the tag.
                    if question.ask == solid_check::types::Ask::Rendered {
                        assert!(
                            text(question.span).starts_with("function App(props)"),
                            "{}",
                            text(question.span)
                        );
                    }
                }
                case.questions.iter().map(|question| question.ask).collect()
            })
            .collect(),
    )
}

/// The build fact (`solid_project::builds`): in a project host whose build is unknown only for
/// want of its module graph, the report is gated on `Ask::Rendered` at the exported holder (the
/// host answers yes only where a server build renders it per request, #147: loading the module
/// is not enough); not where the project says it has no
/// server render, nor for a test runner's file, nor a known build that is not the server's.
#[test]
fn gated_on_the_project_s_graph() {
    use solid_check::types::Ask;
    let source = leak(
        "const [user, setUser] = createSignal(null);",
        "setUser(props.v);",
    );
    let server_render = RenderConfig {
        server_render: Known::Known(true),
        ..RenderConfig::UNKNOWN
    };
    for render in [&RenderConfig::UNKNOWN, &server_render] {
        assert_eq!(
            asked(render, false, &source),
            (vec![], vec![vec![Ask::Rendered]])
        );
    }
    let no_server_render = RenderConfig {
        server_render: Known::Known(false),
        ..RenderConfig::UNKNOWN
    };
    assert_eq!(asked(&no_server_render, false, &source), (vec![], vec![]));
    assert_eq!(
        asked(&RenderConfig::UNKNOWN, true, &source),
        (vec![], vec![])
    );
    let client = RenderConfig {
        build: Ok(Build::Client),
        ..RenderConfig::UNKNOWN
    };
    assert_eq!(asked(&client, false, &source), (vec![], vec![]));
    // An SSR compile still reports at once.
    assert_eq!(
        asked(&ssr(), false, &source),
        (vec!["createSignal(null)".to_owned()], vec![])
    );
}

/// Issue #267 (the bank audit, S2): the docs' example with a throwing IIFE before the only
/// write. M proves the write runs whenever the body does; `executes` (research F1) does not
/// prove the body runs to it, so silent. Its calibration twin, the IIFE returning, still reports.
#[test]
fn a_write_after_a_throwing_iife_is_silent() {
    let module = |iife: &str| {
        format!(
            "// @ts-nocheck\nimport {{ createSignal }} from \"solid-js\";\nconst [user, setUser] = createSignal(\"none\");\nfunction Profile(props) {{\n  try {{ {iife}; setUser(props.user); }} catch {{}}\n  return <p>{{props.user}}</p>;\n}}\nexport const App = (props) => <main><Profile user={{props.user}} /><b>{{user()}}</b></main>;\n"
        )
    };
    silent(&module("(() => { throw 0; })()"));
    assert_eq!(
        reported(&module("(() => {})()")),
        ["createSignal(\"none\")"]
    );
    // The client build: the rule's gate, whichever.
    let client = RenderConfig {
        build: Ok(Build::Client),
        ..RenderConfig::UNKNOWN
    };
    for iife in ["(() => { throw 0; })()", "(() => {})()"] {
        assert_eq!(
            check(&module(iife), &client, Redirected::NONE),
            Vec::<String>::new()
        );
    }
}

/// Research F1, section S: each row silent, beside a control the rule reports (the same write
/// where it runs), so the silence is the row's. The rows M already decided stay silent; the
/// abrupt predecessors (S2) are `executes`' (`a_write_after_a_throwing_iife_is_silent`).
/// The runtime's verdicts: `solid_equiv`'s `tests/no_module_scope_reactive_primitive.rs`.
#[test]
fn section_s_rows_are_silent() {
    let head = format!(
        "{SIGNAL}import {{ Show }} from \"solid-js\";\nconst [a, setA] = createSignal(\"none\");\nfunction fail() {{ throw new Error(\"x\"); }}\nfunction pass() {{ return 1; }}\n"
    );
    let app = "export function App(props) { return <div><Child v={props.v} /></div>; }";
    let control = format!("function Child(props) {{ setA(props.v); return <p />; }}\n{app}");
    for (row, silent_body, live_body) in [
        (
            "S1 if (false)",
            "if (false) setA(props.v);",
            "if (true) setA(props.v);",
        ),
        (
            "S1 after a return",
            "return <p />; setA(props.v);",
            "setA(props.v); return <p />;",
        ),
        (
            "S1 a dead else if",
            "if (true) {} else if (props.v) setA(props.v);",
            "if (false) {} else setA(props.v);",
        ),
        // The control without the loop: a loop before the write is not proven to end, even
        // `while (false) {}` (a recall loss).
        (
            "S1 after while (true) {}",
            "while (true) {} setA(props.v);",
            "setA(props.v);",
        ),
        (
            "S2 a throwing helper",
            "try { fail(); setA(props.v); } catch {}",
            "try { pass(); setA(props.v); } catch {}",
        ),
        (
            "S2 a throwing IIFE",
            "try { (() => { throw 0; })(); setA(props.v); } catch {}",
            "try { (() => 0)(); setA(props.v); } catch {}",
        ),
        (
            "S2 null.x",
            "try { null.x; setA(props.v); } catch {}",
            // `({}).x` is a member read, which may run a getter: not proven either.
            "try { null; setA(props.v); } catch {}",
        ),
        (
            "S2 a temporal dead zone",
            "try { late; setA(props.v); } catch {} const late = 1;",
            "const late = 1; try { late; setA(props.v); } catch {}",
        ),
        (
            "S3 a function never called",
            "function never() { setA(props.v); }",
            "setA(props.v);",
        ),
        (
            "S3 forEach on []",
            "[].forEach(() => setA(props.v));",
            "setA(props.v);",
        ),
    ] {
        let child =
            |body: &str| format!("{head}function Child(props) {{ {body} return <p />; }}\n{app}\n");
        assert_eq!(reported(&child(silent_body)), Vec::<String>::new(), "{row}");
        assert_eq!(
            reported(&child(live_body)),
            ["createSignal(\"none\")"],
            "{row}: control"
        );
    }
    // S8, an exported writer the module's export renders: live (the render runs it, whoever
    // else may), reported.
    assert_eq!(
        reported(&format!(
            "{head}export function Child(props) {{ setA(props.v); return <p />; }}\n{app}\n"
        )),
        ["createSignal(\"none\")"]
    );
    // The module throws at load after the signal: the server renders nothing of it.
    for tail in ["(() => { throw 0; })();", "null.x;"] {
        assert_eq!(
            reported(&format!("{head}{control}\n{tail}\n")),
            Vec::<String>::new(),
            "S2 at the top level: {tail}"
        );
    }
    // The component itself never invoked: each beside the control above.
    assert_eq!(
        reported(&format!("{head}{control}\n")),
        ["createSignal(\"none\")"]
    );
    let child = "function Child(props) { setA(props.v); return <p />; }";
    for (row, rest) in [
        (
            "S2 an await that never settles",
            "async function Child(props) { await new Promise(() => {}); setA(props.v); return <p />; }\nexport function App(props) { return <div><Child v={props.v} /></div>; }",
        ),
        (
            "S3 a generator",
            "function* Child(props) { setA(props.v); }\nexport function App(props) { return <div><Child v={props.v} /></div>; }",
        ),
        (
            "S3 under <Show when={false}>",
            &format!(
                "{child}\nexport function App(props) {{ return <div><Show when={{false}}><Child v={{props.v}} /></Show></div>; }}"
            ),
        ),
        (
            "S3 a wrapper that drops its children",
            &format!(
                "{child}\nfunction Wrap() {{ return <i />; }}\nexport function App(props) {{ return <div><Wrap><Child v={{props.v}} /></Wrap></div>; }}"
            ),
        ),
        (
            "S3 a local component never rendered",
            &format!("{child}\nexport function App(props) {{ return <div />; }}"),
        ),
        (
            "S8 a let callback",
            &format!("let Child = (props) => {{ setA(props.v); return <p />; }};\n{app}"),
        ),
        (
            "S8 an alias",
            &format!(
                "{child}\nconst Alias = Child;\nexport function App(props) {{ return <div><Alias v={{props.v}} /></div>; }}"
            ),
        ),
    ] {
        assert_eq!(
            reported(&format!("{head}{rest}\n")),
            Vec::<String>::new(),
            "{row}"
        );
    }
}

/// Ruling Mount (adviser rulings §7, `Entries::mount`): never for this rule. An importer reads
/// an exported component's returned value, so a write in a thunk or a `<For>` row there runs
/// in the server build too (`executes`' Mount-tagged answer), but the rule takes only the
/// shared answer: silent there, while the same write in the component's body is reported.
#[test]
fn never_takes_ruling_mount() {
    let header = "import { createSignal, For } from \"solid-js\";\nconst [a, setA] = createSignal(0);\nfunction Child(props) { setA(props.a); return <p />; }\n";
    assert_eq!(
        reported(&format!(
            "{header}export const App = (props) => [<p />, <Child a={{props.a}} />];\n"
        )),
        ["createSignal(0)"]
    );
    silent(&format!(
        "{header}export const App = (props) => [<p />, () => <Child a={{props.a}} />];\n"
    ));
    silent(&format!(
        "{header}export const App = (props) => <For each={{[1]}}>{{(i) => <Child a={{props.a}} />}}</For>;\n"
    ));
}

/// #276: the exported component must run through the writer's tag, and what the write's read
/// of the props runs at the tag (its getter, a spread) must be the premise's: a throw before
/// the tag (E1-E5), a sibling component that throws (E2), a getter (E7) or a spread (E8) that
/// throws stops the render before any write. Each row beside a control the rule reports.
#[test]
fn a_throw_before_the_writer_s_tag_is_silent() {
    let head = format!(
        "{SIGNAL}const [a, setA] = createSignal(\"none\");\nfunction boom() {{ throw new Error(\"x\"); }}\nfunction Reader() {{ return <p />; }}\nfunction Boom() {{ throw new Error(\"b\"); }}\nfunction Child(props) {{ setA(props.v); return <p />; }}\nfunction Other(props) {{ const w = props.w; return <p>{{w}}</p>; }}\n"
    );
    let app = |body: &str| format!("{head}export function App(props) {{ {body} }}\n");
    for (row, body) in [
        (
            "E1",
            "let x; try { (() => { throw 0; })(); x = <Child v={props.v} />; } catch {} return <div>{x}</div>;",
        ),
        (
            "E2",
            "return <div><Reader /><Boom /><Child v={props.v} /></div>;",
        ),
        (
            "E2 in a try",
            "try { return <div><Boom /><Child v={props.v} /></div>; } catch { return null; }",
        ),
        ("E3", "boom(); return <div><Child v={props.v} /></div>;"),
        ("E4", "null.x; return <div><Child v={props.v} /></div>;"),
        (
            "E5",
            "late; const late = 1; return <div><Child v={props.v} /></div>;",
        ),
        ("E7", "return <div><Child v={null.x} /></div>;"),
        ("E7 a call", "return <div><Child v={boom()} /></div>;"),
        ("E7 deeper", "return <div><Child v={props.v.w} /></div>;"),
        (
            "E7 a key passed twice",
            "return <div><Child v={props.v} v={null.x} /></div>;",
        ),
        ("E8", "return <div><Child {...null.x} v={props.v} /></div>;"),
        (
            "E8 marked",
            "return <div><Child w={/*@once*/ null.x} v={props.v} /></div>;",
        ),
    ] {
        assert_eq!(reported(&app(body)), Vec::<String>::new(), "{row}");
    }
    for (row, body) in [
        ("control", "return <div><Child v={props.v} /></div>;"),
        (
            "a props-blind sibling (M6 P3a)",
            "return <div><Reader /><Child v={props.v} /></div>;",
        ),
        (
            "a throw after the tag",
            "const x = <div><Child v={props.v} /></div>; boom(); return x;",
        ),
        (
            "premise reads",
            "return <div><Child v={props.on ? props.v : { n: [props.w, 1] }} /></div>;",
        ),
        (
            "another key's getter",
            "return <div><Child v={props.v} w={null.x} /></div>;",
        ),
    ] {
        assert_eq!(
            reported(&app(body)),
            ["createSignal(\"none\")"],
            "{row}: control"
        );
    }
    // The write reads `props.children`: its getter is the dynamic children's.
    let children = format!(
        "{SIGNAL}const [a, setA] = createSignal(\"none\");\nfunction boom() {{ throw new Error(\"x\"); }}\nfunction Child(props) {{ setA(props.children); return <p />; }}\n"
    );
    assert_eq!(
        reported(&format!(
            "{children}export function App(props) {{ return <div><Child>{{boom()}}</Child></div>; }}\n"
        )),
        Vec::<String>::new()
    );
    assert_eq!(
        reported(&format!(
            "{children}export function App(props) {{ return <div><Child>{{props.v}}</Child></div>; }}\n"
        )),
        ["createSignal(\"none\")"]
    );
    // A read past the prop (`props.v.n`) throws on a nullish value before the write: silent
    // where the tag passes `null`, `undefined`, nothing, or (two reads past) a literal; kept
    // on the premise's reads and (one read past) a literal that is never nullish.
    let deeper = |write: &str, tag: &str| {
        reported(&format!(
            "{SIGNAL}const [a, setA] = createSignal(\"none\");\nfunction Child(props) {{ setA({write}); return <p />; }}\nexport function App(props) {{ return <div>{tag}</div>; }}\n"
        ))
    };
    for (write, tag) in [
        ("props.v.n", "<Child v={null} />"),
        ("props.v.n", "<Child v={undefined} />"),
        ("props.v.n", "<Child />"),
        ("props.v.n", "<Child v={props.on ? null : props.v} />"),
        ("props.v.n", "<Child v={props.v ?? null} />"),
        ("props.v.n", "<Child v={props.v} v={null} />"),
        ("props.v.n.m", "<Child v={{}} />"),
        ("props.children.n", "<Child />"),
        (
            "props.children.n",
            "<Child children={props.v}>{null}</Child>",
        ),
    ] {
        assert_eq!(deeper(write, tag), Vec::<String>::new(), "{write} {tag}");
    }
    for (write, tag) in [
        ("props.v.n", "<Child v={props.v} />"),
        ("props.v.n.m", "<Child v={props.on ? props.v : props.w} />"),
        ("props.v.n", "<Child v={{ n: props.v }} />"),
        ("props.v.n", "<Child v={null} v={props.v} />"),
        ("props.children.n", "<Child children={props.v} />"),
    ] {
        assert_eq!(
            deeper(write, tag),
            ["createSignal(\"none\")"],
            "{write} {tag}: control"
        );
    }
    // Recall lost (#276): steps `executes` does not prove before the tag, each a write at
    // runtime. A sibling component that reads the props (the export's `props.v` may run a
    // getter), a spread on the tag (copied when the tag builds its props).
    for body in [
        "return <div><Other w={props.w} /><Child v={props.v} /></div>;",
        "return <div><Child {...props} v=\"seen\" /></div>;",
        "return <div><Child v=\"seen\" {...props} /></div>;",
        "return <div><Child {...{ get v() { return String(Math.random()); } }} /></div>;",
    ] {
        assert_eq!(reported(&app(body)), Vec::<String>::new(), "{body}");
    }
}

/// #276 with a one-argument `createEffect` before the writer's tag: Solid 2.0.4's server build
/// (`serverEffect`) runs its compute at once and rethrows, so the export runs through the tag
/// only where that compute is proven to return; a host call (`console.log`) is not.
#[test]
fn a_one_argument_effect_before_the_tag_runs_its_compute() {
    let head = "import { createSignal, createEffect } from \"solid-js\";\nconst [a, setA] = createSignal(\"\");\nfunction G(props) { setA(props.who); return <p>{a()}</p>; }\n";
    let app = |body: &str| {
        format!(
            "{head}export function App(props) {{ {body} return <main><G who={{props.who}} /></main>; }}\n"
        )
    };
    for body in [
        "",
        "createEffect(() => 1);",
        "createEffect(() => { return \"app\"; });",
        "createEffect(() => 1, () => {});",
    ] {
        assert_eq!(reported(&app(body)), ["createSignal(\"\")"], "{body}");
    }
    for body in [
        "createEffect(() => { throw new Error(\"x\"); });",
        "createEffect(() => null.x);",
        "createEffect(() => console.log(\"app\"));",
        "const f = () => 1; createEffect(f);",
        "createEffect(...[() => 1]);",
        "createEffect(() => 1, { name: \"e\" });",
        // The server calls `fn(undefined)`: a default or a destructured parameter runs (review).
        "createEffect((x = null.y) => 1);",
        "createEffect(({ a }) => 1);",
        "createEffect(([a]) => 1);",
        "createEffect((x) => x.y);",
        "createEffect(function () { return this.x; });",
        // An async function or a generator: not proven (a rejection is unhandled).
        "createEffect(async () => { throw new Error(\"x\"); });",
        "createEffect(async () => 1);",
        "createEffect(function* () {});",
        // The effect function a second argument passes: not this claim.
        "createEffect(() => { throw 1; }, undefined);",
    ] {
        silent(&app(body));
    }
}
