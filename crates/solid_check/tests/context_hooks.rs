//! Ruling UC, the importer's side (`CheckCx::executes_under_provider`, `CheckCx::uc_hook`): a
//! plain call of an imported context hook the host summarizes (`Host::ask_hook`) completes on a
//! component's render path beneath its providers. Each `"@key"` string literal is a marked node,
//! answered `key executes under_provider` in the client build (`P` proven, `U` unknown). The
//! base fact (`CheckCx::executes`, which fact F2 and the dead facts read) never sees the
//! premise; a rule that does not opt in reports the same with and without it. `solid_equiv`'s
//! `context_hooks` runs the same shapes.

mod support;

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Diagnostic, Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::executes::Exec;
use solid_semantic::host::{
    AskHook, AskInitialized, Build, Host, Initialized, RenderConfig, TypeScope,
};
use support::{BUILT_INS, dom_render, vite_render};

const IMPORTS: &str = "import { createSignal, createMemo, createEffect, createRoot } from 'solid-js';\nimport { render } from '@solidjs/web';\nimport { useDialog, useOther } from './dialog';\nimport * as dialog from './dialog';\n";

struct Probe;

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "test/context-hooks"
    }
    fn description(&self) -> &'static str {
        "executes, and executes under ruling UC, at each marked node"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(offset) = source[at..].find("\"@") {
            let start = at + offset;
            let end = source[start + 1..].find('"').unwrap() + start + 2;
            let key = &source[start + 2..end - 1];
            let span = Span::new(start as u32, end as u32);
            let letter = |exec: Exec| match exec {
                Exec::Proven => "P",
                Exec::Unknown(_) => "U",
            };
            found.push(format!(
                "{key} {} {}",
                letter(cx.executes(span, Build::Client)),
                letter(cx.executes_under_provider(span, Build::Client)),
            ));
            at = end;
        }
        if !found.is_empty() {
            cx.report(Span::new(0, 0), found.join("\n"), Vec::new());
        }
    }
}

/// What the host says: `./dialog` is an ES module that finishes running before the importer
/// (`Initialized::Evaluated`), whose `useDialog` is a context hook the project provides.
struct Hosted {
    hook: bool,
    test_module: bool,
}

const HOSTED: Hosted = Hosted {
    hook: true,
    test_module: false,
};

fn run(
    source: &str,
    render: &RenderConfig,
    hosted: &Hosted,
    rules: &[RuleSetting],
    dialect: SourceType,
) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, dialect)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let initialized =
        |specifier: &str, _: &str| (specifier == "./dialog").then_some(Initialized::Evaluated);
    let hook =
        |specifier: &str, name: &str| hosted.hook && specifier == "./dialog" && name == "useDialog";
    let options = AnalysisOptions {
        built_ins: &built_ins,
        host: Host {
            render,
            // No checking program holds the file (the rule's TypeScript gate).
            programs: TypeScope::Unchecked,
            test_module: hosted.test_module,
            ask_initialized: Some(AskInitialized(&initialized)),
            ask_hook: Some(AskHook(&hook)),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    solid_check::run(&module, &facts, None, &options, rules)
}

fn answers(body: &str, render: &RenderConfig, hosted: &Hosted) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    run(
        &source,
        render,
        hosted,
        &[RuleSetting::new(&Probe, Severity::Warning)],
        SourceType::tsx(),
    )
    .iter()
    .flat_map(|diagnostic| {
        diagnostic
            .message
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    })
    .collect()
}

/// The table: which chains take the premise, and which never do.
#[test]
fn render_path_alone() {
    let cases = [
        // Proven: an exported component (kobalte's `DialogContent`), the call before the node.
        (
            "export function Content() { const ctx = useDialog(); \"@content\"; return <div />; }",
            "content U P",
        ),
        // A local component an exported one renders.
        (
            "function Inner() { useDialog(); \"@inner\"; return <i />; }\nexport function Outer() { return <Inner />; }",
            "inner U P",
        ),
        // A compute function Solid runs at the component's creation.
        (
            "export function Memo() { const m = createMemo(() => { useDialog(); \"@memo\"; return 1; }); return <i>{m()}</i>; }",
            "memo U P",
        ),
        // Before the call: proven either way.
        (
            "export function Before() { \"@before\"; useDialog(); return <i />; }",
            "before P P",
        ),
        // A callback (an event handler): never the render path.
        (
            "export function Click() { return <button onClick={() => { useDialog(); \"@click\"; }} />; }",
            "click U U",
        ),
        // The module's own code, and a root it creates: no provider above it.
        (
            "useDialog();\n\"@module\";\nexport function M() { return <i />; }",
            "module U U",
        ),
        (
            "createRoot(() => { useDialog(); \"@root\"; });\nexport function R() { return <i />; }",
            "root U U",
        ),
        // A component the module's top level renders: the visible break (no provider there).
        (
            "function App() { useDialog(); \"@app\"; return <div />; }\nrender(() => <App />, document.body);",
            "app U U",
        ),
        // An exported plain function: called anywhere.
        (
            "export function helper() { useDialog(); \"@helper\"; return 1; }",
            "helper U U",
        ),
        // A local function the component calls (F1-D): not a chain of UC's.
        (
            "function read() { useDialog(); return 1; }\nexport function Direct() { read(); \"@direct\"; return <i />; }",
            "direct U U",
        ),
        // A hook with an argument, a hook the host does not summarize, a namespace member.
        (
            "export function Arg() { useDialog(1); \"@arg\"; return <i />; }",
            "arg U U",
        ),
        (
            "export function Other() { useOther(); \"@other\"; return <i />; }",
            "other U U",
        ),
        (
            "export function Ns() { dialog.useDialog(); \"@ns\"; return <i />; }",
            "ns U U",
        ),
        // Ruling U §5 11: a conditional callee, an alias, `.call`.
        (
            "export function Cond(props) { (props.a ? useDialog : useOther)(); \"@cond\"; return <i />; }",
            "cond U U",
        ),
        (
            "export function Alias() { const u = useDialog; u(); \"@alias\"; return <i />; }",
            "alias U U",
        ),
        (
            "export function Called() { useDialog.call(null); \"@called\"; return <i />; }",
            "called U U",
        ),
        // §5 13: no widening: a step after the hook that reads its result stays blocked.
        (
            "export function Wider() { const ctx = useDialog(); \"@hooked\"; ctx.generateId(\"x\"); \"@wider\"; return <i />; }",
            "hooked U P\nwider U U",
        ),
        // §5 5: after `await`, inside `createRoot`, a timer.
        (
            "export async function Later() { await 0; useDialog(); \"@later\"; return <i />; }",
            "later U U",
        ),
        (
            "export function Rooted() { createRoot(() => { useDialog(); \"@rooted\"; }); return <i />; }",
            "rooted U U",
        ),
        (
            "export function Timer() { setTimeout(() => { useDialog(); \"@timer\"; }); return <i />; }",
            "timer U U",
        ),
        // An optional call, a call through a local alias.
        (
            "export function Opt() { useDialog?.(); \"@opt\"; return <i />; }",
            "opt U U",
        ),
    ];
    let render = vite_render();
    for (body, expected) in cases {
        assert_eq!(
            answers(body, &render, &HOSTED),
            expected.lines().collect::<Vec<_>>(),
            "{body}"
        );
    }
}

/// The premise needs the whole host: the hook question, Vite's loader, Solid's renderer, a
/// module no test runner loads. Without one, nothing is proven past the call.
#[test]
fn premises_of_the_host() {
    let body = "export function Content() { useDialog(); \"@content\"; return <div />; }";
    assert_eq!(answers(body, &vite_render(), &HOSTED), ["content U P"]);
    let unhooked = Hosted {
        hook: false,
        test_module: false,
    };
    assert_eq!(answers(body, &vite_render(), &unhooked), ["content U U"]);
    // No Vite attested: the binding read itself is not proven (`Initialized::Evaluated`).
    assert_eq!(answers(body, &dom_render(), &HOSTED), ["content U U"]);
    let test = Hosted {
        hook: true,
        test_module: true,
    };
    assert_eq!(answers(body, &vite_render(), &test), ["content U U"]);
}

/// A rule that does not opt in reports the same with and without the premise: every rule but
/// `no-single-arg-create-effect`, over shapes where the premise moves `executes`.
#[test]
fn rules_that_do_not_opt_in_never_see_it() {
    let source = format!(
        "{IMPORTS}const [n, setN] = createSignal(0);\nexport function Content() {{\n  useDialog();\n  const [a, setA] = createSignal(0);\n  const m = createMemo(() => {{ setN(1); return a(); }});\n  createEffect(() => n());\n  if (a()) return null;\n  return <div>{{m()}}{{a() ? <i /> : null}}</div>;\n}}\n"
    );
    let render = RenderConfig {
        build: Ok(Build::Client),
        ..vite_render()
    };
    let unhooked = Hosted {
        hook: false,
        test_module: false,
    };
    for check in solid_check::RULES {
        let rules = [RuleSetting::new(*check, Severity::Warning)];
        for dialect in [SourceType::tsx(), SourceType::jsx()] {
            let with = run(&source, &render, &HOSTED, &rules, dialect);
            let without = run(&source, &render, &unhooked, &rules, dialect);
            if check.rule() == "solid/no-single-arg-create-effect" && dialect == SourceType::jsx() {
                // The source does move the premise: the reader that opts in reports more.
                assert_eq!((with.len(), without.len()), (1, 0));
            } else {
                assert_eq!(with, without, "{}", check.rule());
            }
        }
    }
}

/// The reader that opts in: its report after the hook's call, only with the premise (in
/// JavaScript: TypeScript reports the call in a file it checks).
#[test]
fn single_arg_effect_after_a_hook() {
    let rule = solid_check::rule("solid/no-single-arg-create-effect").unwrap();
    let rules = [RuleSetting::new(rule, Severity::Warning)];
    // A compile for the client build.
    let render = RenderConfig {
        build: Ok(Build::Client),
        ..vite_render()
    };
    let unhooked = Hosted {
        hook: false,
        test_module: false,
    };
    let reported = |body: &str, hosted: &Hosted| {
        let source = format!("{IMPORTS}{body}");
        run(&source, &render, hosted, &rules, SourceType::jsx())
            .iter()
            .map(|diagnostic| {
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect::<Vec<_>>()
    };
    let content =
        "export function Content() { useDialog(); createEffect(() => 1); return <div />; }";
    assert_eq!(reported(content, &HOSTED), ["createEffect(() => 1)"]);
    assert!(reported(content, &unhooked).is_empty());
    // A handler's: never.
    let click = "export function Click() { return <button onClick={() => { useDialog(); createEffect(() => 1); }} />; }";
    assert!(reported(click, &HOSTED).is_empty());
    // Before the hook: reported either way.
    let before = "export function Before() { createEffect(() => 1); useDialog(); return <div />; }";
    assert_eq!(reported(before, &HOSTED), ["createEffect(() => 1)"]);
    assert_eq!(reported(before, &unhooked), ["createEffect(() => 1)"]);
}

/// The visible break when the module's own top level also renders the local component (in
/// either order, through `render` or a bare element); an exported component its own module
/// renders; a hook caught by `try` (the node after runs whatever the hook does); a root inside
/// a compute; the export forms.
#[test]
fn render_path_visible_breaks_and_forms() {
    let cases = [
        (
            "function Inner() { useDialog(); \"@inner\"; return <i />; }\nexport function Outer() { return <Inner />; }\nrender(() => <Inner />, document.body);",
            "inner U U",
        ),
        (
            "export function Outer() { return <Inner />; }\nrender(() => <Inner />, document.body);\nfunction Inner() { useDialog(); \"@inner\"; return <i />; }",
            "inner U U",
        ),
        (
            "function Inner() { useDialog(); \"@inner\"; return <i />; }\nexport function Outer() { return <Inner />; }\nconst el = <Inner />;",
            "inner U U",
        ),
        (
            "export function Outer() { useDialog(); \"@outer\"; return <i />; }\nrender(() => <Outer />, document.body);",
            "outer U U",
        ),
        (
            "export function Outer() { try { useDialog(); } catch {} \"@outer\"; return <i />; }",
            "outer U P",
        ),
        (
            "export function Outer() { const r = createMemo(() => { createRoot(() => { useDialog(); \"@r\"; }); }); return <i />; }",
            "r U U",
        ),
        (
            "export default function Outer() { useDialog(); \"@d\"; return <i />; }",
            "d U P",
        ),
        (
            "export const Outer = () => { useDialog(); \"@a\"; return <i />; };",
            "a U P",
        ),
        (
            "export function Outer() { useDialog(); \"@a\"; return <i />; }\nexport function Twin() { return <Outer />; }",
            "a U U",
        ),
    ];
    let render = vite_render();
    let mut bad = Vec::new();
    for (body, expected) in cases {
        let got = answers(body, &render, &HOSTED);
        if got != expected.lines().collect::<Vec<_>>() {
            bad.push(format!("{body}\n  got {got:?} want {expected}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
