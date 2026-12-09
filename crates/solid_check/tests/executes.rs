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
use solid_semantic::executes::{Entries, Exec};
use solid_semantic::host::{Build, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;

const IMPORTS: &str = "import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createRoot, onSettled, Show, For } from 'solid-js';\nimport { isServer } from '@solidjs/web';\n";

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
    answers_in(body, Known::Unknown, None)
}

/// [`answers`] where the host attests `hydratable` (F1-S2).
fn answers_with(body: &str, hydratable: Known<bool>) -> Vec<String> {
    answers_in(body, hydratable, None)
}

/// [`answers`] under a host attesting `generate` as `output`.
fn answers_under(body: &str, output: Option<OutputMode>) -> Vec<String> {
    answers_in(body, Known::Unknown, output)
}

/// [`answers`] under a host attesting `hydratable`, and `generate` as `output`.
fn answers_in(body: &str, hydratable: Known<bool>, output: Option<OutputMode>) -> Vec<String> {
    answers_config(
        body,
        RenderConfig {
            hydratable,
            generate: output.map_or(Known::Unknown, Known::Known),
            ..Default::default()
        },
    )
}

/// [`answers`] under a host attesting `config`.
fn answers_config(body: &str, config: RenderConfig) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let render = support::attesting(config, &AnalysisOptions::default());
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
        "an effect's compute half, and its apply half at the client's first flush (F1-S)",
        "export function App() { createEffect(() => { void \"@a\"; }, () => { void \"@b\"; }); return <p />; }",
        &["a P P", "b P U"],
    ),
    (
        "a render effect's compute half, and its apply half at creation in the client (F1-S)",
        "export function App() { createRenderEffect(() => { void \"@a\"; }, () => { void \"@b\"; }); return <p />; }",
        &["a P P", "b P U"],
    ),
    // F1-S: an apply half (client only), each beside twins where the compute half may throw,
    // pend or not return, or the owner may be gone, or the flush may halt first.
    (
        "F1-S a compute half returning a primitive, a conditional of two, a function",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; }); createEffect(() => { if (isServer) return \"s\"; return null; }, () => { void \"@b\"; }); createEffect(() => () => {}, () => { void \"@c\"; }); return <p />; }",
        &["a P U", "b P U", "c P U"],
    ),
    (
        "F1-S twins: a compute half returning an object, a promise, an async compute",
        "export function App() { createEffect(() => ({}), () => { void \"@a\"; }); createEffect(() => Promise.resolve(1), () => { void \"@b\"; }); createEffect(async () => 1, () => { void \"@c\"; }); return <p />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "F1-S twins: a compute half that throws, or reads a signal",
        "export function App() { const [s] = createSignal(0); createEffect(() => { throw new Error(); }, () => { void \"@a\"; }); createEffect(() => s(), () => { void \"@b\"; }); return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "F1-S twins: an options argument, a binding for either half",
        "const apply = () => { void \"@c\"; };\nexport function App() { createEffect(() => 1, () => { void \"@a\"; }, { defer: true }); const compute = () => 1; createEffect(compute, () => { void \"@b\"; }); createEffect(() => 1, apply); return <p />; }",
        &["c U U", "a U U", "b U U"],
    ),
    (
        "F1-S twin: the component throws after the registration (a boundary disposes of it)",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; }); throw new Error(); }",
        &["a U U"],
    ),
    (
        "F1-S twin: the component renders a component (it may throw after the registration)",
        "function Child() { return null; }\nexport function App() { createEffect(() => 1, () => { void \"@a\"; }); return <div><Child /></div>; }",
        &["a U U"],
    ),
    (
        "F1-S twin: a For row throws when the renderer reads it at the first flush",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; }); return <For each={[1]}>{() => { throw new Error(); }}</For>; }",
        &["a U U"],
    ),
    (
        "F1-S twin: the renderer calls a returned thunk at the first flush (it throws)",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; }); return [<p />, () => { throw new Error(); }]; }",
        &["a U U"],
    ),
    (
        "F1-S twin: a thunk in a returned fragment, in a nested array, a binding holding one",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; }); return <><p />{() => { throw new Error(); }}</>; }\nexport function B() { createEffect(() => 1, () => { void \"@b\"; }); return [<p />, [() => { throw new Error(); }]]; }\nexport function E() { createEffect(() => 1, () => { void \"@e\"; }); const f = () => { throw new Error(); }; return [<p />, f]; }",
        &["a U U", "b U U", "e U U"],
    ),
    (
        "F1-S twin: a thunk returned under a finally, an arrow's expression body",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; }); try { return [<p />, () => { throw new Error(); }]; } finally { void 0; } }\nexport const B = () => (createEffect(() => 1, () => { void \"@b\"; }), [<p />, () => { throw new Error(); }]);",
        &["a U U", "b U U"],
    ),
    (
        "F1-S: an inert returned value (an array, a fragment, a conditional, `&&` of native elements)",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; }); return [<p />, <>text<b /></>, true ? <i /> : null, false && <u />, undefined]; }",
        &["a P U"],
    ),
    (
        "F1-S twin: an earlier apply half that throws halts the flush",
        "export function App() { createEffect(() => 1, () => { throw new Error(); }); createEffect(() => 1, () => { void \"@a\"; }); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-S twin: an earlier apply half returning a number (development throws on it)",
        "let n = 0;\nexport function App() { createEffect(() => 1, () => n = 1); createEffect(() => 1, () => { void \"@a\"; }); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-S twin: a later onSettled callback that throws",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; }); onSettled(() => { throw new Error(); }); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-S twin: the module throws a later queued apply half (module-level effect)",
        "createEffect(() => 1, () => { throw new Error(); });\nexport function App() { createEffect(() => 1, () => { void \"@a\"; }); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-S a helper the component calls directly, and the module body's own",
        "function helper() { createEffect(() => 1, () => { void \"@a\"; }); }\ncreateEffect(() => 1, () => { void \"@m\"; });\nexport function App() { helper(); return <p />; }",
        &["a P U", "m P U"],
    ),
    (
        "F1-S twins: in a local component, in a memo's compute, in a root",
        "function Child() { createEffect(() => 1, () => { void \"@a\"; }); return null; }\nexport function App() { createMemo(() => { createEffect(() => 1, () => { void \"@b\"; }); return 1; }); createRoot(() => { createEffect(() => 1, () => { void \"@c\"; }); }); return <Child />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "F1-S twin: an exported function (ruling E is never followed into a primitive)",
        "export function start() { createEffect(() => 1, () => { void \"@a\"; }); }",
        &["a U U"],
    ),
    (
        "F1-S an apply half calls a helper directly",
        "function log() { void \"@b\"; }\nexport function App() { createEffect(() => 1, () => { void \"@a\"; log(); }); return <p />; }",
        &["b P U", "a P U"],
    ),
    (
        "F1-S an apply half creating a primitive (development throws there): its own code before",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; createMemo(() => { void \"@c\"; return 1; }); }); return <p />; }",
        &["a P U", "c U U"],
    ),
    (
        "F1-S twin: two apply halves not proven to complete (either may halt the flush first)",
        "export function App() { createEffect(() => 1, () => { void \"@a\"; go(); }); createEffect(() => 1, () => { void \"@b\"; go(); }); return <p />; }",
        &["a U U", "b U U"],
    ),
    // M14 P3: `onSettled(fn)` completes, in every build; F1-S: `fn` runs at the client's first
    // flush.
    (
        "P3 onSettled(fn) completes; F1-S its callback runs in the client",
        "export function App() { onSettled(() => { void \"@b\"; }); void \"@a\"; return <p />; }",
        &["b P U", "a P P"],
    ),
    (
        "P3 twins: a binding, a second argument",
        "export function App(props) { const cb = () => { void \"@b\"; }; onSettled(cb); void \"@a\"; return <p />; }\nexport function B(props) { onSettled(() => { void \"@d\"; }, props.x); void \"@c\"; return <p />; }",
        &["b U U", "a U U", "d U U", "c U U"],
    ),
    (
        "F1-S twin (review): an unowned onSettled returning a cleanup (development throws, the queue's later runs dropped)",
        "onSettled(() => { void \"@s\"; return () => {}; });\ncreateEffect(() => 1, () => { void \"@a\"; });\nexport function App() { createEffect(() => 1, () => { void \"@b\"; }); return <p />; }",
        &["s P U", "a U U", "b U U"],
    ),
    (
        "F1-S twin (review): a render effect's apply half runs at creation, while the module loads",
        "createRenderEffect(() => 1, () => { g(); });\nconst g = () => {};\nvoid \"@a\";",
        &["a U U"],
    ),
    (
        "F1-S an onSettled callback in the module body",
        "onSettled(() => { void \"@a\"; });",
        &["a P U"],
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
    // S1 of the imports-init design: `createSignal(undefined | literal, { ownedWrite })`.
    (
        "F1-S1 past createSignal(undefined, { ownedWrite: true })",
        "export function App() { const [v, setV] = createSignal<string>(undefined, { ownedWrite: true }); void \"@a\"; createSignal(undefined); void \"@b\"; createSignal(0, { 'ownedWrite': false }); void \"@c\"; return <p />; }",
        &["a P P", "b P P", "c P P"],
    ),
    (
        "F1-S1 twins: a getter, a spread, a binding, another key, a non-literal value",
        "export function App(props) { createSignal(undefined, { get ownedWrite() { return true; } }); void \"@a\"; return <p />; }\nexport function B(props) { createSignal(undefined, { ...props }); void \"@b\"; return <p />; }\nexport function C(props) { createSignal(undefined, props.options); void \"@c\"; return <p />; }\nexport function D() { createSignal(undefined, { ownedWrite: true, equals: false }); void \"@d\"; return <p />; }\nexport function E(props) { createSignal(undefined, { ownedWrite: !!props.w }); void \"@e\"; return <p />; }\nexport function F() { createSignal(undefined, { ['ownedWrite']: true }); void \"@f\"; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U", "f U U"],
    ),
    // A string `name` (twins C2-020, C2-021): stored as is in every build.
    (
        "F1-S1 past a string name, in place or in a const read once",
        "const opts = { name: \"o\" };\nexport function App() { createSignal(0, { name: \"n\" }); void \"@a\"; createSignal(0, { name: `t`, ownedWrite: false }); void \"@b\"; createSignal(0, opts); void \"@c\"; return <p />; }",
        &["a P P", "b P P", "c P P"],
    ),
    (
        "F1-S1 name twins: not a string, a substitution, a const read twice or exported, a let",
        "export function A(props) { createSignal(0, { name: props.n }); void \"@a\"; return <p />; }\nexport function B() { createSignal(0, { name: 1 }); void \"@b\"; return <p />; }\nexport function C(props) { createSignal(0, { name: `${props.n}` }); void \"@c\"; return <p />; }\nconst twice = { name: \"t\" };\nvoid twice;\nexport function D() { createSignal(0, twice); void \"@d\"; return <p />; }\nexport const shared = { name: \"s\" };\nexport function E() { createSignal(0, shared); void \"@e\"; return <p />; }\nlet loose = { name: \"l\" };\nexport function F() { createSignal(0, loose); void \"@f\"; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U", "f U U"],
    ),
    (
        "F1-S1 twins: a shadowed undefined, an undefined parameter, three arguments",
        "export function App() { var undefined = () => 1; createSignal(undefined, { ownedWrite: true }); void \"@a\"; return <p />; }\nexport function B(undefined) { createSignal(undefined, { ownedWrite: true }); void \"@b\"; return <p />; }\nexport function C() { createSignal(0, { ownedWrite: true }, 1); void \"@c\"; return <p />; }",
        &["a U U", "b U U", "c U U"],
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
        "P1 useContext of a closed context with a default: past it in an exported component, a local component, a compute function, a helper",
        "import { createContext, useContext } from 'solid-js';\nconst C = createContext(0);\nfunction use() { useContext(C); void \"@c\"; }\nfunction Row() { useContext(C); void \"@a\"; return null; }\nexport function App() { createMemo(() => { useContext(C); void \"@b\"; }); return <div><Row /><C value={1} /></div>; }\nexport function Other() { use(); return <p />; }",
        &["c P P", "a P P", "b P P"],
    ),
    (
        "P1 twin: no default, undefined, void 0",
        "import { createContext, useContext } from 'solid-js';\nconst C = createContext();\nconst D = createContext(undefined);\nconst E = createContext(void 0);\nexport function App() { useContext(C); void \"@a\"; return <p />; }\nexport function B() { useContext(D); void \"@b\"; return <p />; }\nexport function E2() { useContext(E); void \"@c\"; return <p />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "P1 twin: at the top level, a component rendered there, an exported function (E), an effect's apply half",
        "import { createContext, useContext } from 'solid-js';\nconst C = createContext(0);\nfunction Row() { useContext(C); void \"@b\"; return null; }\nconst v = <Row />;\nexport function useIt() { useContext(C); void \"@c\"; }\nexport function App() { createEffect(() => 1, () => { useContext(C); void \"@d\"; }); return <p />; }\nuseContext(C); void \"@a\";",
        &["b U U", "c U U", "d U U", "a U U"],
    ),
    (
        "P1 twin: a context imported, exported, written, handed on, a let",
        "import { createContext, useContext } from 'solid-js';\nimport { Imported, unset } from './stub';\nexport const X = createContext(0);\nconst W = createContext(0);\ntry { (W as any).defaultValue = undefined; } catch (e) {}\nconst H = createContext(0);\nunset(H);\nlet L = createContext(0);\nexport function App() { useContext(Imported); void \"@a\"; return <p />; }\nexport function B() { useContext(X); void \"@b\"; return <p />; }\nexport function C2() { useContext(W); void \"@c\"; return <p />; }\nexport function D() { useContext(H); void \"@d\"; return <p />; }\nexport function E() { useContext(L); void \"@e\"; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U"],
    ),
    (
        "P1 twin: TypeScript's import-equals reads the context unresolved",
        "import { createContext, useContext } from 'solid-js';\nconst C = createContext(0);\nimport D = C;\nexport { D };\nexport function App() { useContext(C); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "L a context at the top level (M14 P0): the module is loaded",
        "import { createContext } from 'solid-js';\nconst Ctx = createContext({ mode: 'a' }, { name: 'mode' });\nexport function C() { void \"@a\"; return <p />; }",
        &["a P P"],
    ),
    (
        "L twin: a context where the module may replace Symbol",
        "import { createContext } from 'solid-js';\nexport const S = Symbol;\nconst Ctx = createContext(1);\nexport function C() { void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "L twin: a context given options it does not read safely",
        "import { createContext } from 'solid-js';\nimport { opts } from './opts';\nconst Ctx = createContext(1, opts);\nexport function C() { void \"@a\"; return <p />; }",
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
        "F1-D a function the module body calls directly",
        "function f() { void \"@a\"; }\nf();",
        &["a P P"],
    ),
    // F1-D's attacks, each beside its twin above: the binding read where it holds the function,
    // a direct call only, its callee neither a generator nor `async` nor a component.
    (
        "F1-D twin: a TypeScript alias spells the name unresolved (an unseen use)",
        "function f() { void \"@a\"; }\nimport D = f;\nf();",
        &["a U U"],
    ),
    (
        "F1-D twin: a hoisted var reassigned",
        "var f = function () { void \"@a\"; };\nf = () => {};\nf();",
        &["a U U"],
    ),
    (
        "F1-D twin: a parameter called",
        "function run(f) { f(); }\nrun(function () { void \"@a\"; });",
        &["a U U"],
    ),
    (
        "F1-D twins: an optional call, new, a tagged template, bind",
        "function f() { void \"@a\"; }\nfunction g() { void \"@b\"; }\nfunction h() { void \"@c\"; }\nfunction k() { void \"@d\"; }\nf?.();\nnew g();\nh`x`;\nk.bind(null)();",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "F1-D an async function runs up to its first await, unclaimed",
        "async function f() { void \"@a\"; await 0; }\nf();",
        &["a U U"],
    ),
    (
        "F1-D an IIFE, and a const arrow after its declarator",
        "(() => { void \"@a\"; })();\nconst g = () => { void \"@b\"; };\ng();",
        &["a P P", "b P P"],
    ),
    (
        "F1-D twin: a const arrow in its temporal dead zone",
        "try { g(); } catch {}\nconst g = () => { void \"@b\"; };",
        &["b U U"],
    ),
    (
        "F1-D an alias of a plain function",
        "function f() { void \"@a\"; }\nconst g = f;\ng();",
        &["a P P"],
    ),
    (
        "F1-D mutual recursion ends",
        "let n = 0;\nfunction f() { void \"@a\"; if (n++ < 3) g(); }\nfunction g() { void \"@b\"; f(); }\nf();",
        &["a P P", "b U U"],
    ),
    (
        "F1-D twin: after a call that may throw",
        "function bad() { throw 0; }\nfunction f() { void \"@a\"; }\ntry { bad(); f(); } catch {}",
        &["a U U"],
    ),
    (
        "F1-D twin: after an await in an async caller",
        "function f() { void \"@a\"; }\nexport async function App() { await 0; f(); return <p />; }",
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
        "queueMicrotask's callback (F1-Q: entered from the event loop, client build)",
        "export function App() { queueMicrotask(() => { void \"@a\"; }); return <p />; }",
        &["a P U"],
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
        "store writes in the module body complete in the client build (Solid 2.0.4's trap \
         returns `true`, development warning first, where F4 vouches for what it runs); not past \
         an update, a logical assignment, an array store's `length` deleted, or in the server \
         build (the plain seed's own setter may run)",
        "const [s] = createStore({ a: 0, b: 1 });\nconst [l] = createStore([1]);\ns.a = 1;\ndelete s.b;\ns[\"a\"] = 2;\ns[0] = 3;\nvoid \"@a\";\n",
        // Past the first write unless a host read a module reaching an instrumentation hook
        // (second re-review of B; an ordinary program reaches none, the owner's ruling of
        // 2026-12-10): `past_store_writes_where_uninstrumented` below.
        &["a P U"],
    ),
    (
        "store writes twin: a computed key the module does not spell (it may write any \
         built-in: F4's route 5)",
        "const [s] = createStore({ a: 0, b: 1 });\ns.a = 1;\nvoid \"@a\";\ns[k] = 1;\n",
        &["a U U"],
    ),
    (
        "store writes twins: an update, a logical assignment, `delete` of an array store's \
         `length`, a write through an alias, a replaced warning",
        "const [s] = createStore({ a: 0 });\nconst [l] = createStore([1]);\nconst t = s;\nexport function A() { s.a++; void \"@a\"; return <p />; }\ns.a ||= 1;\nvoid \"@b\";\n",
        &["a U U", "b U U"],
    ),
    (
        "store writes twins: `delete` of an array store's `length`, an alias, a replaced warning",
        "const [l] = createStore([1]);\nconst [s] = createStore({ a: 0 });\nconst t = s;\ndelete l.length;\nvoid \"@a\";\n",
        &["a U U"],
    ),
    (
        "store writes twins: a write through an alias, a replaced warning",
        "const [s] = createStore({ a: 0 });\nconst t = s;\nt.a = 1;\nvoid \"@a\";\n",
        &["a U U"],
    ),
    (
        // A replaced `console.warn` is no ordinary program (the ruling of 2026-12-10): not
        // modelled, the write completes.
        "store writes twins: a replaced warning",
        "const [s] = createStore({ a: 0 });\nexport function f(c) { c.warn = null; }\ns.a = 1;\nvoid \"@a\";\n",
        &["a P U"],
    ),
    (
        "a site in a loop body that may run zero times",
        "export function App() { for (const x of []) { void \"@a\"; } for (const y of props) { void \"@b\"; } for (let i = 0; i < 0; i++) { void \"@c\"; } while (go()) { void \"@d\"; } return <p />; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "a site in the first iteration of a loop entered at once (an array literal's, F4 \
         vouching for `Array`; a counted loop; a truthy test; `do … while`; nested)",
        "export function A() { for (const x of [1]) { void \"@a\"; } return <p />; }\nexport function B() { for (let i = 0; i < 2; i++) { void \"@b\"; } return <p />; }\nexport function C() { for (;;) { void \"@c\"; break; } return <p />; }\nexport function D() { while (1) { void \"@d\"; break; } return <p />; }\nexport function E() { do { void \"@e\"; } while (go()); return <p />; }\nexport function F() { for (const x of [1, 2]) { for (var j = 3; j > 0; j--) { void \"@f\"; } } return <p />; }",
        &["a P P", "b P P", "c P P", "d P P", "e P P", "f P P"],
    ),
    (
        "what an entered loop leaves unproven: its update, a `do … while`'s test, a step after \
         a `break`, code after the loop, `for await`, a spread, a pattern, a replaced iterator",
        "export function App() { for (let i = 0; i < 2; i++, void \"@a\") {} do {} while (\"@b\"); for (const x of [1]) { if (x) break; void \"@c\"; } for (const x of [1]) {} void \"@d\"; return <p />; }\nexport async function B() { for await (const x of [1]) { void \"@e\"; } }\nexport function C(props) { for (const x of [...props.xs]) { void \"@f\"; } for (const [y] of [[1]]) { void \"@g\"; } return <p />; }\nexport function D() { for (let i = 0; i < 2; i += 1) { void \"@h\"; } return <p />; }\nexport function E() { for (let i = 0; i < 2; i++) { void \"@i\"; } return <p />; }",
        &[
            "a U U", "b U U", "c U U", "d U U", "e U U", "f U U", "g U U", "h U U", "i P P",
        ],
    ),
    (
        "a replaced array iterator: an array literal's loop may run zero times",
        "export function A() { for (const x of [1]) { void \"@a\"; } return <p />; }\nexport function patch() { Array.prototype[Symbol.iterator] = function* () {}; }",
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
        // Review 5 of lane B, R5-F3: its export is its only name (`Calls::anonymous_default`),
        // as a plain binding is a named one's.
        "an anonymous default export (its export its only name: an entry)",
        "export default function () { void \"@a\"; return <p />; }",
        &["a P P"],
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
        "export function App() { return <p />; /*{a*/function get() { return 1; }/*}*/ }\nexport function B() { if (false) { const f = /*{b*/() => 1/*}*/; } for (const x of []) { const g = /*{c*/() => 1/*}*/; } return <button onClick={/*{d*/() => 1/*}*/} />; }\nfunction Never() { const f = /*{e*/() => 1/*}*/; return null; }\nexport function C(props) { const { h = /*{f*/() => 1/*}*/ } = props; return <p />; }",
        &[
            "a created U U",
            "b created U U",
            "c created U U",
            "d created U U",
            "e created U U",
            "f created U U",
        ],
    ),
    // #331: TypeScript erases ambient (`declare`) code; nothing in it runs, and no site in it
    // invokes anything (a direct call, a tag, a compute function).
    (
        "#331 a declare const's initializer",
        "declare const x = (void \"@a\", 1);\ndeclare const k = createMemo(() => { void \"@k\"; return 1; });\nfunction Row() { void \"@c\"; return null; }\nfunction Kid() { void \"@b\"; return null; }\nexport function App() { declare const m = createMemo(() => { void \"@d\"; return 1; }); declare const z = <Row />; return <p />; }\nexport declare const Other = () => { void \"@o\"; return <Kid />; };\nvoid \"@e\";",
        &[
            "a U U", "k U U", "c U U", "b U U", "d U U", "o U U", "e P P",
        ],
    ),
    (
        "#331 declare enum, namespace, module, global",
        "function f() { void \"@a\"; return 1; }\ndeclare enum E { A = f() }\ndeclare const enum F { A = (void \"@b\", 1) }\ndeclare namespace N { const n = (void \"@c\", f()); namespace M { const m = (void \"@d\", 1); } }\ndeclare module \"m\" { void \"@e\"; f(); }\ndeclare global { void \"@f\"; }\nvoid \"@g\";",
        &[
            "a U U", "b U U", "c U U", "d U U", "e U U", "f U U", "g U U",
        ],
    ),
    (
        "#331 declare classes, functions and fields",
        "function f() { void \"@a\"; return 1; }\ndeclare class C extends (void \"@b\", Object) { static { void \"@c\"; f(); } [(void \"@d\", \"k\")]: number; }\ndeclare function g(a = (void \"@e\", 1)): void;\nclass D { declare [(void \"@f\", \"k\")]: number; }\nexport declare const h = (void \"@g\", () => { void \"@h\"; })();\nexport function App() { declare const m = (void \"@i\", 1); return <p />; }",
        &[
            "a U U", "b U U", "c U U", "d U U", "e U U", "f U U", "g U U", "h U U", "i U U",
        ],
    ),
    (
        "#331 overloads, abstract members, interfaces and type aliases",
        "export function App(): any;\nexport function App(a = (void \"@a\", 1)): any;\nexport function App(a = (void \"@b\", 1)) { return <p />; }\nabstract class A { abstract m(a?: number): void; abstract p: number; }\ninterface I { [(void \"@c\", \"k\")]: number }\ntype T = { \"@d\": number };",
        // `b`: an overloaded export is not a plain binding (no entry), declared or not.
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    // M7's direct calls and IIFEs: one in erased code runs nothing; its twin does.
    (
        "#331 a direct call or an IIFE in erased code",
        "function f() { void \"@a\"; return 1; }\ndeclare const y = f();\ndeclare const i = (() => { void \"@i\"; return 1; })();\nfunction g() { void \"@g\"; return 1; }\nconst z = g();\nconst h = (() => { void \"@h\"; return 1; })();",
        &["a U U", "i U U", "g P P", "h P P"],
    ),
    // F1-T: a timer's or a microtask's registration returns in the client build, where F4
    // vouches for the timers (the callback is not claimed to run); the server build is left
    // out (workerd throws on a timer set at global scope).
    (
        "F1-T a timer registered at module level returns (client build)",
        "setTimeout(() => {}); void \"@a\"; setTimeout(() => { void \"@b\"; }); void \"@c\";",
        &["a P U", "b P U", "c P U"],
    ),
    (
        "F1-T timers in an exported component (L1)",
        "export function App() { setTimeout(() => {}); void \"@a\"; setInterval(() => {}, 1000); void \"@b\"; queueMicrotask(() => {}); void \"@c\"; Promise.resolve().then(() => {}); void \"@d\"; setTimeout(() => {}, 0, 1, \"x\"); void \"@e\"; return <p />; }",
        &["a P U", "b P U", "c P U", "d P U", "e P U"],
    ),
    (
        "F1-T a callback held by a binding",
        "function tick() {}\nconst t = () => {};\nlet l = function () {};\nsetTimeout(tick); void \"@a\"; setTimeout(t, 10); void \"@b\"; queueMicrotask(l); void \"@c\";",
        &["a P U", "b P U", "c P U"],
    ),
    (
        "F1-T a callback that may be no function: a var, a written let, a parameter, a call",
        "var v = function () {};\nexport function A() { setTimeout(v); void \"@a\"; return <p />; }\nlet w = () => {}; w = null;\nexport function B() { setTimeout(w); void \"@b\"; return <p />; }\nexport function C(props) { setTimeout(props); void \"@c\"; return <p />; }\nfunction make() { return () => {}; }\nexport function D() { setTimeout(make()); void \"@d\"; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "F1-T a callback that may be no function where F4 does not judge it (`queueMicrotask`, `then`)",
        "var v = function () {};\nexport function A() { queueMicrotask(v); void \"@a\"; return <p />; }\nlet w = () => {}; w = null;\nexport function B() { queueMicrotask(w); void \"@b\"; return <p />; }\nexport function C(props) { queueMicrotask(props); void \"@c\"; return <p />; }\nfunction make() { return () => {}; }\nexport function D() { Promise.resolve().then(make()); void \"@d\"; return <p />; }\nexport function E() { Promise.resolve().then(\"x\"); void \"@e\"; return <p />; }\nexport function F() { const a = [() => {}]; queueMicrotask(...a); void \"@f\"; return <p />; }\nexport function G() { queueMicrotask(() => {}); void \"@g\"; return <p />; }",
        &[
            "a U U", "b U U", "c U U", "d U U", "e U U", "f U U", "g P U",
        ],
    ),
    (
        "F1-T `Promise.resolve(x)` reads `x.then` at once",
        "const o = { get then() { throw 0; } };\nexport function A() { Promise.resolve(o).then(() => {}); void \"@a\"; return <p />; }\nexport function B() { Promise.resolve().then(() => {}); void \"@b\"; return <p />; }\nexport function C() { Promise.resolve().catch(() => {}); void \"@c\"; return <p />; }",
        &["a U U", "b P U", "c U U"],
    ),
    (
        "F1-T an object delay runs its `valueOf`",
        "const o = { valueOf() { throw 0; } };\nexport function A() { setTimeout(() => {}, o); void \"@a\"; return <p />; }\nexport function B() { setTimeout(() => {}, 1); void \"@b\"; return <p />; }",
        &["a U U", "b P U"],
    ),
    (
        "F1-T a string delay is left out",
        "export function A() { setTimeout(() => {}, \"10\"); void \"@a\"; return <p />; }\nexport function B() { setTimeout(() => {}); void \"@b\"; return <p />; }",
        &["a U U", "b P U"],
    ),
    (
        "F1-T a delay or argument that may run code (F4 declines the module: a spread)",
        "const t = () => { throw 0; };\nconst o = { valueOf() { throw 0; } };\nexport function A() { setTimeout(() => {}, t()); void \"@a\"; return <p />; }\nexport function B() { setTimeout(() => {}, o); void \"@b\"; return <p />; }\nexport function C() { setTimeout(() => {}, \"10\"); void \"@c\"; return <p />; }\nexport function D() { setTimeout(() => {}, 1, o.x); void \"@d\"; return <p />; }\nexport function E() { const a = [() => {}]; setTimeout(...a); void \"@e\"; return <p />; }\nexport function F() { setTimeout(() => {}, ...[1]); void \"@f\"; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U", "f U U"],
    ),
    (
        "F1-T not the global's call: a member, `call`, optional, the wrong arity",
        "export function A() { window.setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function B() { globalThis.queueMicrotask(() => {}); void \"@b\"; return <p />; }\nexport function C() { setTimeout?.(() => {}); void \"@c\"; return <p />; }\nexport function D() { queueMicrotask(() => {}, 1); void \"@d\"; return <p />; }\nexport function E() { queueMicrotask(); void \"@e\"; return <p />; }\nexport function F() { Promise.resolve(1).then(() => {}); void \"@f\"; return <p />; }\nexport function G() { Promise.resolve().then(() => {}, () => {}); void \"@g\"; return <p />; }\nexport function H() { Promise.reject().then(() => {}); void \"@h\"; return <p />; }",
        &[
            "a U U", "b U U", "c U U", "d U U", "e U U", "f U U", "g U U", "h U U",
        ],
    ),
    (
        "F1-T a shadowed timer",
        "export function A() { const setTimeout = (f) => { throw 0; }; setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function B(queueMicrotask) { queueMicrotask(() => {}); void \"@b\"; return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "F1-T an imported timer",
        "import { setTimeout } from \"timers\";\nexport function App() { setTimeout(() => {}); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "F1-T F4: a timer written anywhere in the module",
        "export function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nfunction patch() { globalThis.setTimeout = (f) => { throw 0; }; }",
        &["a U U"],
    ),
    (
        "F1-T F4: a member named like a timer written",
        "export function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nconst w = {}; w.setTimeout = 1;",
        &["a U U"],
    ),
    (
        "F1-T F4: a canceller named",
        "export function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function stop() { clearTimeout(1); }",
        &["a U U"],
    ),
    (
        "F1-T F4: a string callback anywhere",
        "export function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function later() { setTimeout(\"tick()\"); }",
        &["a U U"],
    ),
    (
        "F1-T F4: `then` written",
        "export function App() { Promise.resolve().then(() => {}); void \"@a\"; return <p />; }\nconst p = {}; p.then = 1;",
        &["a U U"],
    ),
    (
        "F1-T F4: a timer held (`setTimeout.call`)",
        "export function App() { setTimeout(() => {}); void \"@a\"; setTimeout.call(null, () => {}); void \"@b\"; return <p />; }",
        &["a U U", "b U U"],
    ),
    // #341: four routes to the global object F4 missed; F1-T must not hold past any of them.
    (
        "F1-T F4: a timer's callback gets the global object as `this` (#341 G1)",
        "export function App() { Promise.resolve().then(() => {}); void \"@a\"; return <p />; }\nexport function later() { setTimeout(function () { const P = this.Promise; P.resolve = () => { throw 0; }; }); }",
        &["a U U"],
    ),
    (
        "F1-T F4: the global `event` (#341 G2)",
        "export function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function later() { event.currentTarget.setTimeout(() => {}); }",
        &["a U U"],
    ),
    (
        "F1-T F4: `Promise.resolve` written on any receiver (#341 G3)",
        "export function App() { Promise.resolve().then(() => {}); void \"@a\"; return <p />; }\nexport function later(g) { g.Promise.resolve = () => { throw 0; }; }",
        &["a U U"],
    ),
    (
        "F1-T F4: an ambient `declare const window` is the global object (#341 G4)",
        "declare const window: any;\nexport function App() { Promise.resolve().then(() => {}); void \"@a\"; return <p />; }\nexport function later() { window.Promise.resolve = () => { throw 0; }; }",
        &["a U U"],
    ),
    (
        "F1-T F4 #341 twins: an arrow's `this`, a parameter `event`, a lowercase member, a real binding",
        "declare var w: any;\nvar w = {};\nexport function App() { setTimeout(() => {}); void \"@a\"; Promise.resolve().then(() => {}); void \"@b\"; return <p />; }\nexport function later(event, g) { setTimeout(() => this); event.currentTarget.x; g.promise.resolve = 1; w.x = 1; }",
        &["a P U", "b P U"],
    ),
    // #333: a patch's computed key the module cannot tell may be a timer's name.
    (
        "F1-T F4: an object's computed key the module cannot tell (#333)",
        "import { patch } from \"./patch\";\nexport function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function later(k) { patch({ [k]: (f) => { throw 0; } }); }",
        &["a U U"],
    ),
    (
        "F1-T F4: a fresh object written by a key the module cannot tell (#333)",
        "import { patch } from \"./patch\";\nexport function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function later(k) { const o = {}; o[k] = (f) => { throw 0; }; patch(o); }",
        &["a U U"],
    ),
    (
        "F1-T F4 #333 twins: a key with a character no name has, a number, a symbol",
        "import { patch } from \"./patch\";\nexport function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function later(k) { patch({ [`data-${k}`]: 1, [0]: 2, [Symbol.iterator]: 3 }); }",
        &["a P U"],
    ),
    // W1: a spelled read on the global object is the bare global; the module stays judged.
    (
        "F1-T F4 W1: reads on the global object leave the timers intact",
        "export function App() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function later() { const w = window.innerWidth; window.scrollTo(0, 0); const m = window.matchMedia(\"(min-width: 1px)\").matches; window.setTimeout(() => {}); globalThis.fetch(\"/x\"); }",
        &["a P U"],
    ),
    (
        "F1-T F4 W1 twins: the global object held, written, or a route read",
        "export function A() { setTimeout(() => {}); void \"@a\"; return <p />; }\nconst w = window;\nexport function B() { setTimeout(() => {}); void \"@b\"; return <p />; }\nexport function later() { globalThis.x ||= 1; }",
        &["a U U", "b U U"],
    ),
    (
        "F1-T F4 W1 twins: the bare-name equivalence (`window.Promise.resolve`), the deny list",
        "export function A() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function later() { const P = window.Promise; P.resolve = () => { throw 0; }; }\nexport function B() { Promise.resolve().then(() => {}); void \"@b\"; return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "F1-T F4 W1 twins: `window.event`, `window.valueOf()`, a listener",
        "export function A() { setTimeout(() => {}); void \"@a\"; return <p />; }\nexport function later() { window.event; window.valueOf(); window.addEventListener(\"resize\", () => {}); }",
        &["a U U"],
    ),
    // F1-Q: a timer's or a microtask's callback is an entry, entered from the event loop once
    // its registration runs and returns (F1-T), in the client build, where the module's code
    // ends (fact Starvation) and nothing it shows may cancel it.
    (
        "F1-Q a timer's callback runs (client build)",
        "setTimeout(() => { void \"@a\"; });\nsetTimeout(() => { void \"@b\"; }, 10);\nsetInterval(() => { void \"@c\"; }, 10);\nqueueMicrotask(() => { void \"@d\"; });\nPromise.resolve().then(() => { void \"@e\"; });\nsetTimeout(() => { void \"@f\"; }, 0, 1, \"x\");",
        &["a P U", "b P U", "c P U", "d P U", "e P U", "f P U"],
    ),
    (
        "F1-Q a callback held by a binding, and what it calls directly",
        "function tick() { void \"@a\"; h(); }\nfunction h() { void \"@b\"; }\nconst later = () => { void \"@c\"; };\nsetTimeout(tick);\nqueueMicrotask(later);",
        &["a P U", "b P U", "c P U"],
    ),
    (
        "F1-Q in an exported component",
        "export function App() { setTimeout(() => { void \"@a\"; }); return <p />; }",
        &["a P U"],
    ),
    (
        "F1-Q nested: a registration inside an entered callback",
        "setTimeout(() => { setTimeout(() => { void \"@a\"; }); queueMicrotask(() => { void \"@b\"; }); });\nqueueMicrotask(() => { Promise.resolve().then(() => { void \"@c\"; }); });",
        &["a P U", "b P U", "c P U"],
    ),
    (
        "F1-Q × M14 P1: a timer's callback has no owner, so useContext there is not proven (development throws NoOwnerError)",
        "import { createContext, useContext } from 'solid-js';\nconst C = createContext(0);\nfunction use() { useContext(C); void \"@c\"; }\nsetTimeout(() => { void \"@a\"; useContext(C); void \"@b\"; });\nexport function App() { setTimeout(() => { use(); }); useContext(C); void \"@d\"; return <p />; }",
        &["c U U", "a P U", "b U U", "d P U"],
    ),
    (
        "F1-Q a callback that throws before the node",
        "setTimeout(() => { void \"@a\"; null.x; void \"@b\"; });",
        &["a P U", "b U U"],
    ),
    (
        "F1-Q twin: a nested registration after a throw",
        "setTimeout(() => { null.x; setTimeout(() => { void \"@a\"; }); });",
        &["a U U"],
    ),
    (
        "F1-Q twin: the registration after a throw, in a loop, dead, unreached",
        "export function A() { null.x; setTimeout(() => { void \"@a\"; }); return <p />; }\nexport function B() { for (const x of [1]) setTimeout(() => { void \"@b\"; }); return <p />; }\nexport function C() { if (false) setTimeout(() => { void \"@c\"; }); return <p />; }\nfunction never() { setTimeout(() => { void \"@d\"; }); }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "F1-Q twin: a callback declared outside a registration in a counted loop (it may run zero times)",
        "const h = () => { void \"@a\"; };\nfor (let i = 0; i < 0; i++) setTimeout(h);",
        &["a U U"],
    ),
    (
        "F1-Q: a registration in a counted loop's first iteration",
        "const h = () => { void \"@a\"; };\nfor (let i = 0; i < 1; i++) setTimeout(h);",
        &["a P U"],
    ),
    (
        "F1-Q twin: a callback declared outside a registration under a test the mode facts do not fold",
        "const g = () => { void \"@b\"; };\nlet ok = false;\nexport function flip() { ok = true; }\nif (ok) setTimeout(g);",
        &["b U U"],
    ),
    (
        "F1-Q twin: a callback in its temporal dead zone",
        "try { setTimeout(tick); } catch {}\nconst tick = () => { void \"@a\"; };",
        &["a U U"],
    ),
    (
        "F1-Q twin: an async or generator callback, a delay past 2^31 - 1",
        "setTimeout(async () => { void \"@a\"; });\nsetTimeout(function* () { void \"@b\"; });\nsetTimeout(() => { void \"@c\"; }, 1e10);",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "F1-Q twin: not a registration F1-T reads",
        "requestAnimationFrame(() => { void \"@a\"; });\nwindow.setTimeout(() => { void \"@b\"; });\nPromise.resolve(1).then(() => { void \"@c\"; });\n[1].forEach(() => { void \"@d\"; });",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "F1-Q twin: cleared by name",
        "const id = setTimeout(() => { void \"@a\"; });\nclearTimeout(id);",
        &["a U U"],
    ),
    (
        "F1-Q twin: string code",
        "setTimeout(() => { void \"@a\"; });\nexport function later() { setTimeout(\"tick()\"); }",
        &["a U U"],
    ),
    (
        "F1-Q twin: `Promise` replaced",
        "Promise.resolve().then(() => { void \"@a\"; });\nPromise.resolve = () => ({ then() {} });",
        &["a U U"],
    ),
    (
        "F1-Q twin: the module's code may not end",
        "setTimeout(() => { void \"@a\"; });\nwhile (true) {}",
        &["a U U"],
    ),
    (
        "F1-Q twin: a microtask chain",
        "setTimeout(() => { void \"@a\"; });\nconst f = () => queueMicrotask(f);\nf();",
        &["a U U"],
    ),
    (
        "F1-Q twin: a computed read may reach a canceller",
        "setTimeout(() => { void \"@a\"; });\nexport function stop(k) { document[k]; }",
        &["a U U"],
    ),
    (
        "F1-Q twin: `Reflect`, an enumerator",
        "setTimeout(() => { void \"@a\"; });\nexport function stop() { Reflect; }\nexport function B() { setTimeout(() => { void \"@b\"; }); return <p />; }\nObject.values({});",
        &["a U U", "b U U"],
    ),
    (
        "F1-Q twin: a computed read F4 tells (a loop counter), kept by the canceller scan",
        "setTimeout(() => { void \"@a\"; });\nconst xs = [1, 2];\nfor (let i = 0; i < 2; i++) xs[i];",
        &["a U U"],
    ),
    (
        "F1-Q twin: the global `close` (a worker's discards its tasks, jsdom's stops its timers)",
        "setTimeout(() => { void \"@a\"; });\nclose();\nexport function B() { queueMicrotask(() => { void \"@b\"; }); return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "F1-Q twin: the global `close` declared ambient (TypeScript erases the declaration)",
        "declare function close(): void;\nsetTimeout(() => { void \"@a\"; });\nexport function bye() { close(); }",
        &["a U U"],
    ),
    (
        "F1-Q control: a `close` of the module's own, a member `close`",
        "setTimeout(() => { void \"@a\"; });\nfunction close() {}\nclose();\nexport function shut(d) { d.close(); }",
        &["a P U"],
    ),
    (
        "F1-Q control: a spelled computed read",
        "setTimeout(() => { void \"@a\"; });\nconst o = { k: 1 };\no[\"k\"];",
        &["a P U"],
    ),
    // F1-Q × #329: each registration's callback is vouched on its own window
    // (`Starvation::starving`), never the module-wide answer: starving code outside a window
    // silences no callback, and code in one window silences only that registration's callback.
    (
        "F1-Q #329: starving code outside every window (a function never run) silences nothing (module-wide would)",
        "setTimeout(() => { void \"@a\"; });\nqueueMicrotask(() => { void \"@b\"; });\nPromise.resolve().then(() => { void \"@c\"; });\nfunction spin() { while (Date.now() > 0) {} }",
        &["a P U", "b P U", "c P U"],
    ),
    (
        "F1-Q #329: starving code in a user's listener the module never dispatches silences nothing",
        "setTimeout(() => { void \"@a\"; });\nqueueMicrotask(() => { void \"@b\"; });\nexport const App = () => <button onClick={() => { while (Date.now() > 0) {} }}>x</button>;",
        &["a P U", "b P U"],
    ),
    (
        "F1-Q #329 per callback: a timer's own loop after its node silences only the other timer",
        "setTimeout(() => { void \"@a\"; while (Date.now() > 0) {} });\nsetTimeout(() => { void \"@b\"; }, 20);",
        &["a P U", "b U U"],
    ),
    (
        "F1-Q #329 per callback: a nested timer whose outer callback loops after registering it",
        "setTimeout(() => { void \"@a\"; setTimeout(() => { void \"@b\"; }); while (Date.now() > 0) {} });\nsetTimeout(() => { void \"@c\"; }, 20);",
        &["a P U", "b U U", "c U U"],
    ),
    // A microtask waits for the current task and the jobs ahead of it. The timer window
    // also counts jobs queued behind it, which can starve a timer.
    (
        "F1-Q #329 microtask twin: the rest of the registering task is in its window",
        "queueMicrotask(() => { void \"@a\"; });\nPromise.resolve().then(() => { void \"@b\"; });\nwhile (Date.now() > 0) {}",
        &["a U U", "b U U"],
    ),
    (
        "F1-Q #329 microtask twin: an earlier-queued microtask's loop is in its window",
        "queueMicrotask(() => { while (Date.now() > 0) {} });\nqueueMicrotask(() => { void \"@a\"; });",
        &["a U U"],
    ),
    (
        "F1-Q #329 microtask twin: a self-queuing microtask starves timers but lets the next microtask run",
        "const walk = () => { queueMicrotask(walk); };\nqueueMicrotask(walk);\nqueueMicrotask(() => { void \"@a\"; });",
        &["a U U"],
    ),
    (
        "F1-Q #329 microtask twin: queued by a timer's callback that loops after queueing it",
        "setTimeout(() => { void \"@a\"; queueMicrotask(() => { void \"@b\"; }); while (Date.now() > 0) {} });",
        &["a P U", "b U U"],
    ),
    // #329's review fix: a registration's callers are in its window, a user's listener holding
    // a call of the registering function included.
    (
        "F1-Q #329 callers: a listener that calls the registering function, then loops",
        "function reg() { setTimeout(() => { void \"@a\"; }); queueMicrotask(() => { void \"@b\"; }); }\nreg();\nexport const App = () => <button onClick={() => { reg(); while (Date.now() > 0) {} }}>x</button>;",
        &["a U U", "b U U"],
    ),
    (
        "F1-Q #329 callers twin: the listener loops without calling it",
        "function reg() { setTimeout(() => { void \"@a\"; }); queueMicrotask(() => { void \"@b\"; }); }\nreg();\nexport const App = () => <button onClick={() => { while (Date.now() > 0) {} }}>x</button>;",
        &["a P U", "b P U"],
    ),
    // The twins: the same code, not declared, runs.
    (
        "#331 twins: the same code, not declared",
        "const x = (void \"@a\", 1);\nconst k = createMemo(() => { void \"@k\"; return 1; });\nfunction Row() { void \"@c\"; return null; }\nfunction Kid() { void \"@b\"; return null; }\nexport function App() { const m = createMemo(() => { void \"@d\"; return 1; }); const z = <Row />; return <p />; }\nexport const Other = () => { void \"@o\"; return <Kid />; };\nvoid \"@e\";",
        &[
            "a P P", "k P P", "c P P", "b P P", "d P P", "o P P", "e P P",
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

/// The section S row above, under a host attesting `uninstrumented` (no Solid instrumentation
/// hook reachable in the program, second re-review of B): the writes complete in the client.
#[test]
fn past_store_writes_where_uninstrumented() {
    let body = "const [s] = createStore({ a: 0, b: 1 });\nconst [l] = createStore([1]);\ns.a = 1;\ndelete s.b;\ns[\"a\"] = 2;\ns[0] = 3;\nvoid \"@a\";\n";
    let config = RenderConfig {
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..Default::default()
    };
    assert_eq!(answers_config(body, config), ["a P U"]);
    let refuted = RenderConfig {
        uninstrumented: solid_semantic::host::Uninstrumented::REFUTED,
        ..Default::default()
    };
    assert_eq!(answers_config(body, refuted), ["a U U"]);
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

/// F1-S2: `createUniqueId()` of `solid-js` completes in the client build only where the host
/// attests output that never hydrates (Solid 2.0.4's client returns `cl-${n}` there; a
/// hydrating client and the server build need an owner with an id), and a template converts
/// its string. Each row: the body, then each key's answers with `hydratable: false`,
/// unattested, and `hydratable: true`.
#[test]
fn unique_ids_need_output_that_never_hydrates() {
    const ROWS: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "a template of createUniqueId() in a component",
            "import { createUniqueId } from 'solid-js';\nexport function App() { const id = `x-${createUniqueId()}`; void \"@a\"; return <p id={id} />; }",
            &["a P U"],
            &["a U U"],
        ),
        (
            "renamed, bare, at module scope",
            "import { createUniqueId as uid } from 'solid-js';\nconst a = uid(); void \"@a\";\nconst b = `${(uid())}-${uid()}`; void \"@b\";",
            &["a P U", "b P U"],
            &["a U U", "b U U"],
        ),
        (
            "twin: a namespace member, an optional call, an argument",
            "import * as solid from 'solid-js';\nimport { createUniqueId } from 'solid-js';\nexport function A() { solid.createUniqueId(); void \"@a\"; return <p />; }\nexport function B() { createUniqueId?.(); void \"@b\"; return <p />; }\nexport function C() { (createUniqueId as any)(1); void \"@c\"; return <p />; }",
            &["a U U", "b U U", "c U U"],
            &["a U U", "b U U", "c U U"],
        ),
        (
            "twin: another package's, Solid's web package's, a shadowing parameter",
            "import { createUniqueId } from 'ids';\nimport { createUniqueId as webId } from '@solidjs/web';\nexport function A() { createUniqueId(); void \"@a\"; return <p />; }\nexport function B() { webId(); void \"@b\"; return <p />; }\nexport function C(createUniqueId) { `${createUniqueId()}`; void \"@c\"; return <p />; }",
            &["a U U", "b U U", "c U U"],
            &["a U U", "b U U", "c U U"],
        ),
        (
            "twin: the function itself converted",
            "import { createUniqueId } from 'solid-js';\nexport function App() { const id = `x-${createUniqueId}`; void \"@a\"; return <p />; }",
            &["a U U"],
            &["a U U"],
        ),
    ];
    let mut failures = Vec::new();
    for (name, body, fresh, unattested) in ROWS {
        for (hydratable, expected) in [
            (Known::Known(false), *fresh),
            (Known::Unknown, *unattested),
            (Known::Known(true), *unattested),
        ] {
            let found = answers_with(body, hydratable.clone());
            if found != expected {
                failures.push(format!(
                    "{name} ({hydratable:?}): found {found:?}, expected {expected:?}"
                ));
            }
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

#[test]
fn provider_owner_lookup_is_linear_across_siblings() {
    assert_linear(
        "provider owner lookup across sibling tags",
        512,
        |n| {
            let tags = "<Leaf />".repeat(n);
            format!(
                "import {{ createContext, useContext }} from 'solid-js';\nconst C = createContext(0);\nfunction Leaf() {{ return useContext(C); }}\nexport function App() {{ void \"@a\"; return <div>{tags}<C value={{1}}><Leaf /></C></div>; }}"
            )
        },
        |source| {
            assert_eq!(answers(source), ["a P P"]);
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

/// M14-P2: a call of `merge` or `omit` imported from `solid-js` completes, given sources that
/// are falsy literals, object or array literals, `const`s only such calls read holding one, or
/// the props a render hands the function holding the call (an exported component, or a local
/// one every site of which is a tag with no spread: no direct call, F1-D). `solid_equiv`'s
/// `executes` runs the same shapes.
const VIEWS: &[(&str, &str, &[&str])] = &[
    (
        "merge of defaults and the props of an exported component",
        "import { merge, omit } from 'solid-js';\nexport function App(props) { const p = merge({ a: 1 }, props); void \"@a\"; return <p />; }\nexport function B(props) { const p = merge(props, null, { b: 2 }); void \"@b\"; return <p />; }\nexport function C(props) { const p = omit(props, \"a\"); void \"@c\"; return <p />; }\nexport const D = (props) => { const p = merge({ a: 1 }, props, { b: 2 }); void \"@d\"; return <p />; };",
        &["a P P", "b P P", "c P P", "d P P"],
    ),
    (
        "a getter that throws is not read at creation",
        "import { merge, omit } from 'solid-js';\nexport function App(props) { const p = merge({ get a() { throw 0; }, set a(v) {}, m() {} }, props); void \"@a\"; return <p />; }\nexport function B(props) { const p = omit({ get a() { throw 0; } }, \"b\"); void \"@b\"; return <p />; }",
        &["a P P", "b P P"],
    ),
    (
        "module and local consts only merge reads, falsy and array sources, a renamed import",
        "import { merge as m, omit } from 'solid-js';\nconst DEFAULTS = { a: 1 };\nconst NONE = null;\nconst U = undefined;\nexport function App(props) { const p = m(DEFAULTS, props); void \"@a\"; return <p />; }\nexport function B(props) { const local = { b: 1 }; const p = m(NONE, U, local, props, void 0, false, 0, \"\", [1]); void \"@b\"; return <p />; }\nexport function C(props) { const p = omit(DEFAULTS, \"a\"); void \"@c\"; return <p />; }",
        &["a P P", "b P P", "c P P"],
    ),
    (
        "literals alone, at the top level, and no source at all",
        "import { merge, omit } from 'solid-js';\nconst x = merge({ a: 1 }, { b: 2 });\nconst y = merge();\nconst w = omit({ a: 1 }, \"a\");\nvoid \"@a\";",
        &["a P P"],
    ),
    (
        "a local component a tag with no spread renders",
        "import { merge } from 'solid-js';\nfunction Row(props) { const p = merge({ a: 1 }, props); void \"@a\"; return <i />; }\nexport function App() { return <div><Row x={1} /></div>; }",
        &["a P P"],
    ),
    (
        "a local component the module's own code renders",
        "import { merge } from 'solid-js';\nfunction Bare(props) { const p = merge({ a: 1 }, props); void \"@b\"; return <i />; }\nconst view = <Bare />;",
        &["b P P"],
    ),
    // Twins that stay unproven.
    (
        "a truthy primitive source throws (`$PROXY in 5`); omit of a nullish one too",
        "import { merge, omit } from 'solid-js';\nexport function A(props) { merge(5, props); void \"@a\"; return <p />; }\nexport function B(props) { merge(\"x\", props); void \"@b\"; return <p />; }\nexport function C(props) { merge(true, props); void \"@c\"; return <p />; }\nexport function D(props) { omit(undefined, \"a\"); void \"@d\"; return <p />; }\nexport function E(props) { omit(null); void \"@e\"; return <p />; }\nexport function F(props) { omit(); void \"@f\"; return <p />; }\nexport function G(props) { omit(0, \"a\"); void \"@g\"; return <p />; }",
        &[
            "a U U", "b U U", "c U U", "d U U", "e U U", "f U U", "g U U",
        ],
    ),
    (
        "a function source makes a memo; spread arguments; an optional call",
        "import { merge, omit } from 'solid-js';\nconst xs = [{}];\nconst KEYS = [\"a\"];\nexport function A(props) { merge(props, () => ({})); void \"@a\"; return <p />; }\nexport function B(props) { merge(...xs); void \"@b\"; return <p />; }\nexport function C(props) { omit(props, ...KEYS); void \"@c\"; return <p />; }\nexport function D(props) { merge?.({}, props); void \"@d\"; return <p />; }\nexport function E(props) { omit(merge({ a: 1 }, props), \"a\"); void \"@e\"; return <p />; }\nexport function F(props) { merge(5); void \"@f\"; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U", "f U U"],
    ),
    (
        "a source the module does not hold: an import, a let written, an exported or escaping const, a __proto__ key",
        "import { merge } from 'solid-js';\nimport { imported } from './other';\nlet L = {};\nL = 0;\nexport const E = { a: 1 };\nconst O = { a: 1 };\nfoo(O);\nconst S = { a: 1 };\nconst alias = merge(S);\nconst P = new Proxy({}, { has() { throw 0; } });\nexport function A(props) { merge(imported, props); void \"@a\"; return <p />; }\nexport function B(props) { merge(L, props); void \"@b\"; return <p />; }\nexport function C(props) { merge(E, props); void \"@c\"; return <p />; }\nexport function D(props) { merge(O, props); void \"@d\"; return <p />; }\nexport function F(props) { merge(S, props); void \"@f\"; return <p />; }\nexport function G(props) { merge({ __proto__: P }, props); void \"@g\"; return <p />; }\nexport function H(props) { merge({ \"__proto__\": P }, props); void \"@h\"; return <p />; }",
        &[
            "a U U", "b U U", "c U U", "d U U", "f U U", "g U U", "h U U",
        ],
    ),
    (
        "not solid-js's merge: a local function, another module, a subpath, signals, a namespace",
        "import { merge as fromStore } from 'solid-js/store';\nimport { merge as fromSignals } from '@solidjs/signals';\nimport { merge as mine } from './mine';\nimport * as S from 'solid-js';\nfunction merge(a, b) { throw 0; }\nexport function A(props) { merge({}, props); void \"@a\"; return <p />; }\nexport function B(props) { fromStore({}, props); void \"@b\"; return <p />; }\nexport function C(props) { fromSignals({}, props); void \"@c\"; return <p />; }\nexport function D(props) { mine({}, props); void \"@d\"; return <p />; }\nexport function E(props) { S.merge({}, props); void \"@e\"; return <p />; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U"],
    ),
    (
        "the props parameter not a render's props: a call site, a spread tag, a default, a write, a helper, a nested arrow",
        "import { merge } from 'solid-js';\nfunction Row(props) { merge({ a: 1 }, props); void \"@a\"; return <i />; }\nexport function App() { Row(5); return <div><Row /></div>; }\nconst o = {};\nfunction Spread(props) { merge({ a: 1 }, props); void \"@b\"; return <i />; }\nexport function B() { return <div><Spread {...o} /></div>; }\nexport function C(props = {}) { merge({}, props); void \"@c\"; return <p />; }\nexport function D(props) { props = 5; merge({}, props); void \"@d\"; return <p />; }\nfunction help(p) { return merge({}, p); }\nexport function E(props) { help(props); void \"@e\"; return <p />; }\nexport function F(props) { const f = () => merge({}, props); f(); void \"@f\"; return <p />; }\nexport function start(props) { merge({}, props); void \"@g\"; }",
        &[
            "a U U", "b U U", "c U U", "d U U", "e U U", "f U U", "g U U",
        ],
    ),
    (
        "a const holding a getter: a view reads it as `source[key]`, handing the getter the const",
        "import { merge, omit } from 'solid-js';\nimport { poison } from './other';\nconst D = { get x() { poison(this); return 1; } };\nconst S = { set x(v) {} };\nconst M = { m() { return 1; } };\nexport function A(props) { const v = merge(D, props); return <p>{v.x}</p>; }\nexport function B(props) { merge(D, props); void \"@b\"; return <p />; }\nexport function C(props) { omit(D, \"y\"); void \"@c\"; return <p />; }\nexport function E(props) { merge(S, props); void \"@e\"; return <p />; }\nexport function F(props) { merge(M, props); void \"@f\"; return <p />; }",
        &["b U U", "c U U", "e U U", "f P P"],
    ),
    // F4: the module replaces a built-in `merge` or `omit` relies on, in a function no chain
    // reaches (so only F4 decides; the control beside it writes another global).
    (
        "F4: Proxy, Array or Object.prototype visibly replaced",
        "import { merge, omit } from 'solid-js';\nfunction poison() { Proxy = class {}; }\nexport function A(props) { merge({}, props); void \"@a\"; omit(props); void \"@b\"; return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "F4: Array.prototype written",
        "import { merge } from 'solid-js';\nfunction poison(o) { o.push = () => 0; }\nexport function A(props) { merge({}, props); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "F4: Object.prototype written",
        "import { merge } from 'solid-js';\nfunction poison(o) { o.hasOwnProperty = () => 0; }\nexport function A(props) { merge({}, props); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
    (
        "F4 control: another global written",
        "import { merge, omit } from 'solid-js';\nfunction poison() { Other = class {}; }\nexport function A(props) { merge({}, props); void \"@a\"; omit(props); void \"@b\"; return <p />; }",
        &["a P P", "b P P"],
    ),
    (
        "F4: a Proxy binding shadows the global",
        "import { merge } from 'solid-js';\nfunction Proxy() {}\nexport function A(props) { merge({}, props); void \"@a\"; return <p />; }",
        &["a U U"],
    ),
];

#[test]
fn merge_and_omit_complete() {
    let mut failures = Vec::new();
    for (name, body, expected) in VIEWS {
        let found = answers(body);
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// M14 W-a: a local component that reads its props' `children` (`props.children` of a plain
/// first parameter never written, or a pattern destructuring `children` first) runs, at that
/// read, the children its tag's getter evaluates directly: one element, fragment or dynamic
/// expression that is not a condition, or the elements and fragments among several; only a
/// tag with no spread and no `children` attribute, a component every site of which is a tag
/// (no direct call), judged on the chain through that tag. `solid_equiv`'s `executes` runs the
/// same shapes.
const WAKES: &[(&str, &str, &[&str])] = &[
    (
        "a wrapper returning props.children runs its child component",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &["a P P", "b U U", "c U U", "d U U"],
    ),
    (
        "twin: the wrapper never reads its children",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Wrap(props) { return null; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "twin: read under a condition the facts do not decide, in a function never called, in its own JSX, in a loop",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction A(props) { return props.on && props.children; }\nfunction B(props) { const f = () => props.children; return null; }\nfunction C(props) { return <i>{props.children}</i>; }\nfunction D(props) { for (const x of [1]) props.children; return null; }\nexport function P() { return <A on={true}><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }\nexport function R() { return <C><KidC /></C>; }\nexport function S() { return <D><KidD /></D>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "a pattern destructuring children first, in the parameters or the body",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction A({ children }) { return null; }\nfunction B(props) { const { children, x } = props; return null; }\nexport function P() { return <A><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }",
        &["a P P", "b P P", "c U U", "d U U"],
    ),
    (
        "twin: another key destructured first, a default, rest only",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction A({ x, children }) { return null; }\nfunction B({ children } = {}) { return null; }\nfunction C({ ...rest }) { return null; }\nexport function P() { return <A x={1}><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }\nexport function R() { return <C><KidC /></C>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "twin: through merge, a member read before it, delete",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nimport { merge } from 'solid-js';\nfunction A(props) { const p = merge({}, props); return p.children; }\nfunction B(props) { props.x; return props.children; }\nfunction C(props) { delete props.children; return null; }\nexport function P() { return <A><Kid /></A>; }\nexport function Q() { return <B x={1}><KidB /></B>; }\nexport function R() { return <C><KidC /></C>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "twin: also called directly, rendered with a spread, given a children attribute too",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction A(props) { return props.children; }\nfunction B(props) { return props.children; }\nfunction C(props) { return props.children; }\nconst p = {};\nexport function P() { A({ children: 5 }); return <A><Kid /></A>; }\nexport function Q() { return <B {...p}><KidB /></B>; }\nexport function R() { return <C children={1}><KidC /></C>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "function children: reading them returns the function, never calls it",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap>{(v) => <Kid />}</Wrap></div>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "a dynamic expression child runs; a condition or a static marker does not",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction mark(x) { return x; }\nfunction Wrap(props) { return props.children; }\nexport function P() { return <Wrap>{mark(\"@e\")}</Wrap>; }\nexport function Q() { return <Wrap>{mark(1) ? mark(\"@f\") : 0}</Wrap>; }\nexport function R() { return <Wrap>{/*@once*/ mark(\"@g\")}</Wrap>; }",
        &[
            "a U U", "b U U", "c U U", "d U U", "e P P", "f U U", "g U U",
        ],
    ),
    (
        "several children: the elements run in order; a dynamic expression among them is a memo",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction mark(x) { return x; }\nfunction Wrap(props) { return props.children; }\nexport function P() { return <Wrap>text<Kid /></Wrap>; }\nexport function Q() { return <Wrap><KidC /><KidB /></Wrap>; }\nexport function R() { return <Wrap>x{mark(\"@e\")}</Wrap>; }",
        &["a P P", "b U U", "c P P", "d U U", "e U U"],
    ),
    (
        "nested wrappers wake in turn",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Wrap(props) { return props.children; }\nfunction Wrap2(props) { const c = props.children; return c; }\nexport function App() { return <div><Wrap><Wrap2><Kid /></Wrap2></Wrap></div>; }",
        &["a P P", "b U U", "c U U", "d U U"],
    ),
    (
        "twin: a module-level tag whose wrapper reads a binding in its temporal dead zone (the module never loads)",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Wrap(props) { late; return props.children; }\nconst early = <Wrap><KidB /></Wrap>;\nconst late = 1;\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "twin, each guard alone: a condition child whose test is the marked step, a wrapper also called directly in a function never called, a read in a loop that may run zero times",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction mark(x) { return x; }\nfunction Wrap(props) { return props.children; }\nfunction A(props) { return props.children; }\nfunction never() { A({ children: 5 }); }\nfunction B(props) { while (go()) { props.children; } return null; }\nexport function P() { return <Wrap>{mark(\"@e\") ? 1 : 0}</Wrap>; }\nexport function Q() { return <A><KidB /></A>; }\nexport function R() { return <B><KidC /></B>; }",
        &["a U U", "b U U", "c U U", "d U U", "e U U"],
    ),
    (
        "twin: an exported wrapper (an importer may render it with anything)",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nexport function Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
];

#[test]
fn children_reads_wake_their_tags() {
    let mut failures = Vec::new();
    for (name, body, expected) in WAKES {
        let found = answers(body);
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// M14 W-b: a local component whose `props.children` read is a child insert of a template of
/// its own code (`<div>{props.children}</div>`) runs its tag's children there, in the client
/// build where the host attests the DOM's output: the template's root is created where it is
/// written, every other part of the template is proven (fact M6, P1), and the insert reads the
/// value in a render effect computed at creation. Nothing is claimed in the server build.
/// `solid_equiv`'s `executes` runs the same shapes.
const INSERTS: &[(&str, &str, &[&str])] = &[
    (
        "a wrapper inserting props.children in its template runs its child (client)",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Wrap(props) { return <div>{props.children}</div>; }\nfunction Deep(props) { return <section><p class=\"x\">t</p><span>{props.children}</span></section>; }\nfunction Kept(props) { const v = <div>{props.children}</div>; return null; }\nfunction Mixed(props) { return <div>a<b />{props.children}c</div>; }\nexport function P() { return <Wrap><Kid /></Wrap>; }\nexport function Q() { return <Deep><KidB /></Deep>; }\nexport function R() { return <Kept><KidC /></Kept>; }\nexport function S() { return <Mixed><KidD /></Mixed>; }",
        &["a P U", "b P U", "c P U", "d P U"],
    ),
    (
        "twin: another part of the template may throw, before or after the hole",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction boom() { throw new Error(); }\nfunction A(props) { return <div>{boom()}{props.children}</div>; }\nfunction B(props) { return <div class={boom()}>{props.children}</div>; }\nfunction C(props) { return <div>{props.children}{boom()}</div>; }\nfunction D(props) { return <div><span>{props.x.y}</span>{props.children}</div>; }\nexport function P() { return <A><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }\nexport function R() { return <C><KidC /></C>; }\nexport function S() { return <D><KidD /></D>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "twin: a ref, a spread, a use: directive, a custom element in the template",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nconst o = {};\nfunction A(props) { let r; return <div ref={r}>{props.children}</div>; }\nfunction B(props) { return <div {...o}>{props.children}</div>; }\nfunction C(props) { return <div use:tip={1}>{props.children}</div>; }\nfunction D(props) { return <my-el>{props.children}</my-el>; }\nexport function P() { return <A><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }\nexport function R() { return <C><KidC /></C>; }\nexport function S() { return <D><KidD /></D>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "twin: a hole not created (a condition, a thunk, a component's children, a step before it throws)",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Box(props) { return null; }\nfunction A(props) { return props.on && <div>{props.children}</div>; }\nfunction B(props) { return () => <div>{props.children}</div>; }\nfunction C(props) { return <Box><div>{props.children}</div></Box>; }\nfunction D(props) { null.x; return <div>{props.children}</div>; }\nexport function P() { return <A on={true}><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }\nexport function R() { return <C><KidC /></C>; }\nexport function S() { return <D><KidD /></D>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "twin: not the whole hole, an attribute, a nested template",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction A(props) { return <div>{props.children ?? null}</div>; }\nfunction B(props) { return <div>{[props.children]}</div>; }\nfunction C(props) { return <div title={props.children} />; }\nfunction D(props) { return <div>{<span>{props.children}</span>}</div>; }\nexport function P() { return <A><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }\nexport function R() { return <C><KidC /></C>; }\nexport function S() { return <D><KidD /></D>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "a fragment's sibling written against the template's root runs before it: proven only where it completes",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Th() { throw new Error(); }\nfunction Reads(props) { return props.x; }\nfunction Ok() { return <i />; }\nfunction A(props) { return <><Th /><div>{props.children}</div></>; }\nfunction B(props) { return <><Reads x={null.x} /><div>{props.children}</div></>; }\nfunction C(props) { return <><Ok /><div>{props.children}</div></>; }\nfunction D(props) { return <><p /><div>{props.children}</div></>; }\nexport function P() { return <A><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }\nexport function R() { return <C><KidC /></C>; }\nexport function S() { return <D><KidD /></D>; }",
        &["a U U", "b U U", "c P U", "d P U"],
    ),
    (
        "a component sibling before the hole: proven only where P3a proves its tag",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Ok() { return <i />; }\nfunction Reads(props) { return props.x; }\nfunction A(props) { return <div><Ok />{props.children}</div>; }\nfunction B(props) { return <div><Reads x={null.x} />{props.children}</div>; }\nexport function P() { return <A><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }",
        &["a P U", "b U U", "c U U", "d U U"],
    ),
    (
        "a template reading a binding of the function holding the tag (proven on the chain that entered the wrapper), or a module binding",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nconst K = \"x\";\nfunction Mod(props) { return <div class={K === \"x\" ? \"a\" : \"b\"}>{props.children}</div>; }\nexport function P() { const k = \"x\"; function Wrap(props) { return <div class={k === \"x\" ? \"a\" : \"b\"}>{props.children}</div>; } return <section><Wrap><Kid /></Wrap>{1}</section>; }\nexport function Q() { return <Mod><KidD /></Mod>; }",
        &["a P U", "b U U", "c U U", "d P U"],
    ),
    (
        "twin: the binding in its temporal dead zone on the entering chain",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nexport function P() { function Wrap(props) { return <div class={k === \"x\" ? \"a\" : \"b\"}>{props.children}</div>; } const early = <Wrap><Kid /></Wrap>; const k = \"x\"; return <Wrap><KidB /></Wrap>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "a template proven on no chain holds for every tag",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nfunction Wrap(props) { return <div class=\"k\">{props.children}</div>; }\nexport function P() { return <Wrap><Kid /></Wrap>; }\nexport function Q() { return <div><Wrap><KidB /></Wrap></div>; }\nexport function R() { const v = <Wrap><KidC /></Wrap>; return null; }",
        &["a P U", "b P U", "c P U", "d U U"],
    ),
    (
        "twin: also called directly, exported, given a children attribute or a spread",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction KidD() { void \"@d\"; return null; }\nconst o = {};\nfunction A(props) { return <div>{props.children}</div>; }\nexport function B(props) { return <div>{props.children}</div>; }\nfunction C(props) { return <div>{props.children}</div>; }\nfunction D(props) { return <div>{props.children}</div>; }\nexport function P() { A({ children: 1 }); return <A><Kid /></A>; }\nexport function Q() { return <B><KidB /></B>; }\nexport function R() { return <C children={1}><KidC /></C>; }\nexport function S() { return <D {...o}><KidD /></D>; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
];

#[test]
fn inserted_children_reads_wake_their_tags() {
    let mut failures = Vec::new();
    for (name, body, expected) in INSERTS {
        let found = answers_under(body, Some(OutputMode::Dom));
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    // Only where the host attests the DOM's output.
    let (_, body, _) = INSERTS[0];
    for output in [None, Some(OutputMode::Ssr)] {
        let found = answers_under(body, output.clone());
        if found.iter().any(|answer| answer.contains(" P")) {
            failures.push(format!("{output:?}: {found:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// M14 K-Show: a `<Show>` of `solid-js` whose only `when` is a truthy literal (and at most a
/// boolean `keyed`) runs its children at its tag and calls a function child whose `length` is
/// not 0, on a chain where Solid may create its memos. `solid_equiv`'s `executes` runs the same
/// shapes.
const SHOWS: &[(&str, &str, &[&str])] = &[
    (
        "a truthy literal when runs its children; a function child whose length is not 0 is called",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nexport function P() { return <Show when={true}><Kid /></Show>; }\nexport function Q() { return <Show when=\"x\">{(v) => <KidB />}</Show>; }\nexport function R() { return <Show when={!0} keyed>{(v) => <KidC />}</Show>; }",
        &["a P P", "b P P", "c P P"],
    ),
    (
        "twin: a falsy literal, a signal, a 0-length function child",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nexport function P() { return <Show when={0}><Kid /></Show>; }\nexport function Q() { const [on] = createSignal(true); return <Show when={on()}><KidB /></Show>; }\nexport function R() { const v = <Show when={true}>{(x = 1) => <KidC />}</Show>; return null; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "twin: a fallback, a spread, a children attribute",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nconst p = {};\nexport function P() { return <Show when={true} fallback={1}><Kid /></Show>; }\nexport function Q() { return <Show when={true} {...p}><KidB /></Show>; }\nexport function R() { return <Show when={true} children={<KidC />} />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "twin: a data condition inside its child ranks below it",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction f(x) { return x; }\nexport function P() { let on = 0; return <Show when={true}>{f(on && <Kid />)}</Show>; }\nexport function Q() { let on = 0; return <Show when={true}>{(v) => on && <KidB />}</Show>; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "in a local component, inside a wrapper reading its children",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction Wrap(props) { return props.children; }\nfunction Local() { return <Show when={1}><Kid /></Show>; }\nexport function P() { return <Local />; }\nexport function Q() { return <Wrap><Show when={true}><KidB /></Show></Wrap>; }",
        &["a P P", "b P P", "c U U"],
    ),
    (
        "at the top level, a function child (the tag, a step that may throw, stops ruling L's exports)",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nconst top = <Show when={true}>{(v) => <KidC />}</Show>;\nexport function P() { return <Kid />; }",
        &["a U U", "b U U", "c P P"],
    ),
    (
        "twin: an exported function (ruling E, not opted in), a step before the tag throws",
        "function Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nexport function start() { const v = <Show when={true}><Kid /></Show>; }\nexport function Q() { null.x; return <Show when={true}>{(v) => <KidB />}</Show>; }",
        &["a U U", "b U U", "c U U"],
    ),
];

#[test]
fn truthy_shows_run_their_children() {
    let mut failures = Vec::new();
    for (name, body, expected) in SHOWS {
        let found = answers(body);
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// M14 K-Dynamic: `<Dynamic component={C}>` of `@solidjs/web` calls a plain function `C` the
/// module hands to nothing but tags and such `component` values.
const DYNAMICS: &[(&str, &str, &[&str])] = &[
    (
        "a function component runs at its tag: exported, in a local component",
        "import { Dynamic } from '@solidjs/web';\nfunction Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nfunction Local() { return <div><Dynamic component={KidB} x={1} /></div>; }\nexport function P() { return <Dynamic component={Kid} />; }\nexport function Q() { return <Local />; }",
        &["a P P", "b P P", "c U U"],
    ),
    (
        "twin: a conditional, a string, a let reassigned",
        "import { Dynamic } from '@solidjs/web';\nfunction Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nlet K = KidC;\nK = Kid;\nexport function P() { const on = true; return <Dynamic component={on ? Kid : KidB} />; }\nexport function Q() { return <Dynamic component=\"div\"><KidB /></Dynamic>; }\nexport function R() { return <Dynamic component={K} />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "twin: a member write, the binding handed elsewhere, exported",
        "import { Dynamic } from '@solidjs/web';\nfunction Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nKid.then = () => {};\nconst all = [KidB];\nexport function KidD() { return null; }\nexport function P() { return <><Dynamic component={Kid} /><Dynamic component={KidB} /></>; }\nexport { KidC };\nexport function Q() { return <Dynamic component={KidC} />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "twin: a spread, a second component, an async component, an E function",
        "import { Dynamic } from '@solidjs/web';\nfunction Kid() { void \"@a\"; return null; }\nfunction KidB() { void \"@b\"; return null; }\nfunction KidC() { void \"@c\"; return null; }\nconst p = {};\nasync function KidA() { await 0; return null; }\nexport function P() { return <Dynamic component={Kid} {...p} />; }\nexport function Q() { return <Dynamic component={KidB} component={KidA} />; }\nexport function start() { const v = <Dynamic component={KidC} />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "twin: Dynamic from solid-js names no component",
        "import { Dynamic as D2 } from \"solid-js\";\nfunction Kid() { void \"@a\"; return null; }\nexport function P() { return <D2 component={Kid} />; }",
        &["a U U"],
    ),
    (
        "twin: a var read before its declarator holds undefined",
        "import { Dynamic } from '@solidjs/web';\nconst shown = <Dynamic component={Kid} />;\nvar Kid = function () { void \"@a\"; return null; };\nexport function P() { const v = <Dynamic component={K} />; var K = () => { void \"@b\"; return null; }; return v; }",
        &["a U U", "b U U"],
    ),
];

#[test]
fn dynamic_components_run_at_their_tag() {
    let mut failures = Vec::new();
    for (name, body, expected) in DYNAMICS {
        let found = answers(body);
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// M14 K-Show: no hop out of ruling E's chain (`Chains::creates`): the store rule opts in to
/// exported functions, whose caller's context is unknown (inside an effect's callback,
/// development throws creating `Show`'s memos before it calls its child), so the write in a
/// timer that a `<Show>`'s function child registers there stays silent, while the same timer
/// registered directly is reported.
#[test]
fn ruling_e_takes_no_show_hop() {
    use solid_semantic::calls::Redirected;
    use solid_semantic::host::{AskRedirects, Host, RenderConfig, TypeScope};
    let source = "import { createStore, Show } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { const v = <Show when={true}>{(x) => { setTimeout(() => { state.count = 2; }); return null; }}</Show>; }\nexport function control() { setTimeout(() => { state.flag = 3; }); }\n";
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
        &[RuleSetting::new(store, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| {
        source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
    })
    .collect();
    assert_eq!(found, ["state.flag"], "{found:?}");
}

/// F1-Q's nested registrations (review of F1-Q): each is read once, when its function is
/// reached, whatever the order the module writes them in. Written last-reached first (each
/// function registers the one declared before it), a pass per level over every registration
/// was quadratic.
#[test]
fn nested_registrations_are_linear() {
    assert_linear(
        "nested timer registrations, declared in reverse",
        128,
        |n| {
            let mut source = String::new();
            for index in (1..n).rev() {
                source.push_str(&format!(
                    "function f{index}() {{ setTimeout(f{}); }}\n",
                    index + 1
                ));
            }
            source.push_str(&format!(
                "function f{n}() {{ void \"@a\"; }}\nsetTimeout(f1);\n"
            ));
            source
        },
        |source| {
            assert_eq!(answers(source), ["a P U"]);
        },
    );
}

/// Ruling Mount ([`solid_semantic::executes::Entries::mount`]): reports each `"@key"` string
/// literal's answers, `key shared mount tag`: the shared answer (`CheckCx::executes`, every
/// rule's and fact F2's), the answer with Mount opted in, each `client`/`server` `P` or `U`,
/// and `m` where the opted-in answer rests on Mount (`Executes::mounted`), `-` otherwise.
struct Mounted;

impl Check for Mounted {
    fn rule(&self) -> &'static str {
        "test/executes-mounted"
    }
    fn description(&self) -> &'static str {
        "the executes answers at each marked node, with and without ruling Mount"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        use solid_semantic::executes::Entries;
        let source = cx.source();
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(offset) = source[at..].find("\"@") {
            let start = at + offset;
            let end = source[start + 1..].find('"').unwrap() + start + 2;
            let key = &source[start + 2..end - 1];
            let span = Span::new(start as u32, end as u32);
            let letter = |exec: Exec| if exec == Exec::Proven { "P" } else { "U" };
            let mount = Entries {
                mount: true,
                ..Entries::default()
            };
            let (client, tag) = cx.executes_entries(span, Build::Client, mount);
            let (server, server_tag) = cx.executes_entries(span, Build::Server, mount);
            found.push(format!(
                "{key} {}{} {}{} {}",
                letter(cx.executes(span, Build::Client)),
                letter(cx.executes(span, Build::Server)),
                letter(client),
                letter(server),
                if tag || server_tag { "m" } else { "-" }
            ));
            at = end;
        }
        for message in found {
            cx.report(Span::new(0, 0), message, Vec::new());
        }
    }
}

fn mounted(body: &str) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let render = support::attesting(Default::default(), &AnalysisOptions::default());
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
        &[RuleSetting::new(&Mounted, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect()
}

/// Ruling Mount, the consumed fact: each case's body after [`IMPORTS`], and each key's
/// `key shared mount tag` ([`Mounted`]).
const MOUNTS: &[(&str, &str, &[&str])] = &[
    (
        "a thunk in a returned array is called (App holds JSX of its own: component-shaped)",
        "function Kid() { void \"@a\"; return null; }\nexport function App() { void \"@c\"; return [<p />, () => { void \"@b\"; return <Kid />; }]; }",
        &["a UU PP m", "c PP PP -", "b UU PP m"],
    ),
    (
        "what a thunk returns is read: a thunk in it is called, a component it renders runs",
        "function Kid() { void \"@a\"; return null; }\nexport function App() { return [<p />, () => () => { void \"@b\"; return 1; }, function () { void \"@c\"; return <Kid />; }]; }",
        &["a UU PP m", "b UU PP m", "c UU PP m"],
    ),
    (
        "twin: a thunk with a parameter is not called (the client calls length 0 only)",
        "export function App() { return [<p />, (x) => { void \"@a\"; return 1; }]; }",
        &["a UU UU -"],
    ),
    (
        "twin: a defaulted or rest parameter (length 0, still not a thunk the ruling grants)",
        "export function App() { return [<p />, (x = 1) => { void \"@a\"; return 1; }, (...r) => { void \"@b\"; return 1; }]; }",
        &["a UU UU -", "b UU UU -"],
    ),
    (
        "twin: async and generator thunks",
        "export function App() { return [<p />, async () => { void \"@a\"; return 1; }, function* () { void \"@b\"; }]; }",
        &["a UU UU -", "b UU UU -"],
    ),
    (
        "an earlier part that may throw ends the read; a later one does not",
        "const x = 1;\nexport function App() { return [<p />, () => { void \"@a\"; return 1; }, x, () => { void \"@b\"; return 1; }]; }",
        &["a UU PP m", "b UU UU -"],
    ),
    (
        "an earlier thunk that may throw ends the read",
        "export function App() { return [<p />, () => { throw 1; }, () => { void \"@a\"; return 1; }]; }",
        &["a UU UU -"],
    ),
    (
        "an earlier thunk that completes does not",
        "export function App() { return [<p />, () => 1, () => { void \"@a\"; return 1; }]; }",
        &["a UU PP m"],
    ),
    (
        "twin: the return does not complete (a component tag after the thunk may throw)",
        "function Boom() { throw 1; }\nexport function App() { return [() => { void \"@a\"; return 1; }, <Boom />]; }",
        &["a UU UU -"],
    ),
    (
        "twin: a step before the return may throw",
        "export function App() { null.x; return [<p />, () => { void \"@a\"; return 1; }]; }",
        &["a UU UU -"],
    ),
    (
        "twin: a finally block replaces the returned value",
        "export function App() { try { return [<p />, () => { void \"@a\"; return 1; }]; } finally { return null; } }",
        &["a UU UU -"],
    ),
    (
        "twin: a conditional return",
        "export function App(props) { if (props.x) return [<p />, () => { void \"@a\"; return 1; }]; return <b />; }",
        &["a UU UU -"],
    ),
    (
        "twin: a value built and dropped (const v = …) is not returned",
        "export function App() { const v = [<p />, () => { void \"@a\"; return 1; }]; return <b />; }",
        &["a UU UU -"],
    ),
    (
        "twin: a local component's return is no root",
        "function Inner() { return [<p />, () => { void \"@a\"; return 1; }]; }\nexport function App() { return <Inner />; }",
        &["a UU UU -"],
    ),
    (
        "twin: an exported function that is not component-shaped (ruling E) is no root",
        "export function helper() { return [() => { void \"@a\"; return 1; }]; }",
        &["a UU UU -"],
    ),
    (
        "twin: an exported let, written",
        "export let App = () => [<p />, () => { void \"@a\"; return 1; }];\nApp = () => null;",
        &["a UU UU -"],
    ),
    (
        "twin: an anonymous default export (an entry, R5-F3: as the named arrow below)",
        "export default () => [<p />, () => { void \"@a\"; return 1; }];",
        &["a UU PP m"],
    ),
    (
        "twin: a return in a nested function is no root",
        "export function App() { const f = () => [() => { void \"@a\"; return 1; }]; f(); return <p />; }",
        &["a UU UU -"],
    ),
    (
        "an arrow's expression body is returned",
        "export const App = () => [<p />, () => { void \"@a\"; return 1; }];",
        &["a UU PP m"],
    ),
    (
        "fragments and parentheses are looked through",
        "export function App() { return (<><p />{/* c */}text<>{null}</></>); }\nexport function B() { return (<><i />{() => 1}</>); }",
        &[],
    ),
];

#[test]
fn mount_reads_what_an_exported_component_returns() {
    let mut failures = Vec::new();
    for (name, body, expected) in MOUNTS {
        let found = mounted(body);
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// M14 K-For: a `<For>` in a consumed value creates its rows ([`Mounted`]'s answers); its tag
/// completes in every build (the shared answer after it).
const FORS: &[(&str, &str, &[&str])] = &[
    (
        "a For returned runs its rows",
        "export function App() { return <For each={[1, 2]}>{(item, index) => { void \"@a\"; return null; }}</For>; }",
        &["a UU PP m"],
    ),
    (
        "keyed literals, a function callback, in a fragment",
        "export function App() { return <><p /><For each={['x']} keyed={false}>{function (item) { void \"@a\"; return null; }}</For></>; }\nexport function B() { return <For each={[null]} keyed>{(item) => { void \"@b\"; return null; }}</For>; }",
        &["a UU PP m", "b UU PP m"],
    ),
    (
        "a row's value is read: a For, a thunk it returns",
        "export function App() { return <For each={[1]}>{(i) => <For each={[2]}>{(j) => () => { void \"@a\"; return 1; }}</For>}</For>; }",
        &["a UU PP m"],
    ),
    (
        "the For tag completes in every build (no premise)",
        "export function App() { const v = <For each={[1]}>{() => { throw 1; }}</For>; void \"@a\"; return <p />; }",
        &["a PP PP -"],
    ),
    (
        "a fallback: never read (the list is not empty), the tag completes",
        "export function App() { const v = <For each={[1]} fallback={<b />}>{() => null}</For>; void \"@a\"; return <p />; }",
        &["a PP PP -"],
    ),
    (
        "twin: a fallback that throws, a step of the tag's",
        "const t = () => { throw 1; };\nexport function App() { const v = <For each={[1]} fallback={t()}>{() => null}</For>; void \"@a\"; return <p />; }",
        &["a UU UU -"],
    ),
    (
        "twin: a For built and dropped",
        "export function App() { const v = <For each={[1]}>{(i) => { void \"@a\"; return null; }}</For>; return <p />; }",
        &["a UU UU -"],
    ),
    (
        "twin: an empty each",
        "export function App() { return <For each={[]}>{(i) => { void \"@a\"; return null; }}</For>; }",
        &["a UU UU -"],
    ),
    (
        "an each of any elements, judged at the tag; twins: a binding, a spread",
        "const list = [1];\nconst one = 1;\nexport function A() { return <For each={list}>{(i) => { void \"@a\"; return null; }}</For>; }\nexport function B() { return <For each={[one]}>{(i) => { void \"@b\"; return null; }}</For>; }\nexport function C() { return <For each={[...[1]]}>{(i) => { void \"@c\"; return null; }}</For>; }\nexport function D() { return <For each={[, 1]}>{(i) => { void \"@d\"; return null; }}</For>; }",
        &["a UU UU -", "b UU PP m", "c UU UU -", "d UU PP m"],
    ),
    (
        "twin: an each element in its dead zone, one that throws",
        "const t = () => { throw 1; };\nexport function App() { return [<For each={[late]}>{(i) => { void \"@a\"; return null; }}</For>, <For each={[t()]}>{(i) => { void \"@b\"; return null; }}</For>]; }\nconst late = 1;",
        &["a UU UU -", "b UU UU -"],
    ),
    (
        "twin: keyed a function, a spread, two each",
        "const k = (x) => x;\nconst p = {};\nexport function App() { return [<For each={[1]} keyed={k}>{(i) => { void \"@a\"; return null; }}</For>, <For each={[1]} {...p}>{(i) => { void \"@b\"; return null; }}</For>, <For each={[1]} each={[]}>{(i) => { void \"@c\"; return null; }}</For>]; }",
        &["a UU UU -", "b UU UU -", "c UU UU -"],
    ),
    (
        "a pattern or a default in the callback's parameters: its own steps; an async callback",
        "export function A() { return <For each={[1]}>{({ a }) => { void \"@a\"; return null; }}</For>; }\nexport function B() { return <For each={[1]}>{(i = 1) => { void \"@b\"; return null; }}</For>; }\nexport function C() { return <For each={[1]}>{async (i) => { void \"@c\"; return null; }}</For>; }",
        &["a UU UU m", "b UU PP m", "c UU UU -"],
    ),
    (
        "twin: a callback held by a binding, two children",
        "const row = (i) => { void \"@a\"; return null; };\nexport function App() { return [<For each={[1]}>{row}</For>, <For each={[1]}>{(i) => { void \"@b\"; return null; }}{null}</For>]; }",
        &["a UU UU -", "b UU UU -"],
    ),
    (
        "twin: inside a native element (M6's), in a local component's return",
        "function Inner() { return <For each={[1]}>{(i) => { void \"@b\"; return null; }}</For>; }\nexport function App() { return [<div><For each={[1]}>{(i) => { void \"@a\"; return null; }}</For></div>, <Inner />]; }",
        &["b UU UU -", "a UU UU -"],
    ),
    (
        "a row that may throw ends the read; one that completes does not",
        "export function App() { return [<For each={[1]}>{(i) => { i.x; return 1; }}</For>, () => { void \"@a\"; return 1; }]; }\nexport function B() { return [<For each={[1]}>{(i) => 1}</For>, () => { void \"@b\"; return 1; }]; }",
        &["a UU UU -", "b UU PP m"],
    ),
    (
        "twin: a shadowed For",
        "export function App() { const For = (props) => null; return <For each={[1]}>{(i) => { void \"@a\"; return null; }}</For>; }",
        &["a UU UU -"],
    ),
    (
        "ruling Mount's F2 twin: the write a row runs, F2's shared answer unchanged",
        "export function C() { const [o, setO] = createSignal(false); if (o()) return <p />; return <For each={[1]}>{() => { void \"@a\"; setO(true); return null; }}</For>; }\nexport function D() { const [o, setO] = createSignal(false); return <For each={[1]}>{() => { void \"@b\"; setO(true); return null; }}</For>; }",
        &["a UU UU -", "b UU PP m"],
    ),
];

#[test]
fn for_rows_run_where_their_value_is_read() {
    let mut failures = Vec::new();
    for (name, body, expected) in FORS {
        let found = mounted(body);
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// M14 K-Provider: the head of each [`PROVIDERS`] case (after [`IMPORTS`]): two closed
/// contexts, a marked component reading neither, one reading `C` (its default `0`), a
/// throwing component.
const PROVIDER_HEAD: &str = "import { createContext, useContext } from 'solid-js';\nconst C = createContext(0);\nconst D = createContext();\nfunction Kid() { void \"@k\"; return null; }\nfunction Uses() { void \"@u\"; useContext(C); void \"@v\"; return null; }\nfunction Boom(): any { throw new Error('boom'); }\n";

/// M14 K-Provider: each case's body after [`PROVIDER_HEAD`], and each key's
/// `key shared mount tag` ([`Mounted`]).
const PROVIDERS: &[(&str, &str, &[&str])] = &[
    (
        "a provider returned runs its children: a local component, under its owner (P1)",
        "export function App() { return <C value={1}><Uses /></C>; }",
        &["k UU UU -", "u UU PP m", "v UU PP m"],
    ),
    (
        "a second component child: not proven (W-a's own limit: `<W><Kid /><Kid2 /></W>` too)",
        "export function App() { return <C value={1}><Kid /><Uses /></C>; }",
        &["k UU PP m", "u UU UU -", "v UU UU -"],
    ),
    (
        "a context with no default, no value; text, a native element holding the tag",
        "export function App() { return <D>text<div><Kid /></div></D>; }",
        &["k UU PP m", "u UU UU -", "v UU UU -"],
    ),
    (
        "the children an exported wrapper is given (the ThemeProvider pattern)",
        "export function Theme(props: any) { return <C value={2}>{(void \"@a\", props.children)}</C>; }",
        &["k UU UU -", "u UU UU -", "v UU UU -", "a UU PP m"],
    ),
    (
        "nested providers: the inner one's read too",
        "export function App() { return <C value={1}><D value={2}><Uses /></D></C>; }",
        &["k UU UU -", "u UU PP m", "v UU PP m"],
    ),
    (
        "a thunk child is called by the read (flatten)",
        "export function App() { return <C value={1}>{() => { void \"@a\"; return <Kid />; }}</C>; }",
        &["k UU PP m", "u UU UU -", "v UU UU -", "a UU PP m"],
    ),
    (
        "the read completes: the part after the provider is read",
        "export function App() { return [<C value={1}><p /></C>, () => { void \"@a\"; return 1; }]; }",
        &["k UU UU -", "u UU UU -", "v UU UU -", "a UU PP m"],
    ),
    (
        "the tag completes in every build (the shared answer, no premise)",
        "export function App() { const v = <C value={1}><Kid /></C>; void \"@a\"; return <p />; }",
        &["k UU UU -", "u UU UU -", "v UU UU -", "a PP PP -"],
    ),
    (
        "twin: a component among the children may throw, the part after it is not read",
        "export function App() { return [<C value={1}><Kid /></C>, () => { void \"@a\"; return 1; }]; }",
        &["k UU PP m", "u UU UU -", "v UU UU -", "a UU UU -"],
    ),
    (
        "twin: a value that throws",
        "function boom(): number { throw new Error('b'); }\nexport function App() { return <C value={boom()}><Kid /></C>; }",
        &["k UU UU -", "u UU UU -", "v UU UU -"],
    ),
    (
        "twin: a child that throws before the tag; before a nested provider",
        "export function App() { return <C value={1}><Boom /><Kid /></C>; }\nexport function B() { return <C value={1}><Boom /><D><Uses /></D></C>; }",
        &["k UU UU -", "u UU UU -", "v UU UU -"],
    ),
    (
        "twin: a provider under a condition, or returned under one",
        "const flag = Math.random() > 2;\nexport function App() { return flag ? <C value={1}><Kid /></C> : null; }\nexport function B() { if (flag) return <D><Uses /></D>; return null; }",
        &["k UU UU -", "u UU UU -", "v UU UU -"],
    ),
    (
        "twin: a provider inside a For's row (not read)",
        "export function App() { return <For each={[1]}>{() => <C value={1}><Kid /></C>}</For>; }",
        &["k UU UU -", "u UU UU -", "v UU UU -"],
    ),
    (
        "twin: a spread, a second prop, a children attribute",
        "export function App() { return <C {...{ value: 1 }}><Kid /></C>; }\nexport function B() { return <C value={1} other={2}><Kid /></C>; }\nexport function E() { return <C value={1} children={<Uses />} />; }",
        &["k UU UU -", "u UU UU -", "v UU UU -"],
    ),
    (
        "twin: Ctx.Provider (no such member in 2.0)",
        "export function App() { return <C.Provider value={1}><Kid /></C.Provider>; }",
        &["k UU UU -", "u UU UU -", "v UU UU -"],
    ),
];

/// M14 K-Provider's refusals on the context itself: not `solid-js`'s `createContext`, exported,
/// referenced otherwise, a `let`, a local one, a function named like a context.
const PROVIDER_CONTEXTS: &[(&str, &str, &[&str])] = &[
    (
        "a foreign createContext",
        "import { createContext } from './stub';\nconst X = createContext(0);\nfunction Kid() { void \"@k\"; return null; }\nexport function App() { return <X value={1}><Kid /></X>; }",
        &["k UU UU -"],
    ),
    (
        "exported, referenced otherwise, a let",
        "import { createContext } from 'solid-js';\nexport const X = createContext(0);\nconst Y = createContext(0);\nexport const alias = Y;\nlet Z = createContext(0);\nfunction Kid() { void \"@k\"; return null; }\nexport function App() { return <X value={1}><Kid /></X>; }\nexport function B() { return <Y value={1}><Kid /></Y>; }\nexport function E() { return <Z value={1}><Kid /></Z>; }",
        &["k UU UU -"],
    ),
    (
        "a context created in the component",
        "import { createContext } from 'solid-js';\nfunction Kid() { void \"@k\"; return null; }\nexport function App() { const X = createContext(0); return <X value={1}><Kid /></X>; }",
        &["k UU UU -"],
    ),
    (
        "a const named like a context, not one",
        "import { createContext } from 'solid-js';\nconst made = createContext(0);\nconst ThemeContext = { made };\nconst Other = Object.assign((p: any) => null, {});\nfunction Kid() { void \"@k\"; return null; }\nexport function App() { return <Other value={1}><Kid /></Other>; }",
        &["k UU UU -"],
    ),
];

#[test]
fn provider_children_run_where_their_value_is_read() {
    let mut failures = Vec::new();
    for (name, body, expected) in PROVIDERS {
        let found = mounted(&format!("{PROVIDER_HEAD}{body}"));
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    for (name, body, expected) in PROVIDER_CONTEXTS {
        let found = mounted(body);
        if found != *expected {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Ruling L+: where nothing can read the module's bindings once its body fails (Vite attested,
/// Solid's renderer, no import cycle: `CheckCx::sealed`) and D2 proves no certain throw at load
/// (`Modes::load`), an importer reaching an export implies every top-level step completed: an
/// `await`, a global's read, a conversion, a call the list does not prove. Both exported entries
/// (a component; ruling E's function, opted in), never the module's own code after the step.
/// W7: where D2 proves the load throws (it marks the export dead), executes proves nothing;
/// without Vite, or with a module of the project imported, L+ claims nothing. Runtime twins:
/// `solid_equiv`'s `executes::loaded_modules_hold_at_runtime`.
#[test]
fn ruling_l_plus_every_top_level_step() {
    struct Loaded;
    impl Check for Loaded {
        fn rule(&self) -> &'static str {
            "test/executes-loaded"
        }
        fn description(&self) -> &'static str {
            "dead and executes at each marker"
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let source = cx.source().to_owned();
            let mut found = Vec::new();
            for key in ["@a", "@e", "@m"] {
                let Some(start) = source.find(&format!("\"{key}\"")) else {
                    continue;
                };
                let span = Span::new(start as u32, start as u32 + key.len() as u32 + 2);
                for build in [Build::Client, Build::Server] {
                    let dead = if cx.dead(span, build) { "dead" } else { "-" };
                    let (exec, _) = cx.executes_entries(
                        span,
                        build,
                        Entries {
                            exported_functions: true,
                            ..Entries::default()
                        },
                    );
                    let proven = if exec == Exec::Proven { "P" } else { "U" };
                    found.push(format!("{key} {dead} {proven}"));
                }
            }
            cx.report(Span::new(0, 0), found.join(" | "), Vec::new());
        }
    }
    let exports = "export function App() { void \"@a\"; return <p />; }\nexport function helper() { void \"@e\"; }\n";
    let both = |answer: &str| format!("@a {answer} | @a {answer} | @e {answer} | @e {answer}");
    let cases: Vec<(&str, String, bool, String)> = vec![
        (
            "an await",
            format!("await Promise.resolve();\n{exports}"),
            true,
            both("- P"),
        ),
        (
            "globals, a conversion, Solid's calls the list does not prove",
            format!(
                "const f = new Intl.NumberFormat('en-US');\nconst el = document.getElementById('x');\nconst s = String(f) + Error.name;\ncreateContext();\nawait Promise.resolve();\n{exports}"
            ),
            true,
            both("- P"),
        ),
        (
            "the module's own code after the await",
            format!("await Promise.resolve();\nvoid \"@m\";\n{exports}"),
            true,
            format!("{} | @m - U | @m - U", both("- P")),
        ),
        // W7: D2's certain throw.
        (
            "null.x after the await",
            format!("await Promise.resolve();\n// @ts-ignore\nnull.x;\n{exports}"),
            true,
            both("dead U"),
        ),
        (
            "a throw",
            format!("await Promise.resolve();\nthrow new Error('load');\n{exports}"),
            true,
            both("dead U"),
        ),
        // Vacuous where the step never completes (an importer never obtains the export): an
        // await that never settles, a global the server lacks (no D2 certain throw there).
        (
            "an await that never settles",
            format!("await new Promise(() => {{}});\n{exports}"),
            true,
            both("- P"),
        ),
        (
            "a global the server lacks",
            format!("const w = window.innerWidth;\n{exports}"),
            true,
            both("- P"),
        ),
        // W7 per build: D2's certain throw in one build blocks that build alone.
        (
            "a throw on the server only",
            format!(
                "import {{ isServer }} from '@solidjs/web';\nif (isServer) throw new Error('s');\n{exports}"
            ),
            true,
            "@a - P | @a dead U | @e - P | @e dead U".to_owned(),
        ),
        (
            "a throw in the client only",
            format!(
                "import {{ isServer }} from '@solidjs/web';\nif (!isServer) throw new Error('c');\n{exports}"
            ),
            true,
            "@a dead U | @a - P | @e dead U | @e - P".to_owned(),
        ),
        // Not sealed: `require`, `import.meta.glob`, a stylesheet (a module of the project).
        (
            "a require",
            format!("const r = require('./x');\n{exports}"),
            true,
            both("- U"),
        ),
        (
            "an import.meta.glob",
            format!("const g = import.meta.glob('./*.tsx', {{ eager: true }});\n{exports}"),
            true,
            both("- U"),
        ),
        (
            "a stylesheet",
            format!("import './theme.css';\nawait Promise.resolve();\n{exports}"),
            true,
            both("- U"),
        ),
        (
            "no Vite attested",
            format!("await Promise.resolve();\n{exports}"),
            false,
            both("- U"),
        ),
        (
            "a module of the project imported",
            format!("import {{ x }} from './x';\nawait Promise.resolve(x);\n{exports}"),
            true,
            both("- U"),
        ),
    ];
    let vite = support::vite_render();
    let dom = support::dom_render();
    let mut failures = Vec::new();
    for (name, body, attested, expected) in cases {
        let source = format!("import {{ createContext }} from 'solid-js';\n{body}");
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
        let options = AnalysisOptions {
            host: solid_semantic::host::Host {
                render: if attested { &vite } else { &dom },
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
            &[RuleSetting::new(&Loaded, Severity::Warning)],
        )
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect();
        if found != [expected.clone()] {
            failures.push(format!("{name}: {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
