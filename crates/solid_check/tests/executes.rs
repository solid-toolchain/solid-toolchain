//! Executes (research F1, `CheckCx::executes`): the checklist's section S rows S1–S3 against the
//! fact itself, and the shapes a reviewer would try to make it say `Proven` for code that never
//! runs. Each `"@key"` string literal is a marked node, as each range `/*<key*/ … /*>*/`; the
//! answer is asked in both builds. Each range `/*{key*/ … /*}*/` is a function whose creation
//! is asked (`CheckCx::created`). `solid_equiv`'s `executes` runs the runtime side of the same
//! shapes.

mod support;

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::executes::Exec;
use solid_semantic::host::{Build, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;

const IMPORTS: &str = "import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createRoot, Show, For } from 'solid-js';\nimport { isServer } from '@solidjs/web';\n";

/// Reports each marked node's answers, `key client server` (`P` proven, `U` unknown): each
/// `"@key"` string literal, then each range `/*<key*/ … /*>*/` (a whole expression).
struct Probe;

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "test/executes"
    }
    fn description(&self) -> &'static str {
        "the executes answer at each marked node"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(offset) = source[at..].find("\"@") {
            let start = at + offset;
            let end = source[start + 1..].find('"').unwrap() + start + 2;
            let key = &source[start + 2..end - 1];
            let bare = Span::new(start as u32, end as u32);
            // Asked also over the parentheses around it, if any (the parser keeps none: the
            // answer must be the operand's, review of #F1).
            let (mut open, mut close) = (start, end);
            let bytes = source.as_bytes();
            while open > 0 && bytes[open - 1] == b'(' && bytes.get(close) == Some(&b')') {
                open -= 1;
                close += 1;
            }
            let wrapped = Span::new(open as u32, close as u32);
            let answer = |span, build| match cx.executes(span, build) {
                Exec::Proven => "P",
                Exec::Unknown(_) => "U",
            };
            let answers = |span| {
                format!(
                    "{} {}",
                    answer(span, Build::Client),
                    answer(span, Build::Server)
                )
            };
            found.push(format!("{key} {}", answers(bare)));
            if wrapped != bare && answers(wrapped) != answers(bare) {
                found.push(format!("{key} wrapped {}", answers(wrapped)));
            }
            at = end;
        }
        let mut at = 0;
        while let Some(offset) = source[at..].find("/*<") {
            let open = at + offset;
            let close = source[open..].find("*/").unwrap() + open;
            let key = &source[open + 3..close];
            let start = close + 2;
            let end = source[start..].find("/*>*/").unwrap() + start;
            let span = Span::new(start as u32, end as u32);
            let answer = |build| match cx.executes(span, build) {
                Exec::Proven => "P",
                Exec::Unknown(_) => "U",
            };
            found.push(format!(
                "{key} {} {}",
                answer(Build::Client),
                answer(Build::Server)
            ));
            at = end;
        }
        let mut at = 0;
        while let Some(offset) = source[at..].find("/*{") {
            let open = at + offset;
            let close = source[open..].find("*/").unwrap() + open;
            let key = &source[open + 3..close];
            let start = close + 2;
            let end = source[start..].find("/*}*/").unwrap() + start;
            let span = Span::new(start as u32, end as u32);
            let answer = |build| match cx.created(span, build) {
                Exec::Proven => "P",
                Exec::Unknown(_) => "U",
            };
            found.push(format!(
                "{key} created {} {}",
                answer(Build::Client),
                answer(Build::Server)
            ));
            at = end;
        }
        for message in found {
            cx.report(Span::new(0, 0), message, Vec::new());
        }
    }
}

fn answers(body: &str) -> Vec<String> {
    answers_under(body, None)
}

/// [`answers`] under a host attesting `generate` as `output`.
fn answers_under(body: &str, output: Option<OutputMode>) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let render = support::attesting(
        RenderConfig {
            generate: output.map_or(Known::Unknown, Known::Known),
            ..Default::default()
        },
        &AnalysisOptions::default(),
    );
    let options = AnalysisOptions {
        host: solid_semantic::host::Host {
            render: &render,
            ..Default::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&Probe, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect()
}

/// Each case: the body after [`IMPORTS`], and each marked key's `key client server`.
const CASES: &[(&str, &str, &[&str])] = &[
    // Entries and invocation that hold.
    ("the module body", "void \"@a\";", &["a P P"]),
    (
        "an exported component",
        "export function App() { void \"@a\"; return <p />; }",
        &["a P P"],
    ),
    // Ruling E is opt-in (`Entries::exported_functions`): the shared answer, every rule's but
    // the store rule's, never counts an exported function that is not component-shaped.
    (
        "an exported function (ruling E, not opted in)",
        "export function start() { void \"@a\"; createMemo(() => { void \"@b\"; return 1; }); setTimeout(() => { void \"@c\"; }); }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "an exported arrow component",
        "export const App = () => { void \"@a\"; return <p />; };",
        &["a P P"],
    ),
    (
        "a local component an exported one renders",
        "function Row() { void \"@a\"; return <i />; }\nexport function App() { return <div><Row /></div>; }",
        &["a P P"],
    ),
    (
        "a local component rendered from the module's own code",
        "function Row() { void \"@a\"; return <i />; }\nconst view = <Row />;",
        &["a P P"],
    ),
    (
        "a memo's compute function in an exported component",
        "export function App() { createMemo(() => { void \"@a\"; return 1; }); return <p />; }",
        &["a P P"],
    ),
    (
        "an effect's compute half (its effect half is not an entry)",
        "export function App() { createEffect(() => { void \"@a\"; }, () => { void \"@b\"; }); return <p />; }",
        &["a P P", "b U U"],
    ),
    (
        "a render effect's compute half",
        "export function App() { createRenderEffect(() => { void \"@a\"; }, () => {}); return <p />; }",
        &["a P P"],
    ),
    (
        "a call of a module function that returns, before it",
        "function ok() { return 1; }\nexport function App() { ok(); void \"@a\"; return <p />; }",
        &["a P P"],
    ),
    (
        "isServer decides the build",
        "export function App() { if (isServer) { void \"@s\"; } if (!isServer) { void \"@c\"; } return <p />; }",
        &["s U P", "c P U"],
    ),
    (
        "an exported component reads a module binding declared after it",
        "export function App() { late; void \"@a\"; return <p />; }\nconst late = 1;",
        &["a P P"],
    ),
    // S1: dead paths.
    (
        "S1 if (false)",
        "export function App() { if (false) { void \"@a\"; } return <p />; }",
        &["a U U"],
    ),
    (
        "S1 after an unconditional return",
        "export function App() { return <p />; void \"@a\"; }",
        &["a U U"],
    ),
    (
        "S1 after a throw",
        "export function App() { throw new Error(); void \"@a\"; }",
        &["a U U"],
    ),
    (
        "S1 a dead else if",
        "export function App(props) { if (true) {} else if (props.x) { void \"@a\"; } return <p />; }",
        &["a U U"],
    ),
    (
        "S1 a dead enclosing if",
        "export function App() { if (false) { if (true) { void \"@a\"; } } return <p />; }",
        &["a U U"],
    ),
    (
        "S1 after a return under a data condition",
        "export function App(props) { if (props.x) return <p />; void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "S1 after while (true)",
        "export function App() { while (true) {} void \"@a\"; }",
        &["a U U"],
    ),
    (
        "S1 a hoisted function after a return, never called",
        "export function App() { return <p />; function Helper() { void \"@a\"; } }",
        &["a U U"],
    ),
    (
        "S1 a hoisted component after a return, rendered by it (it runs)",
        "export function App() { return <div><Helper /></div>; function Helper() { void \"@a\"; return null; } }",
        &["a P P"],
    ),
    // S2: an abrupt predecessor.
    (
        "S2 a module helper that throws",
        "function assertServer() { throw new Error(\"server only\"); }\nexport function App() { assertServer(); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "S2 invariant(isServer)",
        "function invariant(ok) { if (!ok) throw new Error(); }\nexport function App() { invariant(isServer); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "S2 null.x",
        "export function App() { const n = null; n.x; void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "S2 a temporal dead zone read on a module-level render",
        "function Row() { late; void \"@a\"; return null; }\nconst view = <Row />;\nconst late = 1;",
        &["a U U"],
    ),
    (
        "S2 a component read in its temporal dead zone",
        "const view = <Row />;\nconst Row = () => { void \"@a\"; return null; };",
        &["a U U"],
    ),
    (
        "S2 createStore(null)",
        "export function App() { const [s] = createStore(null); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "S2 createStore over a plain object completes",
        "export function App() { const [s, set] = createStore({ a: 1 }); void \"@a\"; return <p />; }",
        &["a P P"],
    ),
    (
        "S2 an options object with a __proto__ getter",
        "export function App() { const [s] = createSignal(0, { __proto__: { get equals() { throw 0; } } }); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "S2 a lazy memo",
        "export function App() { createMemo(() => { void \"@a\"; return 1; }, { lazy: true }); return <p />; }",
        &["a U U"],
    ),
    (
        "S2 an await that never settles",
        "export async function App() { await new Promise(() => {}); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "S2 a throwing effect compute before it: the server build rethrows",
        "export function App() { createEffect(() => { throw new Error(); }, () => {}); void \"@a\"; return <p />; }",
        &["a P U"],
    ),
    (
        "S2 a module that may throw at load exports nothing anyone renders",
        "export function App() { void \"@a\"; return <p />; }\nboom();",
        &["a U U"],
    ),
    // Ruling L: an importer rendering an export implies the module loaded; what only another
    // module's code does at the top level (reading, calling, constructing an import's value)
    // does not stop the export. What the module itself evaluates still does.
    (
        "L a call of an import's call, given a component",
        "import { createX } from './x';\nexport function C() { void \"@a\"; return <p />; }\nexport const R = createX('/r')({ component: C, loader: async () => { throw 0; } });",
        &["a P P"],
    ),
    (
        "L reads, members, conversions, tags, new and patterns of imports' values",
        "import { f, ns as other } from 'lib';\nimport * as theme from './theme';\nconst a = f; const b = theme.colors.gray[600]; const c = `${theme.rgb(theme.hex(theme.colors.gray[400]))}`;\nconst d = other.css`x ${1}`; const e = new other.Thing({ k: [1] }); const { g, h } = f(); const [i] = other.pair();\nconst j = f().handler(() => 1)?.next?.(\"s\");\nexport const App = () => { void \"@a\"; return <p />; };",
        &["a P P"],
    ),
    (
        "L a member call of a module const holding an import's value",
        "import preview from './preview';\nconst meta = preview.meta({ title: 'x' });\nexport default meta;\nexport const Basic = meta.story({ render: () => <p /> });\nexport const App = () => { void \"@a\"; return <p />; };",
        &["a P P"],
    ),
    (
        "L twin: a module let holding an import's value is not followed",
        "import preview from './preview';\nlet meta = preview.meta({ title: 'x' });\nexport const Basic = meta.story({});\nexport const App = () => { void \"@a\"; return <p />; };",
        &["a U U"],
    ),
    (
        "L twin: a module const holding an import's value, read before its declaration",
        "import preview from './preview';\nexport const Basic = meta.story({});\nconst meta = preview.meta({ title: 'x' });\nexport const App = () => { void \"@a\"; return <p />; };",
        &["a U U"],
    ),
    (
        "L twin: a visible throw at the top level",
        "import { createX } from './x';\nexport function C() { void \"@a\"; return <p />; }\nexport const R = createX('/r')({ component: C });\nnull.x;",
        &["a U U"],
    ),
    (
        "L twin: a throw statement at the top level",
        "import { createX } from './x';\nexport function C() { void \"@a\"; return <p />; }\nconst R = createX();\nthrow new Error();",
        &["a U U"],
    ),
    (
        "L twin: an argument calling a local helper that throws",
        "import { createX } from './x';\nconst t = () => { throw 0; };\nexport function C() { void \"@a\"; return <p />; }\nexport const R = createX({ component: C, value: t() });",
        &["a U U"],
    ),
    (
        "L twin: an argument read in its temporal dead zone",
        "import { createX } from './x';\nexport function C() { void \"@a\"; return <p />; }\nexport const R = createX({ component: C, value: late });\nconst late = 1;",
        &["a U U"],
    ),
    (
        "L twin: a global the server lacks, passed",
        "import { createX } from './x';\nexport function C() { void \"@a\"; return <p />; }\nexport const R = createX(document.title);",
        &["a U U"],
    ),
    (
        "L a call of a module const holding an import's result",
        "import { createX } from './x';\nexport function C() { void \"@a\"; return <p />; }\nconst made = createX();\nmade();",
        &["a P P"],
    ),
    (
        "L twin: a call of a module let holding an import's result",
        "import { createX } from './x';\nexport function C() { void \"@a\"; return <p />; }\nlet made = createX();\nmade();",
        &["a U U"],
    ),
    (
        "L twin: a computed member under a key the module converts",
        "import { theme } from './theme';\nconst key = { toString() { throw 0; } };\nexport function C() { void \"@a\"; return <p />; }\nconst v = theme[key];",
        &["a U U"],
    ),
    (
        "L twin: a conversion of a local value",
        "import { theme } from './theme';\nconst o = { toString() { throw 0; } };\nexport function C() { void \"@a\"; return <p />; }\nconst v = `${o}`;",
        &["a U U"],
    ),
    (
        "L twin: Solid's own call at the top level is not foreign (useContext throws there in dev)",
        "import { useContext, createContext } from 'solid-js';\nconst Ctx = createContext();\nexport function C() { void \"@a\"; return <p />; }\nuseContext(Ctx);",
        &["a U U"],
    ),
    (
        "L: the module body's own sites after a foreign call still wait for it",
        "import { createX } from './x';\nfunction Row() { void \"@a\"; return null; }\ncreateX();\nconst view = <Row />;",
        &["a U U"],
    ),
    // S3: the function is never invoked.
    (
        "S3 a function never called",
        "function f() { void \"@a\"; }",
        &["a U U"],
    ),
    (
        "S3 a function called directly (not an entry)",
        "function f() { void \"@a\"; }\nf();",
        &["a U U"],
    ),
    (
        "S3 a generator, called",
        "function* rows() { void \"@a\"; }\nexport function App() { rows(); return <p />; }",
        &["a U U"],
    ),
    (
        "S3 a local component never rendered",
        "function Row() { void \"@a\"; return <i />; }\nexport function App() { return <p />; }",
        &["a U U"],
    ),
    (
        "S3 a local component under <Show when={false}>",
        "function Row() { void \"@a\"; return <i />; }\nexport function App() { return <Show when={false}><Row /></Show>; }",
        &["a U U"],
    ),
    (
        "S3 a wrapper that drops its children",
        "function Row() { void \"@a\"; return <i />; }\nfunction Drop(props) { return null; }\nexport function App() { return <Drop><Row /></Drop>; }",
        &["a U U"],
    ),
    (
        "S3 a render site in a .map over []",
        "function Row() { void \"@a\"; return <i />; }\nexport function App() { return <div>{[].map(() => <Row />)}</div>; }",
        &["a U U"],
    ),
    (
        "S3 <For each={[]}>",
        "function Row() { void \"@a\"; return <i />; }\nexport function App() { return <For each={[]}>{() => <Row />}</For>; }",
        &["a U U"],
    ),
    (
        "S3 a native element's handler in a JSX value never mounted",
        "export function App() { const view = <button onClick={() => { void \"@a\"; }} />; return <p />; }",
        &["a U U"],
    ),
    (
        "S3 a component in a JSX value never mounted (createComponent runs it)",
        "function Row() { void \"@a\"; return <i />; }\nexport function App() { const view = <Row />; return <p />; }",
        &["a P P"],
    ),
    (
        "S3 forEach over []",
        "export function App() { [].forEach(() => { void \"@a\"; }); return <p />; }",
        &["a U U"],
    ),
    (
        "S3 a native element's expression child",
        "export function App() { return <p>{\"@a\"}</p>; }",
        &["a U U"],
    ),
    // Self-review: shapes that must not be proven.
    (
        "a component reassigned before render",
        "let Row = () => { void \"@a\"; return null; };\nRow = () => null;\nexport function App() { return <div><Row /></div>; }",
        &["a U U"],
    ),
    (
        "queueMicrotask's callback",
        "export function App() { queueMicrotask(() => { void \"@a\"; }); return <p />; }",
        &["a U U"],
    ),
    (
        "createRoot with an immediately disposed root",
        "export function App() { createRoot((dispose) => { dispose(); void \"@a\"; }); return <p />; }",
        &["a U U"],
    ),
    (
        "a switch that falls through to it",
        "export function App() { switch (0) { case 0: case 1: void \"@a\"; } return <p />; }",
        &["a P P"],
    ),
    (
        "a switch case never taken",
        "export function App() { switch (2) { case 0: void \"@a\"; } return <p />; }",
        &["a U U"],
    ),
    (
        "a labelled break before it",
        "export function App(props) { out: { break out; void \"@a\"; } inner: { if (props.x) break inner; void \"@b\"; } return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "try { throw } finally { site } (it runs: a missed answer)",
        "export function App() { try { throw 0; } finally { void \"@a\"; } }",
        &["a U U"],
    ),
    (
        "try { site } catch {}",
        "export function App() { try { void \"@a\"; } catch {} return <p />; }",
        &["a P P"],
    ),
    (
        "a site in a loop body",
        "export function App() { for (const x of [1]) { void \"@a\"; } return <p />; }",
        &["a U U"],
    ),
    (
        "a recursive call before it",
        "function loop() { loop(); }\nexport function App() { loop(); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "a component cycle no entry reaches",
        "function A() { void \"@a\"; return <B />; }\nfunction B() { void \"@b\"; return <A />; }",
        &["a U U", "b U U"],
    ),
    (
        "a component cycle an entry reaches",
        "function A() { void \"@a\"; return <B />; }\nfunction B() { void \"@b\"; return <A />; }\nexport function App() { return <div><A /></div>; }",
        &["a P P", "b P P"],
    ),
    (
        "an exported let component reassigned (importers see the new value)",
        "export let App = () => { void \"@a\"; return <p />; };\nApp = () => null;",
        &["a U U"],
    ),
    (
        "an exported function declaration reassigned",
        "export function App() { void \"@a\"; return <p />; }\nApp = () => null;",
        &["a U U"],
    ),
    (
        "an exported component reassigned through a later export",
        "let App = () => { void \"@a\"; return <p />; };\nexport { App };\nfunction swap() { App = () => null; }",
        &["a U U"],
    ),
    (
        "an anonymous default export (no plain binding: not an entry, recall only)",
        "export default function () { void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "a named default export of a component",
        "export default function App() { void \"@a\"; return <p />; }",
        &["a P P"],
    ),
    // Review of #F1: a short-circuited operand, parenthesized (the span then starts at a `(`
    // no node holds).
    (
        "parenthesized short-circuited operands",
        "export function App(props) { props ?? (\"@a\"); !props && (\"@c\"); props ? 0 : (\"@d\"); undefined?.((\"@e\")); props || ((\"@f\")); return <p />; }",
        &["a U U", "c U U", "d U U", "e U U", "f U U"],
    ),
    (
        "a parenthesized operand that runs",
        "export function App(props) { (\"@a\"); props ?? 0; ((\"@b\")); return <p />; }",
        &["a P P", "b P P"],
    ),
    (
        "a parenthesized assignment in a short-circuit",
        "let x = 0;\nexport function App(props) { props ?? (x = \"@a\"); !props && (x = \"@c\"); return <p />; }",
        &["a U U", "c U U"],
    ),
    (
        "TypeScript wrappers around a short-circuited operand",
        "export function App(props) { props ?? (\"@a\" as string); props ?? (\"@c\" satisfies string); props ?? (\"@d\")!; return <p />; }",
        &["a U U", "c U U", "d U U"],
    ),
    (
        "under a data condition",
        "export function App(props) { if (!props) { (\"@a\"); } props && (\"@b\"); return <p />; }",
        &["a U U", "b U U"],
    ),
    // Review of #F1: a `var` holds its function only once its declarator ran.
    (
        "a var function called before its assignment",
        "const r = f(); void \"@a\";\nvar f = function () { return 1; };",
        &["a U U"],
    ),
    (
        "a var function called before its assignment, then an entry",
        "function Row() { void \"@b\"; return null; }\nf(); createMemo(() => { void \"@a\"; return 1; }); const view = <Row />;\nvar f = () => 1;",
        &["b U U", "a U U"],
    ),
    (
        "a var function called before its assignment, in a component",
        "export function App() { f(); void \"@a\"; var f = () => 1; return <p />; }",
        &["a U U"],
    ),
    (
        "a var function called after its assignment",
        "var f = () => 1;\nf(); void \"@a\";\nexport function App() { var g = () => 1; g(); void \"@b\"; return <p />; }",
        &["a P P", "b P P"],
    ),
    (
        "a var function assigned in a block, called after it",
        "if (Math.random()) { var f = () => 1; }\nf(); void \"@a\";",
        &["a U U"],
    ),
    (
        "a var function assigned in a switch case another case calls",
        "export function App(props) { switch (props.k) { case 0: var f = () => 1; case 1: f(); void \"@a\"; } return <p />; }",
        &["a U U"],
    ),
    (
        "a function declaration called before it is written",
        "const r = g(); void \"@a\";\nfunction g() { return 1; }",
        &["a P P"],
    ),
    (
        "a var component rendered before its assignment",
        "const el = <Row />; void \"@a\";\nvar Row = () => { void \"@b\"; return null; };",
        &["a U U", "b U U"],
    ),
    (
        "a helper calling a module var function (no chain: not proven)",
        "var f = () => 1;\nfunction g() { f(); return 1; }\ng(); void \"@a\";",
        &["a U U"],
    ),
    // Re-review of #F1 (B1): a step that runs before a later operand is judged where it
    // runs, not at the end of the expression holding it.
    (
        "a template substitution converted before the next one",
        "const o = { toString() { throw 0; } };\nexport function App() { `${{ toString() { throw 0; } }}${\"@a\"}`; `${o}${\"@b\"}`; return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "a template substitution converted after it",
        "export function App() { `${\"@a\"}${{ toString() { throw 0; } }}`; return <p />; }\nexport function B() { `${1}${null}${\"x\"}${\"@b\"}`; return <p />; }",
        &["a P P", "b P P"],
    ),
    (
        "a computed key converted before the value",
        "export function App() { ({ [{ toString() { throw 0; } }]: \"@a\" }); return <p />; }\nexport function B() { ({ [\"@b\"]: 1 }); return <p />; }",
        &["a U U", "b P P"],
    ),
    (
        "a member assignment's key converted after the right-hand side (V8, the specification)",
        "const o = { toString() { throw 0; } };\nexport function App() { const b = {}; b[o] = \"@a\"; return <p />; }",
        &["a P P"],
    ),
    (
        "a compound assignment reads its target first",
        "const o = { get b() { throw 0; } };\nconst k = \"b\";\nexport function App() { o.b += \"@a\"; x += \"@b\"; let x = 1; o[k] += \"@c\"; return <p />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "a logical assignment reads its target first",
        "const o = { get b() { throw 0; } };\nexport function App() { o.b ||= \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "a plain assignment writes after the right-hand side",
        "const c = 1;\nlet a;\nexport function App() { c += \"@a\"; return <p />; }\nexport function B() { y = \"@b\"; let y = 1; return <p />; }\nexport function C() { [a] = [\"@c\"]; return <p />; }",
        &["a P P", "b P P", "c P P"],
    ),
    (
        "a destructuring pattern runs after the value written after it",
        "const t = () => { throw 0; };\nconst o = {};\nlet x;\nexport function App() { const { [\"@a\"]: y } = t(); ({ [\"@b\"]: x } = t()); [o[\"@c\"]] = t(); const { [\"@d\"]: z } = { d: 1 }; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "a tagged template calls its tag after the substitutions",
        "const tag = () => { throw 0; };\nconst o = { get t() { throw 0; } };\nexport function App() { tag`${\"@a\"}`; o.t`${\"@b\"}`; return <p />; }",
        &["a P P", "b U U"],
    ),
    // Re-review of #F1 (B2): an operand ending where the node ends is judged.
    (
        "an operand that ends with the node",
        "const t = () => { throw 0; };\nconst g = () => 1;\nexport function App() { let x, y; /*<a*/x = t()/*>*/; /*<b*/void t()/*>*/; /*<c*/x = y = t()/*>*/; /*<d*/1 + t()/*>*/; /*<e*/g(t())/*>*/; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U"],
    ),
    (
        "the node's own step is not judged",
        "const t = () => { throw 0; };\nconst g = () => 1;\nexport function App() { let x; /*<a*/t()/*>*/; return <p />; }\nexport function B() { let x; /*<b*/x = g()/*>*/; /*<c*/void g()/*>*/; return <p />; }",
        &["a P P", "b P P", "c P P"],
    ),
    // Review of #F1, clean rows kept: default parameters, a switch on data, a generator
    // component, a `try`/`finally` throw, `<template>`, a sibling that throws after `<Row/>`.
    (
        "a default parameter that throws",
        "function Row(props, x = props.missing.deep) { void \"@a\"; return null; }\nexport function App() { return <div><Row /></div>; }",
        &["a U U"],
    ),
    (
        "a switch on data",
        "export function App(props) { switch (props.k) { case 1: void \"@a\"; break; default: void \"@b\"; } void \"@c\"; return <p />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "a generator component",
        "function* Row() { void \"@a\"; }\nexport function App() { return <div><Row /></div>; }",
        &["a U U"],
    ),
    (
        "a sibling that throws after <Row />",
        "function Row() { void \"@a\"; return null; }\nfunction Bad() { throw new Error(\"x\"); }\nexport function App() { return <div><Row /><Bad /></div>; }",
        &["a P P"],
    ),
    (
        "an exported function that is not component-shaped",
        "export function helper() { void \"@a\"; return 1; }",
        &["a U U"],
    ),
    (
        "a component given away (it escapes)",
        "function Row() { void \"@a\"; return <i />; }\nexport function App() { register(Row); return <div><Row /></div>; }",
        &["a U U"],
    ),
    // O1: a declarator's pattern runs after its initializer, which is written after it.
    (
        "a declarator's pattern does not run before its own initializer",
        "export function App(props) { const { label } = /*<a*/props/*>*/; return <p />; }\nexport function B(props) { const [first] = /*<b*/props.list/*>*/; return <p />; }\nexport function C() { const { c } = /*<c*/{ c: 1 }/*>*/; return <p />; }",
        &["a P P", "b P P", "c P P"],
    ),
    (
        "a declarator's pattern runs after its initializer: what follows it waits for it",
        "export function App(props) { const { label } = props; void \"@a\"; return <p />; }\nexport function B(props) { const label = props; void \"@b\"; return <p />; }",
        &["a U U", "b P P"],
    ),
    (
        "a declarator's pattern, asked at the pattern: once its initializer completes",
        "const t = () => { throw 0; };\nexport function App(props) { const /*<a*/{ label }/*>*/ = props; const /*<b*/{ x }/*>*/ = t(); return <p />; }",
        &["a P P", "b U U"],
    ),
    (
        "a nested pattern and a default still run before the rest, as written",
        "const t = () => { throw 0; };\nexport function App(props) { const { a: { b } } = /*<a*/props/*>*/; const { c = t() } = /*<b*/props/*>*/; return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "inside a pattern, still reordered",
        "export function App(props) { const { [\"@a\"]: x } = props; return <p />; }",
        &["a U U"],
    ),
    // O2: a parameter's pattern runs when the function is invoked, after the parameters
    // before it, and after its own default.
    (
        "a parameter's pattern, invoked",
        "function Row(/*<a*/{ label }/*>*/) { void \"@b\"; return null; }\nexport function App() { return <div><Row /></div>; }\nexport function B(/*<c*/{ label }/*>*/, /*<d*/[first]/*>*/) { return <p />; }",
        &["b U U", "a P P", "c P P", "d U U"],
    ),
    (
        "a parameter's pattern, never invoked",
        "function Row(/*<a*/{ label }/*>*/) { return null; }",
        &["a U U"],
    ),
    (
        "a parameter's pattern after a default that throws, or with one",
        "const t = () => { throw 0; };\nexport function App(x = t(), /*<a*/{ label }/*>*/) { return <p />; }\nexport function B(/*<b*/{ label }/*>*/ = t()) { return <p />; }\nexport function C(/*<c*/{ label }/*>*/ = {}) { return <p />; }",
        &["a U U", "b U U", "c P P"],
    ),
    // G: a local component's dynamic props and children are getters it reads, if ever,
    // once its body runs.
    (
        "a local component's getter props",
        "const t = () => { throw 0; };\nfunction Row(props) { void \"@a\"; return null; }\nexport function App() { return <div><Row label={t()} item={t().x} cond={t() ? 1 : 2} inline={(() => t())()} /></div>; }",
        &["a P P"],
    ),
    // A local component written with children escapes through its closing tag (`Calls`), so
    // it is never entered: its tag is asked instead.
    (
        "a local component's tag runs before its getter children",
        "const t = () => { throw 0; };\nfunction Kid(props) { return null; }\nfunction Bad() { throw 0; }\nexport function A() { const a = /*<a*/<Kid>{t()}</Kid>/*>*/; return a; }\nexport function B() { const b = /*<b*/<Kid><Bad /></Kid>/*>*/; return b; }\nexport function C() { const c = /*<c*/<Kid>text{undeclared}</Kid>/*>*/; return c; }\nexport function D() { const d = /*<d*/<Kid><p class={t()} /></Kid>/*>*/; return d; }\nexport function E() { const e = /*<e*/<Kid label={t()} />/*>*/; return e; }",
        &["a P P", "b P P", "c P P", "d P P", "e P P"],
    ),
    (
        "a tag whose children or props are evaluated with it",
        "const t = () => { throw 0; };\nconst o = { valueOf() { throw 0; } };\nfunction Kid(props) { return null; }\nexport function A() { const a = /*<a*/<Kid>{late}</Kid>/*>*/; let late = 1; return a; }\nexport function B() { const b = /*<b*/<Kid>{/*@static*/ t()}</Kid>/*>*/; return b; }\nexport function C() { const c = /*<c*/<Show when={true}>{t()}</Show>/*>*/; return c; }\nexport function D() { const d = /*<d*/<Kid label={1 + o} />/*>*/; return d; }\nexport function E() { const e = /*<e*/<Kid ref={t()} />/*>*/; return e; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U"],
    ),
    (
        "a local component's props evaluated at the tag",
        "const t = () => { throw 0; };\nconst o = { valueOf() { throw 0; } };\nfunction A(props) { void \"@a\"; return null; }\nexport function AA() { return <div><A label={1 + o} /></div>; }\nfunction B(props) { void \"@b\"; return null; }\nexport function BB() { return <div><B ref={t()} /></div>; }\nfunction C(props) { void \"@c\"; return null; }\nexport function CC() { return <div><C label={/*@static*/ t()} /></div>; }\nfunction D(props) { void \"@d\"; return null; }\nexport function DD() { return <div><D {...t()} label={t()} /></div>; }\nfunction E(props) { void \"@e\"; return null; }\nexport function EE() { return <div><E>{late}</E></div>; }\nlet late = 1;\nfunction F(props) { void \"@f\"; return null; }\nexport function FF() { return <div><F label={(/*x*/ t())} /></div>; }",
        &["a U U", "b U U", "c U U", "d U U", "e P P", "f U U"],
    ),
    // Review of F1 G (B1): the SSR builds' `hoistProps` reads a getter's captures at the tag.
    (
        "a getter's capture in its temporal dead zone: read at the tag on the server",
        "function Row(props) { void \"@a\"; return null; }\nexport function App() { const v = <Inner />; let late = () => 1; function Inner() { return <Row label={late()} />; } return <div>{v}</div>; }\nfunction Row2(props) { void \"@b\"; return null; }\nexport function B() { let late = () => 1; const v = <Inner />; function Inner() { return <Row2 label={late()} />; } return <div>{v}</div>; }",
        &["a P U", "b P P"],
    ),
    // Re-review of F1 G (B2): `hoistProps` scans a getter's nested functions for captures too.
    (
        "a capture read in a function nested in a getter: read at the tag on the server",
        "function Row(props) { void \"@a\"; return null; }\nexport function App() { const v = <Inner />; const late = 1; function Inner() { return <Row label={[0].map(() => late)} />; } return <div>{v}</div>; }\nfunction id(f) { return f; }\nfunction Row2(props) { void \"@b\"; return null; }\nexport function B() { const v = <Inner />; let late = 1; function Inner() { return <Row2 label={id(() => late)} />; } return <div>{v}</div>; }\nfunction Kid(props) { return null; }\nexport function C() { const v = <Inner />; let late = 1; function Inner() { return /*<c*/<Kid>{id(() => late)}</Kid>/*>*/; } return <div>{v}</div>; }\nexport function D() { let late = 1; const v = <Inner />; function Inner() { return /*<d*/<Kid>{id(() => late)}</Kid>/*>*/; } return <div>{v}</div>; }",
        &["a P U", "b P U", "c P U", "d P P"],
    ),
    (
        "what a getter's nested function reads of its own, or of the module, is not hoisted",
        "function id(f) { return f; }\nfunction Row(props) { void \"@a\"; return null; }\nexport function App() { const v = <Inner />; function Inner() { return <Row label={id(() => { const own = 1; return own; })} />; } return <div>{v}</div>; }\nfunction Row2(props) { void \"@b\"; return null; }\nexport function B() { const v = <Inner />; function Inner() { return <Row2 label={id(() => late)} />; } return <div>{v}</div>; }\nlet late = 1;\nfunction Row3(props) { void \"@c\"; return null; }\nexport function C() { let late = 1; const v = <Inner />; function Inner() { return <Row3 label={id(() => late)} />; } return <div>{v}</div>; }\nfunction Row4(props) { void \"@d\"; return null; }\nexport function D() { const v = <Inner />; let late = 1; function Inner() { return <Row4 label={id(() => { var late; return late; })} />; } return <div>{v}</div>; }",
        &["a P P", "b P P", "c P P", "d P P"],
    ),
    // Re-review of F1 G (B3): a prop whose value is an element or a fragment is a getter too.
    (
        "a capture read in a function nested in an element or fragment prop: read at the tag on the server",
        "function id(f) { return f; }\nfunction Row(props) { void \"@a\"; return null; }\nexport function A() { const v = <Inner />; const late = 1; function Inner() { return <Row label=<>{id(() => late)}</> />; } return <div>{v}</div>; }\nfunction Row2(props) { void \"@b\"; return null; }\nexport function B() { const v = <Inner />; let late = 1; function Inner() { return <Row2 label=<b onClick={() => late} /> />; } return <div>{v}</div>; }\nfunction Row3(props) { void \"@c\"; return null; }\nexport function C() { const late = 1; const v = <Inner />; function Inner() { return <Row3 label=<>{id(() => late)}</> />; } return <div>{v}</div>; }\nfunction Row4(props) { void \"@d\"; return null; }\nexport function D() { let late = 1; const v = <Inner />; function Inner() { return <Row4 label=<b onClick={() => late} /> />; } return <div>{v}</div>; }",
        &["a P U", "b P U", "c P P", "d P P"],
    ),
    (
        "a capture read in a function nested in a `ref`: read at the tag on the server",
        "function id(f) { return f; }\nfunction Row(props) { void \"@a\"; return null; }\nexport function App() { const v = <Inner />; let late = 1; function Inner() { return <Row ref={(el) => late} label={id(1)} />; } return <div>{v}</div>; }",
        &["a P U"],
    ),
    (
        "what follows a tag still waits for the component",
        "const t = () => { throw 0; };\nfunction Row(props) { return null; }\nexport function App() { const v = <Row label={t()} />; void \"@a\"; return v; }",
        &["a U U"],
    ),
    (
        "inside a getter, every step before it still counts",
        "const t = () => { throw 0; };\nfunction Row(props) { return null; }\nexport function App() { return <div><Row label={[t(), () => { void \"@a\"; }]} /></div>; }",
        &["a U U"],
    ),
    // The creation anchor: a function is created where its expression or declaration runs.
    (
        "a function created where it is written",
        "const t = () => { throw 0; };\n/*{a*/function get() { return 1; }/*}*/\nexport function App() { const f = /*{b*/() => 1/*}*/; const g = /*<c*/() => 1/*>*/; return <p />; }\nexport function B() { t(); const f = /*{d*/() => 1/*}*/; return <p />; }",
        &["c U U", "a created P P", "b created P P", "d created U U"],
    ),
    (
        "a function never created where it is written",
        "export function App() { return <p />; /*{a*/function get() { return 1; }/*}*/ }\nexport function B() { if (false) { const f = /*{b*/() => 1/*}*/; } for (const x of [1]) { const g = /*{c*/() => 1/*}*/; } return <button onClick={/*{d*/() => 1/*}*/} />; }\nfunction Never() { const f = /*{e*/() => 1/*}*/; return null; }\nexport function C(props) { const { h = /*{f*/() => 1/*}*/ } = props; return <p />; }",
        &[
            "a created U U",
            "b created U U",
            "c created U U",
            "d created U U",
            "e created U U",
            "f created U U",
        ],
    ),
];

/// Fact M6, piece P3a: a props-blind local component's tag completes (`Hazard::Component`), so
/// a later sibling's component runs, where the host attests the DOM's or the server's output.
/// Each case's `Child` holds `"@a"`; the second answer list is under a universal renderer's
/// output (and an unattested one), where no tag is proven. `solid_equiv`'s `component_tags`
/// runs the same shapes.
const P3A: &str =
    "function Ok() { return <i />; }\nfunction Child() { void \"@a\"; return null; }\n";
const P3A_CASES: &[(&str, &str, &str)] = &[
    (
        "a props-blind component before",
        "export function App() { return <div><Ok /><Child /></div>; }",
        "a P P",
    ),
    (
        "in a fragment",
        "export function App() { return <><Ok /><Child /></>; }",
        "a P P",
    ),
    (
        "in an array",
        "export function App() { return [<Ok />, <Child />]; }",
        "a P P",
    ),
    (
        "a throwing component before",
        "function Boom() { throw new Error(\"x\"); }\nexport function App() { return <div><Boom /><Child /></div>; }",
        "a U U",
    ),
    (
        "in a fragment after a throwing one",
        "function Boom() { throw new Error(\"x\"); }\nexport function App() { return <><Boom /><Ok /><Child /></>; }",
        "a U U",
    ),
    (
        "its getter prop never runs",
        "export function App() { return <div><Ok x={null.x}>{null.y}</Ok><Child /></div>; }",
        "a P P",
    ),
    (
        "a static-marked prop runs at the tag",
        "function boom() { throw 0; }\nexport function App() { return <div><Ok x={/*@static*/ boom()} /><Child /></div>; }",
        "a U U",
    ),
    (
        "reading a prop",
        "function Boom(props) { return props.x; }\nexport function App() { return <div><Boom x={null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a destructured parameter",
        "function Boom({ x }) { return null; }\nexport function App() { return <div><Boom x={null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "reading its children",
        "function Boom(props) { return props.children; }\nexport function App() { return <div><Boom>{null.x}</Boom><Child /></div>; }",
        "a U U",
    ),
    (
        "an unread parameter",
        "function Quiet(props) { return null; }\nexport function App() { return <div><Quiet x={null.x} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a parameter with a default",
        "function Boom(p = 1) { return null; }\nexport function App() { return <div><Boom /><Child /></div>; }",
        "a U U",
    ),
    (
        "a parameter with a default, beside an interface's method signature",
        "function Boom(p = 1) { interface I { m(q: number): void } return null; }\nexport function App() { return <div><Boom /><Child /></div>; }",
        "a U U",
    ),
    (
        "a destructured parameter, beside an object type's method signature",
        "function Boom({ x }) { interface I { new (q: number): I; (r: number): void } return null; }\nexport function App() { return <div><Boom x={null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "reading arguments",
        "function Boom() { return arguments[0].x; }\nexport function App() { return <div><Boom x={null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "reading arguments in an arrow",
        "function Boom() { const f = () => arguments; return null; }\nexport function App() { return <div><Boom /><Child /></div>; }",
        "a U U",
    ),
    (
        "an async component",
        "async function Boom() { return null; }\nexport function App() { return <div><Boom /><Child /></div>; }",
        "a U U",
    ),
    (
        "a generator component",
        "function* Boom() { yield 1; }\nexport function App() { return <div><Boom /><Child /></div>; }",
        "a U U",
    ),
    (
        "a reassigned binding",
        "function Bad() { throw 0; }\nlet C = Ok;\nC = Bad;\nexport function App() { return <div><C /><Child /></div>; }",
        "a U U",
    ),
    (
        "an imported component",
        "import { Imported } from \"./x\";\nexport function App() { return <div><Imported /><Child /></div>; }",
        "a U U",
    ),
    (
        "an exported component (an importer may freeze it)",
        "export function Shown() { return <i />; }\nexport function App() { return <div><Shown /><Child /></div>; }",
        "a U U",
    ),
    (
        "a component given away",
        "Object.freeze(Ok);\nexport function App() { return <div><Ok /><Child /></div>; }",
        "a U U",
    ),
    (
        "an empty spread",
        "export function App() { return <div><Ok {...{}} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a throwing spread",
        "export function App() { return <div><Ok {...null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "returning a function (the DOM's insert calls it)",
        "function Fn() { return () => null.x; }\nexport function App() { return <div><Fn /><Child /></div>; }",
        "a U U",
    ),
    (
        "returning an object (the server's escape converts it)",
        "function Obj() { return { toString() { throw 0; } }; }\nexport function App() { return <div><Obj /><Child /></div>; }",
        "a U U",
    ),
    (
        "returning a fragment",
        "function Frag() { return <><i /></>; }\nexport function App() { return <div><Frag /><Child /></div>; }",
        "a U U",
    ),
    (
        "returning a proven component",
        "function Outer() { return <Ok />; }\nexport function App() { return <div><Outer /><Child /></div>; }",
        "a P P",
    ),
    (
        "returning a throwing component",
        "function Boom() { throw 0; }\nfunction Outer() { return <Boom />; }\nexport function App() { return <div><Outer /><Child /></div>; }",
        "a U U",
    ),
    (
        "a recursive component",
        "function Loop() { return <Loop />; }\nexport function App() { return <div><Loop /><Child /></div>; }",
        "a U U",
    ),
    (
        "a primitive and a native element with literals",
        "function Label() { return \"t\"; }\nfunction Static() { return <b title=\"t\">x</b>; }\nexport function App() { return <div><Label /><Static /><Child /></div>; }",
        "a P P",
    ),
    (
        "a native element with a dynamic child",
        "const [s] = createSignal(1);\nfunction Reader() { return <i>{s()}</i>; }\nexport function App() { return <div><Reader /><Child /></div>; }",
        "a U U",
    ),
];

#[test]
fn props_blind_component_tags_complete() {
    let mut failures = Vec::new();
    for (name, app, expected) in P3A_CASES {
        let body = format!("{P3A}{app}");
        for output in [OutputMode::Dom, OutputMode::Ssr, OutputMode::Web] {
            let found = answers_under(&body, Some(output.clone()));
            if found != [*expected] {
                failures.push(format!(
                    "{name} ({output:?}): {found:?}, expected {expected}"
                ));
            }
        }
        for output in [None, Some(OutputMode::Universal)] {
            let found = answers_under(&body, output.clone());
            if found != ["a U U"] {
                failures.push(format!("{name} ({output:?}): {found:?}, expected a U U"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Fact M6, piece P3b: the helpers of [`P3B_CASES`], beside [`P3A`]'s.
const P3B: &str = "function boom() { throw 0; }\nfunction one() { return 1; }\nfunction R(props) { props.x; return null; }\n";

/// Fact M6, piece P3b: a component reading its props, each read running the tag's getter
/// for the key, judged at the tag (`a key client server` under each attested output).
const P3B_CASES: &[(&str, &str, &str)] = &[
    (
        "a throwing getter, read",
        "export function App() { return <div><R x={null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a throwing getter, never read",
        "export function App() { return <div><R y={null.x} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a getter calling a proven function",
        "export function App() { return <div><R x={one()} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a getter calling a throwing function",
        "export function App() { return <div><R x={boom()} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a static value",
        "export function App() { return <div><R x={1} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a string and a boolean",
        "function Str(props) { props.x; props.y; return null; }\nexport function App() { return <div><Str x=\"s\" y /><Child /></div>; }",
        "a P P",
    ),
    (
        "an absent key",
        "export function App() { return <div><R /><Child /></div>; }",
        "a P P",
    ),
    (
        "an absent key, Object.prototype maybe written (a string naming it: F4)",
        "const code = \"Object.prototype.x\";\nexport function App() { return <div><R /><Child /></div>; }",
        "a U U",
    ),
    (
        "a present key, Object.prototype maybe written",
        "const code = \"Object.prototype.x\";\nexport function App() { return <div><R x={1} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a getter reading a binding in its temporal dead zone",
        "export function App() { const view = <div><R x={late.y} /><Child /></div>; let late = {}; return view; }",
        "a U U",
    ),
    (
        "a getter whose closure the server hoists in its temporal dead zone",
        "function take(f) { return 1; }\nexport function App() { const view = <div><R x={take(() => late)} /><Child /></div>; let late = 1; return view; }",
        "a P U",
    ),
    (
        "a static-marked prop is judged at the tag",
        "export function App() { return <div><R x={/*@static*/ boom()} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a destructured parameter's getters, at entry",
        "function D({ x, y }) { return null; }\nexport function App() { return <div><D x={one()} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a destructured parameter's throwing getter",
        "function D({ y, x }) { return null; }\nexport function App() { return <div><D x={boom()} y={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a destructured parameter renamed",
        "function D({ x: renamed }) { return renamed; }\nexport function App() { return <div><D x={null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a read in a nested function never called",
        "function N(props) { const later = () => props.x; return null; }\nexport function App() { return <div><N x={null.x} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a read in a nested function called (a step of its own: declined)",
        "function N(props) { const now = () => props.x; now(); return null; }\nexport function App() { return <div><N x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a read in a memo (it catches)",
        "function M(props) { createMemo(() => props.x); return null; }\nexport function App() { return <div><M x={null.x} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a read in an effect's compute (the server runs it)",
        "function E(props) { createEffect(() => props.x, () => {}); return null; }\nexport function App() { return <div><E x={null.x} /><Child /></div>; }",
        "a P U",
    ),
    (
        "a read after a return (dead code: never runs)",
        "function L(props) { return null; props.x; }\nexport function App() { return <div><L x={null.x} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a read after a conditional return (judged all the same)",
        "function L(props) { if (one()) return null; props.x; return null; }\nexport function App() { return <div><L x={null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a read after a conditional return, safe",
        "function L(props) { if (one()) return null; props.x; return null; }\nexport function App() { return <div><L x={1} /><Child /></div>; }",
        "a P P",
    ),
    (
        "reading children it is given",
        "function K(props) { props.children; return null; }\nexport function App() { return <div><K>t</K><Child /></div>; }",
        "a U U",
    ),
    (
        "reading children it is not given",
        "function K(props) { props.children; return null; }\nexport function App() { return <div><K /><Child /></div>; }",
        "a P P",
    ),
    (
        "reading a ref (the method the compiler writes)",
        "function F(props) { props.ref; return null; }\nexport function App() { return <div><F ref={() => {}} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a key passed twice (each attribute judged)",
        "export function App() { return <div><R x={1} x={2} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a namespaced attribute (a key no static read names)",
        "export function App() { return <div><R a:b=\"1\" x={1} /><Child /></div>; }",
        "a P P",
    ),
    (
        "a __proto__ attribute",
        "export function App() { return <div><R __proto__={null} x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a spread (mergeProps)",
        "export function App() { return <div><R {...{ x: 1 }} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a default in a destructured parameter",
        "function D({ x = 1 }) { return null; }\nexport function App() { return <div><D x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a destructured parameter with a default",
        "function D({ x } = {}) { return null; }\nexport function App() { return <div><D x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a nested pattern",
        "function D({ x: { y } }) { return null; }\nexport function App() { return <div><D x={{ y: 1 }} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a computed key",
        "function D({ [\"x\"]: x }) { return null; }\nexport function App() { return <div><D x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a rest property",
        "function D({ x, ...rest }) { return null; }\nexport function App() { return <div><D x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "props reassigned",
        "function W(props) { props = {}; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a prop written",
        "function W(props) { props.x; props.y = 1; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a prop deleted",
        "function W(props) { props.x; delete props.y; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "props enumerated",
        "function W(props) { props.x; Object.keys(props); return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "props aliased",
        "function W(props) { const p = props; p.x; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "props passed on",
        "function blind(p) { return null; }\nfunction W(props) { props.x; blind(props); return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "props spread on",
        "function W(props) { props.x; return <Ok {...props} />; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "an optional read",
        "function W(props) { props?.x; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a computed read",
        "function W(props) { props[\"x\"]; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "arguments",
        "function W(props) { props.x; arguments; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a second parameter read",
        "function W(props, other) { other; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a forwarded prop (the holder's own props read in the getter: declined)",
        "function Outer(props) { return <R x={props.y} />; }\nexport function App() { return <div><Outer y={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "returning a prop (not a value the renderer takes as is)",
        "function V(props) { return props.x; }\nexport function App() { return <div><V x={1} /><Child /></div>; }",
        "a U U",
    ),
    (
        "two tags of one component, one throwing",
        "export function App() { return <div><R x={1} /><R x={boom()} /><Child /></div>; }",
        "a U U",
    ),
    (
        "a nested component reading its parent's props",
        "function Outer(props) { function Inner(p) { p.y; props.x; return null; } return <Inner />; }\nexport function App() { return <div><Outer x={null.x} /><Child /></div>; }",
        "a U U",
    ),
    (
        "two tags of one component, both safe",
        "export function App() { return <div><R x={one()} /><R /><Child /></div>; }",
        "a P P",
    ),
];

/// Fact M6, piece P3b (`Hazard::Component` of a component reading its props).
#[test]
fn prop_reading_component_tags_complete() {
    let mut failures = Vec::new();
    for (name, app, expected) in P3B_CASES {
        let body = format!("{P3A}{P3B}{app}");
        for output in [OutputMode::Dom, OutputMode::Ssr, OutputMode::Web] {
            let found = answers_under(&body, Some(output.clone()));
            if found != [*expected] {
                failures.push(format!(
                    "{name} ({output:?}): {found:?}, expected {expected}"
                ));
            }
        }
        for output in [None, Some(OutputMode::Universal)] {
            let found = answers_under(&body, output.clone());
            if found != ["a U U"] {
                failures.push(format!("{name} ({output:?}): {found:?}, expected a U U"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn section_s_rows_against_executes() {
    let mut failures = Vec::new();
    for (name, body, expected) in CASES {
        let found = answers(body);
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Ruling L never contradicts the dead-code fact (D2, `Modes::load`): where the module's top
/// level certainly throws at load (a member of a literal `null`, a `throw`, a call of a local
/// function that never completes), after a foreign call or not, `executes` does not prove its
/// exports; the dead-code fact says they never run where the host attests Vite and the module
/// is in no import cycle (it imports only Solid's packages), and claims nothing where it imports
/// a module of the project, which may import it back and call an export first, nor where no
/// bundler is attested; without the throw, neither claims.
#[test]
fn ruling_l_agrees_with_dead_code() {
    struct Agree;
    impl Check for Agree {
        fn rule(&self) -> &'static str {
            "test/executes-dead"
        }
        fn description(&self) -> &'static str {
            "dead and executes at the marker"
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let start = cx.source().find("\"@a\"").unwrap() as u32;
            let span = Span::new(start, start + 4);
            let mut found = Vec::new();
            for build in [Build::Client, Build::Server] {
                let dead = if cx.dead(span, build) { "dead" } else { "-" };
                let proven = if cx.executes(span, build) == Exec::Proven {
                    "P"
                } else {
                    "U"
                };
                found.push(format!("{dead} {proven}"));
            }
            cx.report(span, found.join(" | "), Vec::new());
        }
    }
    let head = "import { createX } from './x';\nexport function App() { void \"@a\"; return <p />; }\nexport const R = createX('/r')({ path: 1 });\n";
    // No foreign call: the module imports only Solid's packages.
    let alone = "export function App() { void \"@a\"; return <p />; }\n";
    let cases = [
        ("null.x", "null.x;", ["- U | - U", "dead U | dead U"]),
        (
            "throw",
            "throw new Error('load');",
            ["- U | - U", "dead U | dead U"],
        ),
        (
            "a local function that never completes",
            "function boom() { throw new Error('load'); }\nboom();",
            ["- U | - U", "dead U | dead U"],
        ),
        ("control: nothing throws", "", ["- P | - P", "- P | - P"]),
    ];
    let mut failures = Vec::new();
    let vite = support::vite_render();
    let unknown = solid_semantic::host::RenderConfig::UNKNOWN;
    for (name, tail, [foreign, own]) in cases {
        // With no bundler attested the module-load exemption claims nothing (webpack hands a
        // later import the exports of a module that threw): no throw is dead there.
        let unattested = if own == "dead U | dead U" {
            foreign
        } else {
            own
        };
        for (source, render, expected) in [
            (format!("{IMPORTS}{head}{tail}"), &vite, foreign),
            // The throw before the foreign call too.
            (format!("{IMPORTS}{tail}\n{head}"), &vite, foreign),
            (format!("{IMPORTS}{alone}{tail}"), &vite, own),
            (format!("{IMPORTS}{tail}\n{alone}"), &vite, own),
            (format!("{IMPORTS}{alone}{tail}"), &unknown, unattested),
        ] {
            let allocator = Allocator::default();
            let module =
                solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
            let options = AnalysisOptions {
                host: solid_semantic::host::Host {
                    render,
                    ..solid_semantic::host::Host::default()
                },
                ..AnalysisOptions::default()
            };
            let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
            let found: Vec<String> = solid_check::run(
                &module,
                &facts,
                None,
                &options,
                &[RuleSetting::new(&Agree, Severity::Warning)],
            )
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect();
            if found != [expected] {
                failures.push(format!("{name}: {found:?}, expected {expected:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The answers never depend on the order they are asked in: the same span asked server first,
/// then client, then again.
#[test]
fn answers_do_not_depend_on_order() {
    struct Reversed;
    impl Check for Reversed {
        fn rule(&self) -> &'static str {
            "test/executes-reversed"
        }
        fn description(&self) -> &'static str {
            "server first"
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let source = cx.source();
            let start = source.find("\"@a\"").unwrap() as u32;
            let span = Span::new(start, start + 4);
            let server = cx.executes(span, Build::Server) == Exec::Proven;
            let client = cx.executes(span, Build::Client) == Exec::Proven;
            let again = cx.executes(span, Build::Server) == Exec::Proven;
            cx.report(span, format!("{client} {server} {again}"), Vec::new());
        }
    }
    let source = format!(
        "{IMPORTS}function ok() {{ return two(); }}\nfunction two() {{ return 2; }}\nexport function App() {{ ok(); void \"@a\"; return <p />; }}"
    );
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let messages: Vec<String> = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[
            RuleSetting::new(&Reversed, Severity::Warning),
            RuleSetting::new(&Probe, Severity::Warning),
        ],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect();
    assert!(
        messages.contains(&"true true true".to_owned()),
        "{messages:?}"
    );
    assert!(messages.contains(&"a P P".to_owned()), "{messages:?}");
}

/// Ruling L costs a step per module-level node and one memoized walk per chain: linear in the
/// number of foreign top-level calls, members and chains, and in a chain's length
/// (`Items::root`).
#[test]
fn foreign_top_level_calls_are_linear() {
    assert_linear(
        "foreign top-level calls, members and chains",
        128,
        |n| {
            let mut source = String::from(
                "import { createX } from './x';\nimport * as theme from './theme';\nexport function App() { void \"@a\"; return <p />; }\n",
            );
            for index in 0..n {
                source.push_str(&format!(
                    "export const R{index} = createX('/r{index}')({{ component: App, color: `${{theme.rgb(theme.colors.gray[{index}])}}` }}).a.b.c(() => {index});\n"
                ));
            }
            // One chain as long as a quarter of n (the depth gate bounds a chain: past it the
            // module is opaque): each member asks for its object's root, memoized.
            source.push_str("export const chain = createX()");
            for index in 0..n / 4 {
                source.push_str(&format!(".m{index}"));
            }
            source.push_str(";\n");
            source
        },
        |source| {
            let found = answers(source);
            assert_eq!(found, ["a P P"]);
        },
    );
}

/// The anchors and the getters cost a step per pattern, prop and child, and a binary search per
/// question: linear in the number of local components, each with destructured parameters and a
/// declarator's pattern, rendered with getter props and children, each asked at its body, its
/// tag and the function it creates.
#[test]
fn anchors_and_getters_are_linear() {
    assert_linear(
        "patterns, getter props and children, nested captures, creations",
        128,
        |n| {
            let mut source = String::from("const t = () => { throw 0; };\n");
            let mut tags = String::new();
            for index in 0..n {
                source.push_str(&format!(
                    "function Row{index}({{ a, b }}, [c] = []) {{ const {{ d, e }} = {{ d: 1 }}; void \"@r{index}\"; const f = /*{{f{index}*/() => 1/*}}*/; return null; }}\n"
                ));
                tags.push_str(&format!(
                    "<Row{index} a={{t()}} b={{t().x}}>text{{t()}}<p class={{t()}} /></Row{index}><Row{index} a={{t()}} c={{[0].map(() => late)}} />"
                ));
            }
            source.push_str(&format!(
                "export function App() {{ const late = 1; return <div>{tags}</div>; }}\n"
            ));
            source
        },
        |source| {
            let found = answers(source);
            assert!(found.len() >= 2 * 128, "{}", found.len());
        },
    );
}

/// Fact M6, P3a: n props-blind components rendered as n siblings before a marked one, and a
/// chain of n components each returning the next (below [`solid_semantic::effects::DEEPEST`]
/// per link), each tag judged once: each body is proven once per build (memoized), each
/// `arguments` read searched once.
#[test]
fn component_tags_are_linear() {
    assert_linear(
        "props-blind component tags, siblings and chains",
        128,
        |n| {
            let mut source = String::from("function Child() { void \"@a\"; return null; }\n");
            let mut tags = String::new();
            for index in 0..n {
                let next = |tag: &str| {
                    if index % 8 == 7 {
                        "<i />".to_owned()
                    } else {
                        format!("<{tag}{} />", index + 1)
                    }
                };
                source.push_str(&format!(
                    "function C{index}(props) {{ const f = () => arguments; return {}; }}\nfunction S{index}() {{ return {}; }}\n",
                    next("C"),
                    next("S")
                ));
                tags.push_str(&format!("<S{index} x={{null.x}} />"));
            }
            source.push_str(&format!(
                "function C{n}() {{ return null; }}\nfunction S{n}() {{ return null; }}\nexport function App() {{ return <div>{tags}<Child /></div>; }}\n"
            ));
            source
        },
        |source| {
            let found = answers_under(source, Some(OutputMode::Dom));
            assert_eq!(found, ["a P P"]);
        },
    );
}

/// Ruling E's entry stays the store rule's own: run in the same pass after it (the facts
/// shared, the store rule's vouched executes found first), the shared answer at the same nodes
/// is unchanged, while the store rule reports the write its timer makes.
#[test]
fn ruling_e_does_not_leak_into_the_shared_answer() {
    use solid_semantic::calls::Redirected;
    use solid_semantic::host::{AskRedirects, Host, RenderConfig, TypeScope};
    let source = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { void \"@a\"; setTimeout(() => { void \"@c\"; state.count = 2; }); }\n";
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
    let render = RenderConfig {
        build: Ok(Build::Client),
        ..RenderConfig::UNKNOWN
    };
    let redirects = || Redirected::NONE;
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            ask_redirects: Some(AskRedirects(&redirects)),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let store = solid_check::rule("solid/no-store-mutation-outside-setter").unwrap();
    let found: Vec<String> = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[
            RuleSetting::new(store, Severity::Warning),
            RuleSetting::new(&Probe, Severity::Warning),
        ],
    )
    .into_iter()
    .map(|diagnostic| match diagnostic.code {
        "test/executes" => diagnostic.message,
        code => format!(
            "{code} {}",
            &source[diagnostic.span.start as usize..diagnostic.span.end as usize]
        ),
    })
    .collect();
    assert_eq!(
        found,
        [
            "a U U",
            "c U U",
            "solid/no-store-mutation-outside-setter state.count"
        ],
        "{found:?}"
    );
}
