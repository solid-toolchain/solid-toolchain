//! Effective writes (research F2, `solid_semantic::writes`): each shape the fact answers yes
//! for, and each shape it must decline (`None`): the round-3 findings, the tags that never
//! render, the self-review's attempts to make a flip not happen. `solid_equiv`'s
//! `tests/writes.rs` runs the runtime side of the same shapes under Solid 2.0.4.

use oxc_allocator::Allocator;
use oxc_ast::ast::Statement;
use oxc_syntax::symbol::SymbolId;
use solid_html::content::Context as Html;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::components::ComponentShapes;
use solid_semantic::effects::{Ask, Builds, Completion, Context, Oracle};
use solid_semantic::executes::{Exec, Executes};
use solid_semantic::modes::Modes;
use solid_semantic::writes::{self, Module, Via, Writes, branches_differ, decides, static_markup};
use solid_semantic::{Imports, build_scoping};

const IMPORTS: &str =
    "import { createSignal, createMemo, createEffect, flush, onSettled } from \"solid-js\";\n";

/// The answer for the signal `open` and the component `App` of `body` (after [`IMPORTS`]):
/// `L` (listener), `T` (timer) or `-` (`None`).
fn answer(body: &str) -> char {
    ask(body).0
}

/// Both answers: [`answer`], and `Writes::flips_choice`'s (the flip, and the source of the
/// `return` the first run takes and of the other run's), checked to imply `flips`.
fn ask(body: &str) -> (char, Option<(char, String, String)>) {
    let source = format!("{IMPORTS}{body}");
    questions(&source, |writes, module, symbol, calls| {
        let owner = calls.bound(symbol("App")).expect("App is a function");
        let flip = writes.flips(module, symbol("open"), owner);
        let choice = writes.flips_choice(module, symbol("open"), owner);
        // The shared answers are F2's before `Module`: every premise found per question.
        assert_eq!(
            writes.unshared(symbol("open"), owner),
            (flip, choice),
            "shared and unshared answers differ:\n{source}"
        );
        let flips = letter(flip.map(|flip| flip.via));
        let text = |span: oxc_span::Span| source[span.start as usize..span.end as usize].to_owned();
        let chosen = choice.map(|choice| {
            (
                letter(Some(choice.flip.via)),
                text(choice.taken),
                text(choice.other),
            )
        });
        if let Some((via, _, _)) = &chosen {
            assert_eq!(*via, flips, "flips_choice implies flips");
        }
        if let Some(choice) = choice {
            assert_ne!(
                (choice.taken, choice.taken_value),
                (choice.other, choice.other_value)
            );
        }
        (flips, chosen)
    })
}

/// A flip's letter: `L` (listener), `T` (timer), `A` (array method), `-` (`None`).
fn letter(via: Option<Via>) -> char {
    match via {
        Some(Via::Listener) => 'L',
        Some(Via::Timer) => 'T',
        Some(Via::ArrayNow) => 'A',
        None => '-',
    }
}

/// Runs `question` with the client build's [`Writes`] of `source`, the [`Module`] it shares,
/// a lookup of a binding by name, and the call facts.
fn questions<T>(
    source: &str,
    question: impl FnOnce(&Writes<'_, '_>, &Module, &dyn Fn(&str) -> SymbolId, &Calls) -> T,
) -> T {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("parses");
    let program = &module.program;
    let scoping = build_scoping(&module);
    let imports = Imports::find(program);
    let modes = Modes::find(program, &scoping, &imports, None);
    let calls = Calls::find(program, &scoping, &imports, Host::SOLID);
    let completion = Completion::of(
        program,
        &scoping,
        &calls,
        &imports,
        &solid_semantic::JsxFacts::default(),
        solid_semantic::effects::Attests::default(),
        &|group| solid_semantic::intrinsics::Intrinsics::find(program, &scoping).intact(group),
    );
    let context = Context::default();
    let reach = |span| modes.of(span).client;
    let ready = |symbol| imports.from_solid(symbol);
    let oracle = Oracle {
        scoping: &scoping,
        context: &context,
        reach: &reach,
        ready: &ready,
        foreign: &|_| false,
        sealed: &|| false,
        suspends: false,
        allow: None,
        contextual: false,
        flushing: false,
        loaded: false,
    };
    let ask = Ask {
        builds: Builds::Client,
        suspends: false,
    };
    let shapes = ComponentShapes::find_used(program, &calls);
    completion.vouch_renders(&|group| {
        solid_semantic::intrinsics::Intrinsics::find(program, &scoping).intact(group)
    });
    let found = Executes::find(&calls, &completion, &oracle, ask, &|node| {
        shapes.contains(node)
    });
    let executes = |span| found.of(&calls, &completion, &oracle, span) == Exec::Proven;
    let symbol = |name: &str| {
        scoping
            .symbol_ids()
            .find(|&symbol| scoping.symbol_name(symbol) == name)
            .unwrap_or_else(|| panic!("no `{name}`"))
    };
    let writes = Writes {
        program,
        scoping: &scoping,
        calls: &calls,
        completion: &completion,
        oracle: &oracle,
        ask,
        executes: &executes,
        native: &|_| true,
    };
    let module = writes.module();
    question(&writes, &module, &symbol, &calls)
}

/// Every question of `source` (each binding, each function), the shared answers against
/// [`Writes::unshared`]; how many answered yes.
fn every_question(source: &str) -> usize {
    questions(source, |writes, module, _, calls| {
        let mut yes = 0;
        for getter in writes.scoping.symbol_ids() {
            for owner in calls.ids() {
                let shared = (
                    writes.flips(module, getter, owner),
                    writes.flips_choice(module, getter, owner),
                );
                assert_eq!(
                    writes.unshared(getter, owner),
                    shared,
                    "`{}` in function {}:\n{source}",
                    writes.scoping.symbol_name(getter),
                    owner.index(),
                );
                yes += usize::from(shared.0.is_some());
            }
        }
        yes
    })
}

/// `App` declaring `open`, rendering `template` (`OPEN` is the decision, `{open() ? "yes" :
/// "no"}`), after `before` in its body.
fn app(before: &str, template: &str) -> String {
    let template = template.replace("OPEN", "{open() ? \"yes\" : \"no\"}");
    format!(
        "export function App(props) {{\nconst [open, setOpen] = createSignal(false);\n{before}\nreturn {template};\n}}"
    )
}

const BUTTON: &str = "<div><button onClick={() => setOpen(true)}>x</button>OPEN</div>";

/// Each case: a name, the module after [`IMPORTS`], the answer.
fn cases() -> Vec<(&'static str, String, char)> {
    let with = |template: &str| app("", template);
    vec![
        // Yes.
        ("a click listener", with(BUTTON), 'L'),
        (
            "a listener's block body",
            with("<div><button onClick={function () { setOpen(true); }}>x</button>OPEN</div>"),
            'L',
        ),
        (
            "an arrow component",
            app("", BUTTON).replace("export function App(props) {", "export const App = (props) => {"),
            'L',
        ),
        ("on the root", with("<button onPointerDown={() => setOpen(true)}>OPEN</button>"), 'L'),
        (
            "in a fragment",
            with("<><p>OPEN</p><button onClick={() => setOpen(true)}>x</button></>"),
            'L',
        ),
        (
            "numbers",
            app("", BUTTON)
                .replace("createSignal(false)", "createSignal(0)")
                .replace("setOpen(true)", "setOpen(1)"),
            'L',
        ),
        ("a dialog with open", with("<dialog open><button onClick={() => setOpen(true)}>x</button>OPEN</dialog>"), 'L'),
        ("setTimeout", app("setTimeout(() => setOpen(true));", "<p>OPEN</p>"), 'T'),
        ("setTimeout with 0", app("setTimeout(() => setOpen(true), 0);", "<p>OPEN</p>"), 'T'),
        (
            "queueMicrotask, a block body",
            app("queueMicrotask(() => { setOpen(true); });", "<p>OPEN</p>"),
            'T',
        ),
        // The signal and its writes.
        ("calibration: the value held", with(BUTTON).replace("setOpen(true)", "setOpen(false)"), '-'),
        ("the same truthiness", with(BUTTON).replace("setOpen(true)", "setOpen(0)"), '-'),
        ("an updater", with(BUTTON).replace("setOpen(true)", "setOpen(() => true)"), '-'),
        ("a non-literal", with(BUTTON).replace("setOpen(true)", "setOpen(!open())"), '-'),
        (
            "two literals",
            with("<div><button onClick={() => setOpen(true)}>x</button><i onClick={() => setOpen(1)}>y</i>OPEN</div>"),
            '-',
        ),
        (
            "options",
            with(BUTTON).replace("createSignal(false)", "createSignal(false, { equals: () => true })"),
            '-',
        ),
        ("a write before the read", app("setOpen(true); flush();", BUTTON), '-'),
        // A write in a branch no run of its `if` selects never runs (M17); one it selects does.
        ("a dead write in the body", app("if (false) setOpen(true);", BUTTON), 'L'),
        ("a dead write, `else`", app("if (!0) {} else setOpen(true);", BUTTON), 'L'),
        ("a live write in the body", app("if (true) setOpen(true);", BUTTON), '-'),
        ("a live write, `else`", app("if (0) {} else { setOpen(true); }", BUTTON), '-'),
        ("a write under a test not literal", app("if (props.x) setOpen(true);", BUTTON), '-'),
        // A write in a branch the run skips: the getter decides the `if`, and every read in the
        // run sees the first literal (M17); one in the branch it takes runs first.
        ("a write in a skipped branch", app("if (open()) setOpen(true);", BUTTON), 'L'),
        (
            "a write in a skipped `else`",
            app("if (!open()) {} else { setOpen(true); }", BUTTON),
            'L',
        ),
        ("a write in the branch taken", app("if (!open()) setOpen(true);", BUTTON), '-'),
        // A function nothing names never runs: its read is no other function's (M17).
        ("an accessor nothing names", app("const unused = () => open();", BUTTON), 'L'),
        (
            "a declaration nothing names",
            app("function unused() { setOpen(true); return open(); }", BUTTON),
            'L',
        ),
        (
            "an accessor passed on",
            app("const unused = () => open();\nprops.f(unused);", BUTTON),
            '-',
        ),
        (
            "a declaration read as a value",
            app("function unused() { return open(); }\nprops.f = unused;", BUTTON),
            '-',
        ),
        (
            "an accessor called later",
            app("const later = () => open();\nsetTimeout(() => later());", BUTTON),
            '-',
        ),
        (
            "netted back in a listener",
            with("<div><button onClick={() => { setOpen(true); setOpen(false); }}>x</button>OPEN</div>"),
            '-',
        ),
        ("the getter passed on", app("props.expose(open);", BUTTON), '-'),
        ("the getter read in a memo", app("const m = createMemo(() => open());", BUTTON), '-'),
        ("a local component", with(BUTTON).replace("export function", "function"), '-'),
        ("rendered by the module too", format!("{}\nexport const Other = () => <div><App /></div>;", with(BUTTON)), '-'),
        ("called by the module", format!("{}\nApp({{}});", with(BUTTON)), '-'),
        ("passed on by the module", format!("{}\nregister(App);", with(BUTTON)), '-'),
        ("a default export", with(BUTTON).replace("export function", "export default function"), 'L'),
        // Listeners that never fire, or not first.
        ("a key listener", with(BUTTON).replace("onClick", "onKeyDown"), '-'),
        ("an async listener", with(BUTTON).replace("() => setOpen", "async () => setOpen"), '-'),
        (
            "a call first",
            with("<div><button onClick={() => { props.onPress(); setOpen(true); }}>x</button>OPEN</div>"),
            '-',
        ),
        (
            "a write in a branch",
            with("<div><button onClick={(e) => { if (e.detail) setOpen(true); }}>x</button>OPEN</div>"),
            '-',
        ),
        ("an early return", app("if (props.x) return null;", BUTTON), '-'),
        ("after a throw", app("throw new Error();", BUTTON), '-'),
        ("a component in the template", with("<div><Foo /><button onClick={() => setOpen(true)}>x</button>OPEN</div>"), '-'),
        ("the template stored", app("const view = <b />;", BUTTON).replace("return <div>", "return view, <div>"), '-'),
        // Round 3: string handlers, any case, on the element or an ancestor.
        ("onclick string on the element", with(BUTTON).replace("<button ", "<button onclick=\"event.stopPropagation()\" "), '-'),
        ("ONCLICK string on an ancestor", with(BUTTON).replace("<div>", "<div ONCLICK=\"event.stopPropagation()\">"), '-'),
        ("onClick string on an ancestor", with(BUTTON).replace("<div>", "<div onClick=\"event.stopPropagation()\">"), '-'),
        // Round 3: a ref on a template ancestor, or a non-root element's ref writing first.
        (
            "an ancestor's ref stops the click",
            with(BUTTON).replace(
                "<div>",
                "<div ref={(el) => el.addEventListener(\"click\", (e) => e.stopPropagation(), true)}>",
            ),
            '-',
        ),
        (
            "a non-root element writes first, with flush",
            with("<div><button onMouseEnter={() => setOpen(true)} ref={(el) => { el.dispatchEvent(new MouseEvent(\"mouseenter\")); flush(); }}>x</button>OPEN</div>"),
            '-',
        ),
        ("a hidden ancestor", with(BUTTON).replace("<div>", "<div hidden>"), '-'),
        ("a spread", with(BUTTON).replace("<button ", "<button {...props} "), '-'),
        ("a directive", with(BUTTON).replace("<button ", "<button on:click={() => {}} "), '-'),
        // Bubbling and propagation.
        (
            "bubble-revert",
            with("<div onClick={() => setOpen(true)}><button onClick={() => setOpen(true)}>x</button>OPEN</div>"),
            '-',
        ),
        (
            "a descendant stops the click",
            with("<div><button onClick={() => setOpen(true)}><span onClick={(e) => e.stopPropagation()}>x</span></button>OPEN</div>"),
            '-',
        ),
        ("the listener twice", with(BUTTON).replace("<button ", "<button onClick={() => {}} "), '-'),
        // Elements a pointer never reaches, and tags that never render (an allowlist).
        ("disabled", with(BUTTON).replace("<button ", "<button disabled "), '-'),
        ("HIDDEN, upper-case", with(BUTTON).replace("<div>", "<div HIDDEN>"), '-'),
        ("TYPE=hidden, upper-case", with("<div><input TYPE=\"hidden\" onClick={() => setOpen(true)} />OPEN</div>"), '-'),
        ("a type written twice", with("<div><input type=\"text\" type=\"hidden\" onClick={() => setOpen(true)} />OPEN</div>"), '-'),
        ("an input", with("<div><input onClick={() => setOpen(true)} />OPEN</div>"), 'L'),
        ("an empty div", with("<div><div onClick={() => setOpen(true)} />OPEN</div>"), '-'),
        ("a div with text", with("<div><div onClick={() => setOpen(true)}>x</div>OPEN</div>"), 'L'),
        ("an overlay styled in place", with("<div><i style=\"position: fixed; inset: 0\" /><button onClick={() => setOpen(true)}>x</button>OPEN</div>"), '-'),
        ("a load listener writes too", with("<div><img onLoad={() => setOpen(true)} /><button onClick={() => setOpen(true)}>x</button>OPEN</div>"), '-'),
        ("a mutation listener writes too", with("<div onDOMSubtreeModified={() => setOpen(true)}><button onClick={() => setOpen(true)}>x</button>OPEN</div>"), '-'),
        ("a middle click", with(BUTTON).replace("onClick", "onAuxClick"), '-'),
        ("inert", with(BUTTON).replace("<div>", "<div inert>"), '-'),
        ("popover", with(BUTTON).replace("<div>", "<div popover>"), '-'),
        ("styled in place", with(BUTTON).replace("<div>", "<div style=\"display: none\">"), '-'),
        ("a closed dialog", with(BUTTON).replace("<div>", "<dialog>").replace("</div>", "</dialog>"), '-'),
        ("a hidden input", with("<div><input type=\"hidden\" onClick={() => setOpen(true)} />OPEN</div>"), '-'),
        ("an input of a dynamic type", with("<div><input type={props.t} onClick={() => setOpen(true)} />OPEN</div>"), '-'),
        ("template", with(BUTTON).replace("<div>", "<template>").replace("</div>", "</template>"), '-'),
        ("audio without controls", with("<div><audio onClick={() => setOpen(true)} />OPEN</div>"), '-'),
        ("svg rect", with("<div><svg><rect onClick={() => setOpen(true)} /></svg>OPEN</div>"), '-'),
        ("svg defs", with("<div><svg><defs><g onClick={() => setOpen(true)} /></defs></svg>OPEN</div>"), '-'),
        ("svg symbol", with("<div><svg><symbol onClick={() => setOpen(true)} /></svg>OPEN</div>"), '-'),
        ("svg clipPath", with("<div><svg><clipPath onClick={() => setOpen(true)} /></svg>OPEN</div>"), '-'),
        ("svg mask", with("<div><svg><mask onClick={() => setOpen(true)} /></svg>OPEN</div>"), '-'),
        ("svg marker", with("<div><svg><marker onClick={() => setOpen(true)} /></svg>OPEN</div>"), '-'),
        ("svg pattern", with("<div><svg><pattern onClick={() => setOpen(true)} /></svg>OPEN</div>"), '-'),
        ("svg linearGradient", with("<div><svg><linearGradient onClick={() => setOpen(true)} /></svg>OPEN</div>"), '-'),
        ("svg filter", with("<div><svg><filter onClick={() => setOpen(true)} /></svg>OPEN</div>"), '-'),
        ("datalist", with("<div><datalist onClick={() => setOpen(true)} />OPEN</div>"), '-'),
        ("area", with("<div><area onClick={() => setOpen(true)} />OPEN</div>"), '-'),
        ("param", with("<div><object><param onClick={() => setOpen(true)} /></object>OPEN</div>"), '-'),
        ("rp", with("<div><ruby><rp onClick={() => setOpen(true)} /></ruby>OPEN</div>"), '-'),
        ("noembed", with("<div><noembed><span onClick={() => setOpen(true)} /></noembed>OPEN</div>"), '-'),
        ("noframes", with("<div><noframes><span onClick={() => setOpen(true)} /></noframes>OPEN</div>"), '-'),
        ("a closed details", with("<div><details><button onClick={() => setOpen(true)}>x</button></details>OPEN</div>"), '-'),
        // Timers that never fire, or not the host's.
        ("setTimeout replaced", format!("globalThis.setTimeout = () => 0;\n{}", app("setTimeout(() => setOpen(true));", "<p>OPEN</p>")), '-'),
        ("setTimeout shadowed", format!("const setTimeout = (f) => 0;\n{}", app("setTimeout(() => setOpen(true));", "<p>OPEN</p>")), '-'),
        ("window.setTimeout", app("window.setTimeout(() => setOpen(true));", "<p>OPEN</p>"), '-'),
        ("a callback that throws first", app("setTimeout(() => { missing(); setOpen(true); });", "<p>OPEN</p>"), '-'),
        ("a registration in a branch", app("if (props.x) setTimeout(() => setOpen(true));", "<p>OPEN</p>"), '-'),
        ("a registration after a call", app("props.go(); setTimeout(() => setOpen(true));", "<p>OPEN</p>"), '-'),
        ("a cleared handle", app("const h = setTimeout(() => setOpen(true)); clearTimeout(h);", "<p>OPEN</p>"), '-'),
        ("a by-name callback", app("const go = () => setOpen(true); setTimeout(go);", "<p>OPEN</p>"), '-'),
        ("an async callback", app("setTimeout(async () => setOpen(true));", "<p>OPEN</p>"), '-'),
        ("a delay that converts", app("setTimeout(() => setOpen(true), props.ms);", "<p>OPEN</p>"), '-'),
        ("a write in the callback's branch", app("setTimeout(() => { if (props.x) setOpen(true); });", "<p>OPEN</p>"), '-'),
        ("a timer in a component whose template runs code", app("setTimeout(() => setOpen(true));", "<p>{props.label}OPEN</p>"), '-'),
        ("a timer in a component that throws later", app("setTimeout(() => setOpen(true)); props.go();", "<p>OPEN</p>"), '-'),
        ("a delay of 10 s", app("setTimeout(() => setOpen(true), 10000);", "<p>OPEN</p>"), 'T'),
        ("a delay past 10 s", app("setTimeout(() => setOpen(true), 10001);", "<p>OPEN</p>"), '-'),
        ("the longest delay (24.8 days)", app("setTimeout(() => setOpen(true), 2147483647);", "<p>OPEN</p>"), '-'),
        ("addEventListener anywhere", format!("export const stop = (el) => el.addEventListener(\"click\", (e) => e.stopPropagation(), true);\n{}", with(BUTTON)), '-'),
        ("document anywhere", format!("export const f = () => document.body;\n{}", with(BUTTON)), '-'),
        ("a global addEventListener", format!("addEventListener(\"click\", (e) => e.stopPropagation(), true);\n{}", with(BUTTON)), '-'),
        ("a global onclick", format!("onclick = (e) => e.stopPropagation();\n{}", with(BUTTON)), '-'),
        ("an onclick property", format!("export const f = (el) => {{ el.onclick = null; }};\n{}", with(BUTTON)), '-'),
        ("a computed member written", format!("const g = props => props;\n{}", app("g(props)[props.k] = 1; setTimeout(() => setOpen(true));", "<p>OPEN</p>")), '-'),
    ]
    .into_iter()
    .chain(review())
    .collect()
}

const SPAN: &str = "<div><span onClick={() => setOpen(true)}>x</span>OPEN</div>";

/// Round 1's review (`opus-f2`): another listener of the template stops the write's (R1–R6),
/// content a browser never draws (C1, `meter`, `progress`, and the rest of the tags audited),
/// each with its live twin; the premises, which answer yes by the owner's rulings; and the
/// round-2 self-review's attempts.
fn review() -> Vec<(&'static str, String, char)> {
    let with = |template: &str| app("", template);
    vec![
        ("control: a span", with(SPAN), 'L'),
        // Another listener anywhere in the template: the write's must be alone.
        (
            "R1 an ancestor's pointerdown removes the target",
            with(
                "<div onPointerDown={(e) => e.target.remove()}><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "R2 the element's own pointerdown removes it",
            with(
                "<div><span onPointerDown={(e) => e.currentTarget.remove()} onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "R3 an ancestor's pointerdown hides the target",
            with(
                "<div onPointerDown={(e) => { e.target.hidden = true; }}><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "R4 a canceled pointerdown, the write on mousedown",
            with(
                "<div onPointerDown={(e) => e.preventDefault()}><span onMouseDown={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "R4 twin: mousedown alone",
            with("<div><span onMouseDown={() => setOpen(true)}>x</span>OPEN</div>"),
            'L',
        ),
        (
            "R5 an ancestor's mousedown disables the button",
            with(
                "<div onMouseDown={(e) => { e.target.disabled = true; }}><button onClick={() => setOpen(true)}>x</button>OPEN</div>",
            ),
            '-',
        ),
        (
            "R6 a sibling img's error removes the parent",
            with(
                "<div><img src=\"data:,\" onError={(e) => e.currentTarget.parentNode.remove()} /><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "R6 twin: the img without its listener",
            with(
                "<div><img src=\"data:,\" /><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            'L',
        ),
        (
            "a sibling img's error hides the listener",
            with(
                "<div><img src=\"data:,\" onError={(e) => { e.currentTarget.nextSibling.hidden = true; }} /><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "a listener in a branch's JSX",
            with(
                "<div><span onClick={() => setOpen(true)}>x</span>{open() ? <b onFocus={() => {}}>y</b> : null}</div>",
            ),
            '-',
        ),
        // Content a browser never draws: a leaf's listener counts, nothing inside it.
        (
            "C1 canvas fallback",
            with("<div><canvas><span onClick={() => setOpen(true)}>x</span></canvas>OPEN</div>"),
            '-',
        ),
        (
            "C1 twin: the span after the canvas",
            with("<div><canvas></canvas><span onClick={() => setOpen(true)}>x</span>OPEN</div>"),
            'L',
        ),
        (
            "a canvas's own listener",
            with("<div><canvas onClick={() => setOpen(true)} />OPEN</div>"),
            'L',
        ),
        (
            "meter content",
            with("<div><meter><span onClick={() => setOpen(true)}>x</span></meter>OPEN</div>"),
            '-',
        ),
        (
            "progress content",
            with(
                "<div><progress><span onClick={() => setOpen(true)}>x</span></progress>OPEN</div>",
            ),
            '-',
        ),
        (
            "object fallback",
            with("<div><object><span onClick={() => setOpen(true)}>x</span></object>OPEN</div>"),
            '-',
        ),
        (
            "video fallback",
            with("<div><video><span onClick={() => setOpen(true)}>x</span></video>OPEN</div>"),
            '-',
        ),
        (
            "audio fallback",
            with(
                "<div><audio controls><span onClick={() => setOpen(true)}>x</span></audio>OPEN</div>",
            ),
            '-',
        ),
        (
            "iframe content",
            with("<div><iframe><span onClick={() => setOpen(true)}>x</span></iframe>OPEN</div>"),
            '-',
        ),
        (
            "noscript",
            with(
                "<div><noscript><span onClick={() => setOpen(true)}>x</span></noscript>OPEN</div>",
            ),
            '-',
        ),
        (
            "select and option",
            with(
                "<div><select><option onClick={() => setOpen(true)}>x</option></select>OPEN</div>",
            ),
            '-',
        ),
        (
            "optgroup",
            with(
                "<div><select><optgroup><option onClick={() => setOpen(true)}>x</option></optgroup></select>OPEN</div>",
            ),
            '-',
        ),
        (
            "datalist content",
            with(
                "<div><datalist><option onClick={() => setOpen(true)}>x</option></datalist>OPEN</div>",
            ),
            '-',
        ),
        (
            "picture and source",
            with("<div><picture><source onClick={() => setOpen(true)} /></picture>OPEN</div>"),
            '-',
        ),
        (
            "a slot",
            with("<div><slot><span onClick={() => setOpen(true)}>x</span></slot>OPEN</div>"),
            '-',
        ),
        // Drawn text only where a browser draws it.
        (
            "text only in an audio's fallback",
            with("<div><span onClick={() => setOpen(true)}><audio>x</audio></span>OPEN</div>"),
            '-',
        ),
        (
            "text only in a hidden child",
            with("<div><span onClick={() => setOpen(true)}><b hidden>x</b></span>OPEN</div>"),
            '-',
        ),
        (
            "text only in a template",
            with(
                "<div><span onClick={() => setOpen(true)}><template>x</template></span>OPEN</div>",
            ),
            '-',
        ),
        (
            "text in a drawn child",
            with("<div><span onClick={() => setOpen(true)}><b>x</b></span>OPEN</div>"),
            'L',
        ),
        // Inputs: a positive list of types.
        (
            "an image input",
            with("<div><input type=\"image\" onClick={() => setOpen(true)} />OPEN</div>"),
            '-',
        ),
        (
            "a text input",
            with("<div><input type=\"text\" onClick={() => setOpen(true)} />OPEN</div>"),
            'L',
        ),
        // Premises (owner's rulings): an unseen caller, the module importing itself.
        (
            // Once a premise (only an importer calls it); the module's own code, under F4.
            "a prototype write only an importer calls",
            format!(
                "export const kill = () => {{ HTMLElement.prototype.disabled = true; }};\n{}",
                with("<div><span onClick={() => setOpen(true)}>x</span>OPEN</div>")
            ),
            '-',
        ),
        (
            "premise: the module imports itself",
            format!(
                "import {{ App as Self }} from \"./probe\";\n{}\nexport const Parent = () => <div><Self /></div>;",
                with(SPAN)
            ),
            'L',
        ),
        // Self-review, round 2.
        (
            "the listener removes its element, then writes",
            with(
                "<div><span onClick={(e) => { e.currentTarget.remove(); setOpen(true); }}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "a ref removes the element",
            with(
                "<div><span ref={(el) => el.remove()} onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "an onSettled write",
            app("onSettled(() => setOpen(true));", "<p>OPEN</p>"),
            '-',
        ),
        (
            "an onSettled callback, the listener's write",
            app("onSettled(() => props.hide());", SPAN),
            '-',
        ),
        (
            "a style element in the template",
            with(
                "<div><style>{\"#t { pointer-events: none }\"}</style><span id=\"t\" onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "a style element elsewhere in the module",
            format!(
                "export const Sheet = () => <style>{{\"#t {{ display: none }}\"}}</style>;\n{}",
                with("<div><span id=\"t\" onClick={() => setOpen(true)}>x</span>OPEN</div>")
            ),
            '-',
        ),
        (
            "an open dialog before the listener",
            with(
                "<div><dialog open>cover</dialog><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "a dialog in a branch",
            with(
                "<div><span onClick={() => setOpen(true)}>x</span>{open() ? <dialog open>y</dialog> : null}</div>",
            ),
            '-',
        ),
        (
            "the listener's own open dialog",
            with("<dialog open onClick={() => setOpen(true)}>x OPEN</dialog>"),
            'L',
        ),
        (
            "a popover a button shows",
            with(
                "<div><button popovertarget=\"p\">show</button><div popover id=\"p\">cover</div><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "a command closes the listener's dialog",
            with(
                "<dialog open id=\"d\"><button commandfor=\"d\" command=\"close\">close</button><span onClick={() => setOpen(true)}>x</span>OPEN</dialog>",
            ),
            '-',
        ),
        (
            "contenteditable on an ancestor",
            with("<div contenteditable><span onClick={() => setOpen(true)}>x</span>OPEN</div>"),
            '-',
        ),
        (
            "contenteditable on the element",
            with(
                "<div><span contentEditable=\"true\" onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "a zero-sized canvas",
            with(
                "<div><canvas width=\"0\" height=\"0\" onClick={() => setOpen(true)} />OPEN</div>",
            ),
            '-',
        ),
        (
            "a link elsewhere",
            with(
                "<div><a href=\"javascript:void 0\">go</a><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            '-',
        ),
        (
            "aria and data attributes",
            with(
                "<div data-x=\"1\"><span aria-label=\"go\" class=\"a\" onClick={() => setOpen(true)}>x</span>OPEN</div>",
            ),
            'L',
        ),
        (
            "a timer beside another listener",
            app(
                "setTimeout(() => setOpen(true));",
                "<p onError={() => {}}>OPEN</p>",
            ),
            'T',
        ),
    ]
}

#[test]
fn each_shape_answers_as_declared() {
    let mut failures = Vec::new();
    let mut yes = 0;
    for (name, module, declared) in cases() {
        let found = answer(&module);
        yes += usize::from(found != '-');
        if found != declared {
            failures.push(format!("{name}: {found}, declared {declared}\n{module}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    assert!(yes >= 10, "{yes} yes answers");
}

/// The calibration pair: one token apart, one flips and one does not.
#[test]
fn calibration_twins() {
    let flips = app("", BUTTON);
    let holds = flips.replace("setOpen(true)", "setOpen(false)");
    assert_eq!((answer(&flips), answer(&holds)), ('L', '-'));
    let enabled = app("", BUTTON);
    let disabled = enabled.replace("<button ", "<button disabled ");
    assert_eq!((answer(&enabled), answer(&disabled)), ('L', '-'));
    let alone = app("", SPAN);
    let beside = alone.replace("<span ", "<span onPointerDown={() => {}} ");
    assert_eq!((answer(&alone), answer(&beside)), ('L', '-'));
    let after = app(
        "",
        "<div><canvas></canvas><span onClick={() => setOpen(true)}>x</span>OPEN</div>",
    );
    let inside = app(
        "",
        "<div><canvas><span onClick={() => setOpen(true)}>x</span></canvas>OPEN</div>",
    );
    assert_eq!((answer(&after), answer(&inside)), ('L', '-'));
}

#[test]
fn only_a_direct_read_decides() {
    let decided = |test: &str| {
        let source = format!("const [open] = [() => true];\n({test});");
        let allocator = Allocator::default();
        let document = Document::new(&source, "probe.tsx");
        let module = solid_syntax::parse(&allocator, &document).expect("parses");
        let scoping = build_scoping(&module);
        let Some(Statement::ExpressionStatement(statement)) = module.program.body.get(1) else {
            panic!("an expression");
        };
        decides(&statement.expression, &scoping)
            .map(|symbol| scoping.symbol_name(symbol).to_owned())
    };
    assert_eq!(decided("open()").as_deref(), Some("open"));
    assert_eq!(decided("!open()").as_deref(), Some("open"));
    assert_eq!(decided("!!open()"), None);
    assert_eq!(decided("open() === true"), None);
    assert_eq!(decided("open?.()"), None);
    assert_eq!(decided("open(1)"), None);
}

#[test]
fn branches_differ_by_the_parsed_tree() {
    assert!(branches_differ(
        Html::html("div"),
        "<i>yes</i>",
        "<b>no</b>"
    ));
    assert!(!branches_differ(Html::html("div"), "<b>x</b>", "<b>x</b>"));
    // The parser drops what both leave alike: not a difference.
    assert!(!branches_differ(Html::html("div"), "<p>a</p>", "<p>a"));
}

/// F2-c: the markup of an all-static element (`writes::static_markup`), the text trimmed as the
/// compiler trims it; `None` wherever a part is not static or not written as is.
#[test]
fn static_markup_renders_only_static_trees() {
    let markup = |jsx: &str| {
        let source = format!("({jsx});");
        let allocator = Allocator::default();
        let document = Document::new(&source, "probe.tsx");
        let module = solid_syntax::parse(&allocator, &document).expect("parses");
        let Some(Statement::ExpressionStatement(statement)) = module.program.body.first() else {
            panic!("an expression");
        };
        let oxc_ast::ast::Expression::JSXElement(element) =
            statement.expression.get_inner_expression()
        else {
            panic!("an element");
        };
        static_markup(element, &|tag| tag != "u")
    };
    let rows: [(&str, Option<&str>); 35] = [
        // A class as its set of tokens; text trimmed at its edges.
        ("<b class=\"y x x\">no</b>", Some("<b class=\"x y\">no</b>")),
        ("<b>no </b>", Some("<b>no</b>")),
        // White space the compiler or the page may not keep: declined.
        ("<b class=\"x  y\">no</b>", None),
        ("<b class=\"x\u{a0}y\">no</b>", None),
        ("<b class=\"x y \">no</b>", None),
        ("<b class=\" x\">no</b>", None),
        ("<b class=\"x\ty\">no</b>", None),
        ("<b title=\"a \">no</b>", None),
        ("<b class=\"\">no</b>", None),
        ("<b>no</b>", Some("<b>no</b>")),
        (
            "<b id=\"t\" onClick={() => go()}>no</b>",
            Some("<b id=\"t\">no</b>"),
        ),
        ("<b onClick={function () {}}>no</b>", Some("<b>no</b>")),
        (
            "<p class=\"a b\" data-x=\"1\" aria-label=\"y\"><i>x</i> y</p>",
            Some("<p class=\"a b\" data-x=\"1\" aria-label=\"y\"><i>x</i>y</p>"),
        ),
        ("<b>\n  no\n  more\n</b>", Some("<b>no more</b>")),
        ("<b>a   b</b>", Some("<b>a b</b>")),
        ("<b>no{/* c */}</b>", Some("<b>no</b>")),
        (
            "<div><br /><img alt=\"x\" /></div>",
            Some("<div><br><img alt=\"x\"></div>"),
        ),
        // Not static, or not written as is.
        ("<b>{'no'}</b>", None),
        ("<b>{no}</b>", None),
        ("<b title={t}>no</b>", None),
        ("<b onClick={go}>no</b>", None),
        ("<b onClick=\"go()\">no</b>", None),
        ("<b {...p}>no</b>", None),
        ("<b><>x</></b>", None),
        ("<b><Kid /></b>", None),
        ("<b use:x>no</b>", None),
        ("<b title>no</b>", None),
        ("<b tabindex=\"0\">no</b>", None),
        ("<b class=\"a\" class=\"b\">no</b>", None),
        ("<b>a &amp; b</b>", None),
        ("<b title=\"a\\nb\">no</b>", None),
        ("<b> </b>", None),
        ("<br>x</br>", None),
        ("<textarea>x</textarea>", None),
        ("<b><u>x</u></b>", None),
    ];
    for (jsx, expected) in rows {
        assert_eq!(markup(jsx).as_deref(), expected, "{jsx}");
    }
    // Two `return`s of one tag compared by their whole markup.
    let (a, b) = (
        markup("<b id=\"t\" onClick={() => go()}>no</b>").expect("static"),
        markup("<b>yes</b>").expect("static"),
    );
    assert!(branches_differ(Html::html("div"), &a, &b));
    let (a, b) = (
        markup("<b onClick={() => go()}>no</b>").expect("static"),
        markup("<b>\n  no\n</b>").expect("static"),
    );
    assert!(!branches_differ(Html::html("div"), &a, &b));
}

/// `App` declaring `open` and, where `body` calls it, its derived accessor `on` (C7 knows no
/// accessor nothing calls), then `body` (its `return`s).
fn early(body: &str) -> String {
    let on = if body.contains("on()") {
        "const on = () => open();\n"
    } else {
        ""
    };
    format!(
        "export function App(props) {{\nconst [open, setOpen] = createSignal(false);\n{on}{body}\n}}"
    )
}

/// The template [`BUTTON`] returns, as the first run takes it.
const TAKEN: &str = "return <div><button onClick={() => setOpen(true)}>x</button></div>;";

/// A row of [`the_consumer_rows`]: its name, the module, `flips`' answer, `flips_choice`'s,
/// and the twin one token apart that answers `None`.
type Row = (
    &'static str,
    String,
    char,
    Option<(char, String, String)>,
    Option<String>,
);

/// The consumers' probe table (`facts/c7-consumers`, a7f2d6cc): each row's answer, before
/// this fact's extension and after, for `flips` and `flips_choice`, and for each yes a twin one
/// token apart that answers `None`.
#[test]
fn the_consumer_rows() {
    let choice_of = |taken: &str, other: &str| Some(('L', taken.to_owned(), other.to_owned()));
    // (row, module, flips, flips_choice, the twin)
    let rows: Vec<Row> = vec![
        (
            "BUTTON as is",
            app("", BUTTON),
            'L',
            None,
            Some(app("", BUTTON).replace("setOpen(true)", "setOpen(false)")),
        ),
        (
            "`const f = () => 1;` before the return",
            app("const f = () => 1;", BUTTON),
            'L',
            None,
            Some(app("const f = () => open;", BUTTON)),
        ),
        (
            "`const on = () => open();`, the template reads `on()`",
            app(
                "const on = () => open();",
                "<div><button onClick={() => setOpen(true)}>x</button>{on() ? \"yes\" : \"no\"}</div>",
            ),
            'L',
            None,
            Some(app(
                "let on = () => open();",
                "<div><button onClick={() => setOpen(true)}>x</button>{on() ? \"yes\" : \"no\"}</div>",
            )),
        ),
        (
            "`if (open()) return <p/>;` before the template",
            early(&format!("if (open()) return <p>a</p>;\n{TAKEN}")),
            'L',
            choice_of(TAKEN, "return <p>a</p>;"),
            Some(early(&format!("if (open(1)) return <p>a</p>;\n{TAKEN}"))),
        ),
        (
            "`if (props.x) return <p/>;` before the template",
            app("if (props.x) return <p>a</p>;", BUTTON),
            '-',
            None,
            None,
        ),
        (
            "`const x = open();` before the template",
            app("const x = open();", BUTTON),
            'L',
            None,
            Some(app("const x = open(1);", BUTTON)),
        ),
        (
            "`if (props.x) { const y = 1; }` before the template",
            app("if (props.x) { const y = 1; }", BUTTON),
            'L',
            None,
            Some(app("if (props?.x) { const y = 1; }", BUTTON)),
        ),
        // The derived accessor in the early return's test, and the first run's return first.
        (
            "`if (on()) return <p/>;` before the template",
            early(&format!("if (on()) return <p>a</p>;\n{TAKEN}")),
            'L',
            choice_of(TAKEN, "return <p>a</p>;"),
            Some(
                early(&format!("if (on()) return <p>a</p>;\n{TAKEN}"))
                    .replace("const on", "let on"),
            ),
        ),
        (
            "`if (!open()) return` the template, then `<p/>`",
            early(&format!("if (!open()) {TAKEN}\nreturn <p>a</p>;")),
            'L',
            choice_of(TAKEN, "return <p>a</p>;"),
            Some(
                early(&format!("if (!open()) {TAKEN}\nreturn <p>a</p>;"))
                    .replace("setOpen(true)", "setOpen(0)"),
            ),
        ),
        (
            "`if (open()) … else …`, both returns",
            early(&format!("if (open()) return <p>a</p>;\nelse {TAKEN}")),
            'L',
            choice_of(TAKEN, "return <p>a</p>;"),
            Some(
                early(&format!("if (open()) return <p>a</p>;\nelse {TAKEN}"))
                    .replace("<button ", "<button disabled "),
            ),
        ),
        (
            "a timer, the early return first",
            early(
                "if (open()) return <p>a</p>;\nsetTimeout(() => setOpen(true));\nreturn <p>b</p>;",
            ),
            'T',
            Some((
                'T',
                "return <p>b</p>;".to_owned(),
                "return <p>a</p>;".to_owned(),
            )),
            Some(early(
                "if (open()) return <p>a</p>;\nsetTimeout(() => setOpen(true), 10001);\nreturn <p>b</p>;",
            )),
        ),
    ];
    let mut failures = Vec::new();
    for (row, module, flips, chosen, twin) in rows {
        let (found, found_choice) = ask(&module);
        if found != flips || found_choice != chosen {
            failures.push(format!(
                "{row}: {found} {found_choice:?}, declared {flips} {chosen:?}\n{module}"
            ));
        }
        if let Some(twin) = twin {
            let (found, found_choice) = ask(&twin);
            if found != '-' || found_choice.is_some() {
                failures.push(format!("{row}, twin: {found} {found_choice:?}\n{twin}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The adversarial self-review's attempts at a `Some` where the runtime does not flip after
/// the read, or where the early return is not the one the first run takes; and the round-3
/// findings of `rules::client_flip` (parked, a7f2d6cc), ported to the early return and the
/// derived accessor: each answers `None` for `flips_choice` (`flips` too where declared).
#[test]
fn choices_the_review_tried() {
    let ret = |before: &str| early(&format!("{before}\n{TAKEN}"));
    let template =
        |template: &str| early(&format!("if (on()) return <p>a</p>;\nreturn {template};"));
    // (attempt, module, flips, whether flips_choice answers)
    let cases: Vec<(&str, String, char, bool)> = vec![
        // Sound yeses.
        (
            "the accessor used twice",
            template(
                "<div><button onClick={() => setOpen(true)}>x</button>{on() ? \"y\" : \"n\"}</div>",
            ),
            'L',
            true,
        ),
        (
            "`!on()` takes the template",
            early(&format!("if (!on()) {TAKEN}\nreturn <p>a</p>;")),
            'L',
            true,
        ),
        (
            "an else that falls through",
            ret("if (open()) return <p>a</p>; else { const y = 1; }"),
            'L',
            true,
        ),
        (
            "nested ifs the getter decides",
            ret("if (!open()) { if (open()) return <p>a</p>; }"),
            'L',
            false,
        ),
        (
            "`on() === true` with no return",
            ret("if (on() === true) { const y = 1; }"),
            'L',
            false,
        ),
        // The accessor.
        (
            "the accessor passed as a prop",
            ret("props.expose(on); if (on()) return <p>a</p>;"),
            '-',
            false,
        ),
        (
            "the accessor called in a handler",
            template("<div><button onClick={() => { on(); setOpen(true); }}>x</button></div>"),
            '-',
            false,
        ),
        (
            "the accessor called in a timer",
            ret("setTimeout(() => on()); if (on()) return <p>a</p>;"),
            '-',
            false,
        ),
        (
            "the accessor as a listener",
            template("<div><button onClick={on}>x</button></div>"),
            '-',
            false,
        ),
        (
            "`on` reassigned",
            ret("if (on()) return <p>a</p>;").replace(
                "const on = () => open();",
                "let on = () => open(); on = () => true;",
            ),
            '-',
            false,
        ),
        (
            "the accessor called before its declaration",
            early(&format!(
                "if (on2()) return <p>a</p>;\nconst on2 = () => open();\n{TAKEN}"
            )),
            '-',
            false,
        ),
        (
            "a hoisted function reads the getter",
            early(&format!(
                "function on2() {{ return open(); }}\nif (on2()) return <p>a</p>;\n{TAKEN}"
            )),
            '-',
            false,
        ),
        (
            "an accessor of a comparison",
            early(&format!(
                "const big = () => open() || props.x;\nif (big()) return <p>a</p>;\n{TAKEN}"
            )),
            '-',
            false,
        ),
        (
            "an accessor in a block",
            early(&format!(
                "{{ const in2 = () => open(); if (in2()) return <p>a</p>; }}\n{TAKEN}"
            )),
            '-',
            false,
        ),
        // Tests the getter does not decide.
        (
            "`&&`",
            ret("if (open() && props.x) return <p>a</p>;"),
            '-',
            false,
        ),
        (
            "`||`",
            ret("if (open() || props.x) return <p>a</p>;"),
            '-',
            false,
        ),
        (
            "`on() === true`",
            ret("if (on() === true) return <p>a</p>;"),
            '-',
            false,
        ),
        // F2-b: `!` converts and runs no code, however many.
        (
            "`!!open()`",
            ret("if (!!open()) return <p>a</p>;"),
            'L',
            true,
        ),
        (
            "twin: `!!open(1)`",
            ret("if (!!open(1)) return <p>a</p>;"),
            '-',
            false,
        ),
        (
            "`!!!on()`, the accessor `!!`",
            ret("if (!!!on()) return <p>a</p>;")
                .replace("() => open()", "() => !!open()")
                .replace("createSignal(false)", "createSignal(true)")
                .replace("setOpen(true)", "setOpen(false)"),
            'L',
            true,
        ),
        (
            "a snapshot",
            ret("const x = open(); if (x) return <p>a</p>;"),
            '-',
            false,
        ),
        (
            "`switch`",
            ret("switch (open()) { case true: return <p>a</p>; }"),
            '-',
            false,
        ),
        (
            "a nested return a prop decides",
            ret("if (!open()) { if (props.x) return <p>a</p>; }"),
            '-',
            false,
        ),
        (
            "an `else if` a prop decides",
            ret("if (open()) return <p>a</p>; else if (props.x) return <p>b</p>;"),
            '-',
            false,
        ),
        (
            "a throw on the first run's way",
            ret("if (!open()) throw new Error();"),
            '-',
            false,
        ),
        (
            "a `try`",
            ret("try { if (open()) return <p>a</p>; } finally {}"),
            '-',
            false,
        ),
        (
            "a labeled block",
            ret("out: { if (open()) break out; }"),
            '-',
            false,
        ),
        ("a loop", ret("while (open()) return <p>a</p>;"), '-', false),
        (
            "another signal's test",
            ret("const [other] = createSignal(true); if (other()) return <p>a</p>;"),
            '-',
            false,
        ),
        // The signal and its writes.
        (
            "the same truthiness",
            ret("if (open()) return <p>a</p>;").replace("setOpen(true)", "setOpen(0)"),
            '-',
            false,
        ),
        (
            "the write in the early return's listener",
            early(
                "if (open()) return <div><button onClick={() => setOpen(true)}>x</button></div>;\nreturn <p>a</p>;",
            ),
            '-',
            false,
        ),
        (
            "a write in the run",
            ret("setOpen(true); if (open()) return <p>a</p>;"),
            '-',
            false,
        ),
        (
            "a write before the test, flushed",
            ret("setOpen(true); flush(); if (open()) return <p>a</p>;"),
            '-',
            false,
        ),
        // Props.
        (
            "a merged props object",
            ret("const p = merge(props, { get x() { throw 1; } }); if (p.x) return <p>a</p>;"),
            '-',
            false,
        ),
        (
            "a merged props object, read without return",
            ret("const p = merge(props, { get x() { throw 1; } }); if (p.x) { const y = 1; }"),
            '-',
            false,
        ),
        (
            "props given a default",
            ret("if (props.x) { const y = 1; }")
                .replace("App(props)", "App(props = merge({}, {}))"),
            '-',
            false,
        ),
        (
            "props written",
            ret("props = merge(props); if (props.x) { const y = 1; }"),
            '-',
            false,
        ),
        (
            "a props member written",
            ret("props.x = 1; if (props.x) { const y = 1; }"),
            '-',
            false,
        ),
        (
            "a nested props member",
            ret("if (props.x.y) { const y = 1; }"),
            '-',
            false,
        ),
        (
            "a props method",
            ret("if (props.x()) { const y = 1; }"),
            '-',
            false,
        ),
        // Round 3 (`client_flip.rs`), on the early return.
        (
            "R3 onclick string on the element",
            early(&format!(
                "if (on()) return <p>a</p>;\n{}",
                TAKEN.replace("<button ", "<button onclick=\"event.stopPropagation()\" ")
            )),
            '-',
            false,
        ),
        (
            "R3 ONCLICK string on an ancestor",
            early(&format!(
                "if (on()) return <p>a</p>;\n{}",
                TAKEN.replace("<div>", "<div ONCLICK=\"event.stopPropagation()\">")
            )),
            '-',
            false,
        ),
        (
            "R3 audio without controls",
            template("<div><audio onClick={() => setOpen(true)} /></div>"),
            '-',
            false,
        ),
        (
            "R3 svg defs",
            template("<div><svg><defs><g onClick={() => setOpen(true)} /></defs></svg></div>"),
            '-',
            false,
        ),
        (
            "R3 datalist",
            template("<div><datalist onClick={() => setOpen(true)} /></div>"),
            '-',
            false,
        ),
        (
            "R3 area",
            template("<div><area onClick={() => setOpen(true)} /></div>"),
            '-',
            false,
        ),
        (
            "R3 a non-root element writes first, with flush",
            template(
                "<div><button onMouseEnter={() => setOpen(true)} ref={(el) => { el.dispatchEvent(new MouseEvent(\"mouseenter\")); flush(); }}>x</button></div>",
            ),
            '-',
            false,
        ),
        (
            "R3 an ancestor's ref stops the click",
            template(
                "<div ref={(el) => el.addEventListener(\"click\", (e) => e.stopPropagation(), true)}><button onClick={() => setOpen(true)}>x</button></div>",
            ),
            '-',
            false,
        ),
        (
            "R3 a hidden ancestor of the class element",
            template(
                "<div hidden><button onClick={() => setOpen(true)}>x</button><p class={on() ? \"a\" : \"b\"}>t</p></div>",
            ),
            '-',
            false,
        ),
        (
            "R3 twin: the class element shown",
            template(
                "<div><button onClick={() => setOpen(true)}>x</button><p class={on() ? \"a\" : \"b\"}>t</p></div>",
            ),
            'L',
            true,
        ),
    ];
    let mut failures = Vec::new();
    for (attempt, module, flips, chooses) in cases {
        let (found, found_choice) = ask(&module);
        if found != flips || found_choice.is_some() != chooses {
            failures.push(format!(
                "{attempt}: {found} {found_choice:?}, declared {flips} {chooses}\n{module}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The Sol review of the extension (`sol-f2-extension.md`): each repro answers `None` for both
/// questions, beside a live twin that still answers.
#[test]
fn the_review_repros() {
    let control = early(
        "if (on()) return <p>early</p>;\nreturn <main><button onClick={() => setOpen(true)}>go</button><p>{on() ? \"yes\" : \"no\"}</p></main>;",
    );
    let with_before =
        |before: &str| control.replacen("const on", &format!("{before}\nconst on"), 1);
    let cases: Vec<(&str, String, char, bool)> = vec![
        ("control", control.clone(), 'L', true),
        // 1. A first-flush effect stops the write, through a Solid hook or the DOM.
        (
            "an effect installs a write hook",
            format!(
                "import {{ setWriteHook }} from \"solid-js\";\n{}",
                with_before(
                    "createEffect(() => 0, () => setWriteHook(() => { throw Error(\"write stopped\"); }));"
                )
            ),
            '-',
            false,
        ),
        (
            "an effect removes the named button",
            with_before("createEffect(() => 0, () => flipTarget.remove());")
                .replace("<button ", "<button id=\"flipTarget\" "),
            '-',
            false,
        ),
        (
            "twin: a pure effect",
            with_before("createEffect(() => 0, () => {});"),
            'L',
            true,
        ),
        (
            "an onSettled callback",
            with_before("onSettled(() => { props.hide(); });"),
            '-',
            false,
        ),
        (
            "a memo's compute",
            with_before("const m = createMemo(() => props.run());"),
            '-',
            false,
        ),
        (
            "an effect given a function by name",
            with_before("const f = () => {}; createEffect(() => 0, f);"),
            '-',
            false,
        ),
        // 2. The module installs a read hook.
        (
            "an exported read-hook installer",
            format!(
                "import {{ setReadWatch }} from \"solid-js\";\nexport function installReadHook() {{ setReadWatch(() => {{ throw Error(\"read stopped\"); }}); }}\n{control}"
            ),
            '-',
            false,
        ),
        (
            "a namespace import of Solid",
            format!("import * as S from \"solid-js\";\n{control}"),
            '-',
            false,
        ),
        (
            "a dynamic import",
            format!("export const load = () => import(\"solid-js\");\n{control}"),
            '-',
            false,
        ),
        // Module code reaching an element by its name, or through another template's ref.
        (
            "an exported helper removes the named button",
            format!("export const kill = () => flipTarget.remove();\n{control}"),
            '-',
            false,
        ),
        (
            "another template's ref",
            format!(
                "export const Other = () => <i ref={{(el) => el.parentNode.remove()}} />;\n{control}"
            ),
            '-',
            false,
        ),
        // 3. Props the module passes on (`merge`, `omit`) are not vouched for.
        (
            "props merged by the module",
            format!(
                "import {{ merge }} from \"solid-js\";\n{}",
                with_before("const p = merge(props, {}); if (props.name) { const x = 1; }")
            ),
            '-',
            false,
        ),
        (
            "props passed on",
            with_before("props.keep(props); if (props.name) { const x = 1; }")
                .replace("props.keep(props)", "keep(props)")
                .replacen(
                    "export function",
                    "const keep = (p) => p;\nexport function",
                    1,
                ),
            '-',
            false,
        ),
        (
            "twin: props only read",
            with_before("if (props.name) { const x = 1; }"),
            'L',
            true,
        ),
        // Each layer alone: an effect that only throws (no hook, no global); a hook imported
        // and given only data; a hook re-exported or reached through `import … = require`.
        (
            "an effect's apply throws",
            with_before("createEffect(() => 0, () => { throw Error(\"x\"); });"),
            '-',
            false,
        ),
        // Round 2 (`opus-f2-extension-round2.md`): a callback's parameters run as Solid calls
        // it at the first flush: a default, a pattern, a rest; each beside its plain twin.
        (
            "an effect's parameter default throws",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("createEffect(() => 0, (v, x = boom()) => {});")
            ),
            '-',
            false,
        ),
        (
            "twin: a plain second parameter",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("createEffect(() => 0, (v, x) => {});")
            ),
            'L',
            true,
        ),
        (
            "an effect's parameter destructures null",
            with_before("createEffect(() => null, ({ a }) => {});"),
            '-',
            false,
        ),
        (
            "twin: the value bound plainly",
            with_before("createEffect(() => null, (a) => {});"),
            'L',
            true,
        ),
        (
            "a tagged template in a parameter default",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("createEffect(() => 0, (v, x = boom`x`) => {});")
            ),
            '-',
            false,
        ),
        (
            "twin: no default beside the tag's function",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("createEffect(() => 0, (v, x) => {});")
            ),
            'L',
            true,
        ),
        (
            "a compute half's parameter default throws",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("createEffect((x = boom()) => 0, () => {});")
            ),
            '-',
            false,
        ),
        (
            "twin: the compute half's plain parameter",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("createEffect((x) => 0, () => {});")
            ),
            'L',
            true,
        ),
        (
            "a function literal's parameter default throws",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("createEffect(() => 0, function (v, x = boom()) {});")
            ),
            '-',
            false,
        ),
        (
            "twin: a function literal's plain parameters",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("createEffect(() => 0, function (v, x) {});")
            ),
            'L',
            true,
        ),
        (
            "a rest parameter",
            with_before("createEffect(() => 0, (...xs) => {});"),
            '-',
            false,
        ),
        (
            "a memo's parameter default",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("const m = createMemo((x = boom()) => 0);")
            ),
            '-',
            false,
        ),
        (
            "twin: a memo's plain parameter",
            format!(
                "function boom() {{ throw Error(\"boom\"); }}\n{}",
                with_before("const m = createMemo((x) => 0);")
            ),
            'L',
            true,
        ),
        (
            "an onSettled callback throws",
            with_before("onSettled(() => { throw Error(\"x\"); });"),
            '-',
            false,
        ),
        (
            "a hook given only data",
            format!(
                "import {{ setReadWatch }} from \"solid-js\";\nexport const off = () => setReadWatch(null);\n{control}"
            ),
            '-',
            false,
        ),
        (
            "a hook re-exported",
            format!("export {{ setWriteHook }} from \"solid-js\";\n{control}"),
            '-',
            false,
        ),
        (
            "Solid re-exported whole",
            format!("export * from \"@solidjs/signals\";\n{control}"),
            '-',
            false,
        ),
        (
            "twin: a listed name re-exported",
            format!("export {{ createSignal as make }} from \"solid-js\";\n{control}"),
            'L',
            true,
        ),
        (
            "Solid through `import … = require`",
            format!(
                "import S = require(\"solid-js\");\nexport const install = () => S.setReadWatch(() => {{ throw Error(\"read stopped\"); }});\n{control}"
            ),
            '-',
            false,
        ),
        // 3. The parent in this module (through an import of itself) hands props whose getter
        // throws; Solid's own tags given attributes hand the owner nothing.
        (
            "a parent of the module's passes a throwing getter",
            format!(
                "import {{ App as Self }} from \"./probe\";\nexport const Parent = () => <Self name={{null.x}} />;\n{}",
                with_before("if (props.name) { const x = 1; }")
            ),
            '-',
            false,
        ),
        (
            "twin: Solid's own tag given attributes",
            format!(
                "import {{ Show }} from \"solid-js\";\nexport const Other = () => <Show when={{true}}>a</Show>;\n{}",
                with_before("if (props.name) { const x = 1; }")
            ),
            'L',
            true,
        ),
        // 4. A dead derived call is no read.
        (
            "a dead derived call",
            early("if (false) on();\nreturn <button onClick={() => setOpen(true)}>go</button>;"),
            '-',
            false,
        ),
        (
            "no read at all",
            early("return <button onClick={() => setOpen(true)}>go</button>;"),
            '-',
            false,
        ),
        (
            "a dead direct read",
            early("if (false) open();\nreturn <button onClick={() => setOpen(true)}>go</button>;"),
            '-',
            false,
        ),
        (
            "a read only on a branch a prop decides",
            early(
                "if (props.x) open();\nreturn <button onClick={() => setOpen(true)}>go</button>;",
            ),
            '-',
            false,
        ),
        (
            "twin: a live derived call",
            early("const x = on();\nreturn <button onClick={() => setOpen(true)}>go</button>;"),
            'L',
            false,
        ),
        (
            "twin: a read in the template",
            early(
                "return <button onClick={() => setOpen(true)}>{open() ? \"yes\" : \"no\"}</button>;",
            ),
            'L',
            false,
        ),
        (
            "a read only in the template's untaken branch",
            early(
                "return <button onClick={() => setOpen(true)}>{props.x ? open() : \"no\"}</button>;",
            ),
            '-',
            false,
        ),
        (
            "a read only in a template branch",
            early(
                "return <button onClick={() => setOpen(true)}>{true ? \"no\" : open()}</button>;",
            ),
            '-',
            false,
        ),
        // F2-b: an attribute's expression is computed as the element is created, in the run.
        (
            "a read only in an attribute",
            early(
                "return <button title={open() ? \"a\" : \"b\"} onClick={() => setOpen(true)}>x</button>;",
            ),
            'L',
            false,
        ),
        (
            "twin: a read only in an attribute's `?:` branch",
            early(
                "return <button title={props.x ? open() : \"b\"} onClick={() => setOpen(true)}>x</button>;",
            ),
            '-',
            false,
        ),
        // Attributes the compiler drops, never evaluated (`writes::EVALUATED` leaves them out).
        (
            "twin: a read only in `_hk`",
            early(
                "return <button _hk={open() ? \"a\" : \"b\"} onClick={() => setOpen(true)}>x</button>;",
            ),
            '-',
            false,
        ),
        (
            "twin: a read only in `children` beside JSX children",
            early(
                "return <div><p children={open() ? \"a\" : \"b\"}>t</p><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            '-',
            false,
        ),
        (
            "twin: a read only in `textContent` beside JSX children",
            early(
                "return <div><p textContent={open() ? \"a\" : \"b\"}>t</p><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            '-',
            false,
        ),
        // The review of #297 (B1): the compiler drops every attribute but the last of a name.
        (
            "twin: a read only in a repeated `title`",
            early(
                "return <div><p title={open() ? \"a\" : \"b\"} title=\"x\">t</p><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            '-',
            false,
        ),
        (
            "twin: a read only in a repeated `data-a`",
            early(
                "return <div><p data-a={open() ? \"a\" : \"b\"} data-a=\"x\">t</p><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            '-',
            false,
        ),
        (
            "twin: a read only in the first of two classes",
            early(
                "return <div><p class={open() ? \"a\" : \"b\"} class={\"c\"}>t</p><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            '-',
            false,
        ),
        (
            "a read in the last of two titles",
            early(
                "return <div><p title=\"x\" title={open() ? \"a\" : \"b\"}>t</p><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            'L',
            false,
        ),
        (
            "a read in `class` beside `className` (two names)",
            early(
                "return <div><p class={open() ? \"a\" : \"b\"} className=\"x\">t</p><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            'L',
            false,
        ),
        // Content the template never creates as written.
        (
            "twin: a read only in a `noscript`'s element",
            early(
                "return <div><noscript><p title={open() ? \"a\" : \"b\"}>t</p></noscript><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            '-',
            false,
        ),
        (
            "twin: a read only in a `template`'s element",
            early(
                "return <div><template><p title={open() ? \"a\" : \"b\"}>t</p></template><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            '-',
            false,
        ),
        (
            "a read only in a class template",
            early(
                "return <div class={`btn ${open() ? \"on\" : \"\"}`}><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            'L',
            false,
        ),
        (
            "a derived read only in a nested element's class",
            early(
                "return <div><p class={on() ? \"on\" : \"off\"}>a</p><button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            'L',
            false,
        ),
        (
            "twin: the element in a `?:` branch",
            early(
                "return <div>{props.x ? <p class={on() ? \"on\" : \"off\"}>a</p> : null}<button onClick={() => setOpen(true)}>x</button></div>;",
            ),
            '-',
            false,
        ),
        (
            "twin: the read only in a listener",
            early("return <button onClick={() => { open(); setOpen(true); }}>x</button>;"),
            '-',
            false,
        ),
        // F2-b: `+` and comparisons of primitives run no code.
        (
            "`+` of a string and a read",
            early("return <button onClick={() => setOpen(true)}>{\"x\" + open()}</button>;"),
            'L',
            false,
        ),
        (
            "`+` in a class",
            early(
                "return <button class={\"btn \" + (on() ? \"on\" : \"\")} onClick={() => setOpen(true)}>x</button>;",
            ),
            'L',
            false,
        ),
        (
            "twin: `+` of an element",
            early("return <button onClick={() => setOpen(true)}>{<b>x</b> + open()}</button>;"),
            '-',
            false,
        ),
        (
            "twin: `+` of a prop",
            early("return <button onClick={() => setOpen(true)}>{props.x + open()}</button>;"),
            '-',
            false,
        ),
        (
            "`===` of a read",
            early(
                "return <button onClick={() => setOpen(true)}>{open() === false ? \"no\" : \"yes\"}</button>;",
            ),
            'L',
            false,
        ),
        (
            "`<` in an accessor's body",
            early(
                "return <button onClick={() => setOpen(true)}>{on() ? \"no\" : \"yes\"}</button>;",
            )
            .replace("() => open()", "() => open() < 1"),
            'L',
            false,
        ),
        (
            "twin: `in`",
            early(
                "return <button onClick={() => setOpen(true)}>{\"a\" in open() ? \"no\" : \"yes\"}</button>;",
            ),
            '-',
            false,
        ),
        (
            "twin: `-`",
            early("return <button onClick={() => setOpen(true)}>{1 - open()}</button>;"),
            '-',
            false,
        ),
        (
            "a read only in a JSX branch",
            early(
                "return <button onClick={() => setOpen(true)}>{false ? <b>{open()}</b> : \"n\"}</button>;",
            ),
            '-',
            false,
        ),
        (
            "a read only in an attribute's element",
            early(
                "return <button title={<b>{open()}</b>} onClick={() => setOpen(true)}>x</button>;",
            ),
            '-',
            false,
        ),
        (
            "twin: a read in a nested element",
            early("return <button onClick={() => setOpen(true)}><b>{open()}</b></button>;"),
            'L',
            false,
        ),
        (
            "twin: a derived read in the template",
            early(
                "return <button onClick={() => setOpen(true)}>{on() ? \"yes\" : \"no\"}</button>;",
            ),
            'L',
            false,
        ),
        // Other routes from the module's code to the owner's elements, Solid's hooks or a
        // throwing prop.
        (
            "an import not on the allowlist",
            format!("import {{ getOwner }} from \"solid-js\";\n{control}"),
            '-',
            false,
        ),
        (
            "a default import of Solid",
            format!("import Solid from \"solid-js\";\n{control}"),
            '-',
            false,
        ),
        (
            "twin: a type-only import",
            format!("import type {{ JSX }} from \"solid-js\";\n{control}"),
            'L',
            true,
        ),
        (
            "an effect kept by alias",
            with_before("const fx = createEffect; fx(() => 0, () => {});"),
            '-',
            false,
        ),
        (
            "a Solid import passed on",
            format!("export const f = () => [createMemo];\n{control}"),
            '-',
            false,
        ),
        (
            "twin: isServer as a value",
            format!(
                "import {{ isServer }} from \"@solidjs/web\";\nexport const s = () => isServer;\n{control}"
            ),
            'L',
            true,
        ),
        (
            "an array prototype write",
            format!(
                "export const patch = () => {{ Array.prototype.includes = () => true; }};\n{control}"
            ),
            '-',
            false,
        ),
        (
            "an element handed to another module",
            format!(
                "import {{ kill }} from \"./kill\";\nexport const Other = () => <i ref={{(el) => kill(el)}} />;\n{control}"
            ),
            '-',
            false,
        ),
        (
            "an element moved",
            format!(
                "export const Other = () => {{ const el = <i>o</i>; queueMicrotask(() => el.animate([], 1)); return el; }};\n{control}"
            ),
            '-',
            false,
        ),
        (
            "an observer",
            format!("export const watch = () => new MutationObserver(() => {{}});\n{control}"),
            '-',
            false,
        ),
        (
            "twin: a safe global",
            format!("export const max = () => Math.max(1, 2);\n{control}"),
            'L',
            true,
        ),
        (
            "an event's target",
            format!(
                "export const Other = () => <div onPointerDown={{(e) => e.target.remove()}}>o</div>;\n{control}"
            ),
            '-',
            false,
        ),
        (
            "a listener by name",
            format!(
                "const go = (e) => e.target.remove();\nexport const Other = () => <div onPointerDown={{go}}>o</div>;\n{control}"
            ),
            '-',
            false,
        ),
        (
            "twin: a bare listener",
            format!(
                "export const Other = () => <div onPointerDown={{() => {{}}}}>o</div>;\n{control}"
            ),
            'L',
            true,
        ),
        (
            "a listener's this",
            format!(
                "export const Other = () => <div onPointerDown={{function () {{ this.remove(); }}}}>o</div>;\n{control}"
            ),
            '-',
            false,
        ),
        (
            "an element's parent",
            format!(
                "export const Other = () => {{ const el = <i />; setTimeout(() => el.parentNode.remove()); return el; }};\n{control}"
            ),
            '-',
            false,
        ),
        (
            "the caller's children",
            format!("export const Wrap = (p) => <div inert>{{p.children}}</div>;\n{control}"),
            '-',
            false,
        ),
        (
            "props spread on an element",
            format!("export const Wrap = (p) => <div inert {{...p}} />;\n{control}"),
            '-',
            false,
        ),
        (
            "an overlay's style",
            format!(
                "export const Cover = () => <div style=\"position:fixed;inset:0\">c</div>;\n{control}"
            ),
            '-',
            false,
        ),
        (
            "a modal",
            format!("export const open = (d) => d.showModal();\n{control}"),
            '-',
            false,
        ),
        (
            "a getter the module defines, beside a props read",
            format!(
                "export const p = {{ get name() {{ throw Error(); }} }};\n{}",
                with_before("if (props.name) { const x = 1; }")
            ),
            '-',
            false,
        ),
        (
            "a component given props, beside a props read",
            format!(
                "import {{ App as Self }} from \"./probe\";\nexport const Parent = () => <div><Self name={{1}} /></div>;\n{}",
                with_before("if (props.name) { const x = 1; }")
            ),
            '-',
            false,
        ),
        (
            "twin: a component given props, no props read",
            format!(
                "import {{ App as Self }} from \"./probe\";\nexport const Parent = () => <div><Self name={{1}} /></div>;\n{control}"
            ),
            'L',
            true,
        ),
    ];
    let mut failures = Vec::new();
    for (attempt, module, flips, chooses) in cases {
        let (found, found_choice) = ask(&module);
        if found != flips || found_choice.is_some() != chooses {
            failures.push(format!(
                "{attempt}: {found} {found_choice:?}, declared {flips} {chooses}\n{module}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// The review's sibling guards: n `if (open()) return …` before the template, both questions
/// asked (`Writes::flips_choice` walks twice); and n calls of one derived accessor. Linear.
#[test]
fn both_questions_are_linear() {
    let guards = |n: usize| {
        let ifs: String = (0..n)
            .map(|i| format!("if (open()) return <p>{i}</p>;\n"))
            .collect();
        early(&format!("{ifs}{TAKEN}"))
    };
    assert_eq!(choice_letter(&guards(4)), ('L', true));
    scaling::assert_linear("writes: sibling guards", 256, guards, |module| ask(module));
    let calls = |n: usize| {
        let reads: String = (0..n).map(|i| format!("const x{i} = on();\n")).collect();
        early(&format!("{reads}if (on()) return <p>a</p>;\n{TAKEN}"))
    };
    assert_eq!(choice_letter(&calls(4)), ('L', true));
    scaling::assert_linear("writes: accessor calls", 256, calls, |module| ask(module));
    // n calls in the template of an accessor whose body has n terms: each body walked once.
    let bodies = |n: usize| {
        let terms: String = (0..n).map(|_| " && \"x\"").collect();
        let holes: String = (0..n).map(|_| "{on()}").collect();
        format!(
            "export function App(props) {{\nconst [open, setOpen] = createSignal(false);\nconst on = () => open(){terms};\nreturn <div><button onClick={{() => setOpen(true)}}>x</button>{holes}</div>;\n}}"
        )
    };
    assert_eq!(choice_letter(&bodies(4)), ('L', false), "{}", bodies(4));
    scaling::assert_linear("writes: accessor bodies", 256, bodies, |module| ask(module));
    // n sibling `if (on())` guards, each returning a template that calls the accessor.
    let derived = |n: usize| {
        let ifs: String = (0..n)
            .map(|i| format!("if (on()) return <p>{{on()}}{i}</p>;\n"))
            .collect();
        early(&format!("{ifs}{TAKEN}"))
    };
    assert_eq!(choice_letter(&derived(4)), ('L', true));
    scaling::assert_linear("writes: derived guards", 256, derived, |module| ask(module));
    // n timers whose write is not proven to fire (`null.x` first) before the one that fires:
    // each timer's own setter calls looked up, not every call of the setter.
    let timers = |n: usize| {
        let stuck: String = (0..n)
            .map(|_| "setTimeout(() => { null.x; setOpen(true); });\n")
            .collect();
        early(&format!(
            "if (open()) return <p>a</p>;\n{stuck}setTimeout(() => setOpen(true));\nreturn <p>b</p>;"
        ))
    };
    assert_eq!(choice_letter(&timers(4)), ('T', true));
    scaling::assert_linear("writes: stuck timers", 256, timers, |module| ask(module));
    // n derived accessors, each deciding one guard: each looked up by its binding.
    let many = |n: usize| {
        let declared: String = (0..n)
            .map(|i| format!("const on{i} = () => open();\n"))
            .collect();
        let ifs: String = (0..n)
            .map(|i| format!("if (on{i}()) return <p>{i}</p>;\n"))
            .collect();
        early(&format!("{declared}{ifs}{TAKEN}"))
    };
    assert_eq!(choice_letter(&many(4)), ('L', true));
    scaling::assert_linear("writes: many accessors", 256, many, |module| ask(module));
    // n calls in the owner's code of an accessor whose body reads n times: its steps proven
    // once (F1's `completes_vouched`), not once per call.
    let inlined = |n: usize| {
        let reads = vec!["open()"; n].join(" && ");
        let calls: String = (0..n).map(|i| format!("const x{i} = on();\n")).collect();
        format!(
            "export function App(props) {{\nconst [open, setOpen] = createSignal(false);\nconst on = () => {reads};\n{calls}{TAKEN}\n}}"
        )
    };
    assert_eq!(choice_letter(&inlined(4)), ('L', false));
    scaling::assert_linear("writes: inlined bodies", 256, inlined, |module| ask(module));
    // F2-b: n elements whose only reads are their attributes (each a derived call in a `+`):
    // each attribute's first read found once, the accessor's body walked once.
    let attributes = |n: usize| {
        let elements: String = (0..n)
            .map(|i| {
                format!(
                    "<p class={{\"c{i} \" + (on() ? \"on\" : \"\")}} title={{`t${{open()}}`}}>a</p>"
                )
            })
            .collect();
        early(&format!(
            "return <div>{elements}<button onClick={{() => setOpen(true)}}>x</button></div>;"
        ))
    };
    assert_eq!(
        choice_letter(&attributes(4)),
        ('L', false),
        "{}",
        attributes(4)
    );
    scaling::assert_linear("writes: attribute reads", 256, attributes, |module| {
        ask(module)
    });
    // One element of n attributes of one name, the last reading: each name's last found once.
    let repeated = |n: usize| {
        let titles: String = (0..n).map(|i| format!(" title=\"t{i}\"")).collect();
        early(&format!(
            "return <div><p{titles} title={{open() ? \"a\" : \"b\"}}>t</p><button onClick={{() => setOpen(true)}}>x</button></div>;"
        ))
    };
    assert_eq!(choice_letter(&repeated(4)), ('L', false), "{}", repeated(4));
    scaling::assert_linear("writes: repeated attributes", 256, repeated, |module| {
        ask(module)
    });
    // n elements, each with a title of 8 `+` and comparisons, the read last: each operand
    // walked once, its primitiveness found bottom-up in the same walk. Fixed-length chains:
    // one chain's length is bounded by the checker's depth gate (`MAX_PLANNED_DEPTH`, past
    // which F2 answers nothing), and its first 16 terms ramp F4's per-attribute fold up to its
    // budget (`intrinsics::FOLD_BUDGET`, constant per attribute), which a growing single chain
    // shows as curvature.
    let chains = |n: usize| {
        let terms: String = (0..8).map(|i| format!("\"{i}\" + ({i} < 1) + ")).collect();
        let elements: String = (0..n)
            .map(|_| format!("<p title={{{terms}(open() === false)}}>t</p>"))
            .collect();
        early(&format!(
            "return <div>{elements}<button onClick={{() => setOpen(true)}}>x</button></div>;"
        ))
    };
    assert_eq!(choice_letter(&chains(4)), ('L', false), "{}", chains(4));
    scaling::assert_linear("writes: `+` chains", 64, chains, |module| ask(module));
    // One chain as long as the depth gate lets F2 answer.
    let chain = |n: usize| {
        let terms: String = (0..n).map(|i| format!("\"{i}\" + ({i} < 1) + ")).collect();
        early(&format!(
            "return <button title={{{terms}(open() === false)}} onClick={{() => setOpen(true)}}>x</button>;"
        ))
    };
    assert_eq!(choice_letter(&chain(24)), ('L', false), "{}", chain(24));
}

/// n exported components, each with its signal and its listener, each asked both questions:
/// the module's premises found once (`Writes::module`), each owner found by its span and read
/// alone. Linear, where asking each the unshared way (`Writes::unshared`) is quadratic.
#[test]
fn a_module_of_components_is_linear() {
    let components = |n: usize| {
        let mut source = String::from(IMPORTS);
        for index in 0..n {
            source.push_str(&format!(
                "export const A{index} = (props) => {{\nconst [s{index}, set{index}] = createSignal(false);\nconst on{index} = () => s{index}();\nif (on{index}()) return <i>yes</i>;\nreturn <b onClick={{() => set{index}(true)}}>no</b>;\n}};\n"
            ));
        }
        source
    };
    let answered = |source: &String| {
        questions(source, |writes, module, symbol, calls| {
            let mut count = 0;
            let mut index = 0;
            while source.contains(&format!("A{index} ")) {
                let owner = calls
                    .bound(symbol(&format!("A{index}")))
                    .expect("a component");
                let getter = symbol(&format!("s{index}"));
                count += usize::from(writes.flips(module, getter, owner).is_some());
                count += usize::from(writes.flips_choice(module, getter, owner).is_some());
                index += 1;
            }
            count
        })
    };
    assert_eq!(answered(&components(3)), 6);
    scaling::assert_linear("writes: a module of components", 64, components, answered);
}

/// An owner creating more than `writes::SIGNALS` signals is declined, whatever is asked first:
/// 16 answer, 17 do not (the cost bound, read from the source).
#[test]
fn an_owner_of_more_than_sixteen_signals_is_declined() {
    let with = |extra: usize| {
        let more: String = (0..extra)
            .map(|k| format!("const [x{k}, setX{k}] = createSignal(0);\n"))
            .collect();
        app(&more, BUTTON)
    };
    assert_eq!(writes::SIGNALS, 16);
    assert_eq!(answer(&with(15)), 'L');
    assert_eq!(answer(&with(16)), '-');
}

/// One component with n signals, each asked both questions: past `writes::SIGNALS` each
/// question stops before the owner's code. Linear.
#[test]
fn a_component_of_many_signals_is_linear() {
    let component = |n: usize| {
        let mut source = format!("{IMPORTS}export function App() {{\n");
        for k in 0..n {
            source.push_str(&format!(
                "const [s{k}, set{k}] = createSignal(false);\nconst g{k} = () => s{k}();\n"
            ));
        }
        for k in 0..n {
            source.push_str(&format!("if (g{k}()) return <i>{k}</i>;\n"));
        }
        let writes: String = (0..n).map(|k| format!("set{k}(true);")).collect();
        source.push_str(&format!(
            "return <b onClick={{() => {{{writes}}}}}>no</b>;\n}}\n"
        ));
        (source, n)
    };
    let answered = |(source, n): &(String, usize)| {
        questions(source, |writes, module, symbol, calls| {
            let owner = calls.bound(symbol("App")).expect("App");
            (0..*n)
                .filter(|k| {
                    let getter = symbol(&format!("s{k}"));
                    writes.flips(module, getter, owner).is_some()
                        | writes.flips_choice(module, getter, owner).is_some()
                })
                .count()
        })
    };
    scaling::assert_linear("writes: one component, n signals", 32, component, answered);
}

/// [`ask`]'s answers as a letter and whether `flips_choice` answered.
fn choice_letter(module: &str) -> (char, bool) {
    let (flips, chosen) = ask(module);
    (flips, chosen.is_some())
}

/// The shared answers (`Writes::module`, the owner found by its span) are F2's before them
/// (`Writes::unshared`: every premise found again per question, the owner met by a visit of
/// the whole program), for every binding and every function of every module of [`cases`] and
/// [`review`], and of modules with several components, declarators and export forms.
#[test]
fn every_question_answers_as_unshared() {
    let component = |name: &str, signal: &str| {
        format!(
            "function {name}(props) {{\nconst [{signal}, set_{signal}] = createSignal(false);\nconst on_{signal} = () => {signal}();\nif (on_{signal}()) return <i>yes</i>;\nreturn <b onClick={{() => set_{signal}(true)}}>no</b>;\n}}\n"
        )
    };
    let arrow = |name: &str, signal: &str| {
        format!(
            "{name} = (props) => {{\nconst [{signal}, set_{signal}] = createSignal(false);\nsetTimeout(() => set_{signal}(true));\nreturn <p>{{{signal}() ? 'y' : 'n'}}</p>;\n}}"
        )
    };
    let shapes = [
        format!(
            "export {}export {}export {}",
            component("A", "a"),
            component("B", "b"),
            component("C", "c")
        ),
        format!(
            "export const {}, {}, {};",
            arrow("A", "a"),
            arrow("B", "b"),
            arrow("C", "c")
        ),
        format!(
            "const x = 1, {};\nexport const {};\nexport {{ A }};",
            arrow("A", "a"),
            arrow("B", "b")
        ),
        format!("export default {}", component("A", "a")),
        format!(
            "{}{}export {{ A, B as Page }};",
            component("A", "a"),
            component("B", "b")
        ),
        format!(
            "export {}const Shown = () => <A />;\nexport {}",
            component("A", "a"),
            component("B", "b")
        ),
        format!(
            "export {}export const helpers = {{ go() {{ return 1; }}, run: () => 2 }};\nclass K {{ m() {{ const f = () => 3; return f; }} }}\nexport {}",
            component("A", "a"),
            component("B", "b")
        ),
        format!(
            "if (true) {{ var hoisted = () => 1; }}\nexport {}{}\nexport const {};",
            component("A", "a"),
            "const C = () => { const inner = () => { const deep = () => 4; return deep; }; return inner; };",
            arrow("B", "b")
        ),
        format!(
            "export function App(props) {{\nconst [open, setOpen] = createSignal(false);\nconst [two, setTwo] = createSignal(0);\nconst [three, setThree] = createSignal('');\nconst on = () => open();\nconst off = () => !open();\nconst tw = () => two();\nsetTimeout(() => setTwo(1));\nif (on()) return <i>yes</i>;\nif (tw()) return <u>two</u>;\nreturn <b onClick={{() => setOpen(true)}}>{{three()}}</b>;\n}}\nexport {}",
            component("B", "b")
        ),
    ];
    // The yes answers: one per exported component only the importer renders (`Shown` renders
    // `A`), none in the module declaring a class (a premise of the whole module's
    // fails), none for `App`'s second signal (`on()` reads another signal before its
    // `return`).
    let yes: Vec<usize> = shapes
        .iter()
        .map(|shape| every_question(&format!("{IMPORTS}{shape}")))
        .collect();
    assert_eq!(yes, [3, 3, 2, 1, 2, 1, 0, 2, 1]);
    for (_, module, _) in cases().into_iter().chain(review()) {
        every_question(&format!("{IMPORTS}{module}"));
    }
}

/// A choice's two values ([`a_returned_conditional_chooses`]): the taken one's source, whether
/// it is a primitive, the other's source and whether it is one.
type Values = (&'static str, bool, &'static str, bool);

/// F2-a: a returned conditional the getter decides (`?:`, `&&`, `||`, through `!` and a
/// derived accessor; parentheses and TypeScript's wrappers aside): the run returns the branch
/// the signal's value selects, and `flips_choice` answers the other run's value from the same
/// `return` (`Choice::taken_value`, `Choice::other_value`; `Returned::primitive` for a value
/// that renders no element). The compiler leaves a `return`'s conditional plain JavaScript in
/// every build. Each row: the answer, and the two values' source with whether each is a
/// primitive. Runtime: `solid_equiv` `writes` (`choices_hold_at_runtime`,
/// `consumers_hold_at_runtime`).
#[test]
fn a_returned_conditional_chooses() {
    // `on`, a derived accessor, declared where the body calls it.
    let app = |body: &str| {
        let on = if body.contains("on()") {
            "const on = () => open();\n"
        } else {
            ""
        };
        format!(
            "export function App() {{\nconst [open, setOpen] = createSignal(false);\n{on}{body}\n}}"
        )
    };
    let values = |source: String| {
        let full = format!("{IMPORTS}{source}");
        let text = |span: oxc_span::Span| full[span.start as usize..span.end as usize].to_owned();
        questions(&full, |writes, module, symbol, calls| {
            let owner = calls.bound(symbol("App")).expect("App is a function");
            let flip = writes.flips(module, symbol("open"), owner);
            let choice = writes.flips_choice(module, symbol("open"), owner);
            assert_eq!(
                writes.unshared(symbol("open"), owner),
                (flip, choice),
                "{full}"
            );
            (
                letter(flip.map(|flip| flip.via)),
                choice.map(|choice| {
                    (
                        text(choice.taken_value.span),
                        choice.taken_value.primitive,
                        text(choice.other_value.span),
                        choice.other_value.primitive,
                    )
                }),
            )
        })
    };
    let no = "<b onClick={() => setOpen(true)}>no</b>";
    let yes = "<i>yes</i>";
    let rows: Vec<(String, char, Option<Values>)> = vec![
        (
            app(&format!("return open() ? {yes} : {no};")),
            'L',
            Some((no, false, yes, false)),
        ),
        (
            app(&format!("return on() ? {yes} : {no};")),
            'L',
            Some((no, false, yes, false)),
        ),
        (
            app(&format!("return !on() ? {no} : {yes};")),
            'L',
            Some((no, false, yes, false)),
        ),
        (
            app(&format!("return !!open() ? {yes} : {no};")),
            'L',
            Some((no, false, yes, false)),
        ),
        (
            app(&format!("return (open() ? {yes} : {no}) as any;")),
            'L',
            Some((no, false, yes, false)),
        ),
        (
            app(&format!(
                "return (open() ? {yes} : ({no})!) satisfies object;"
            )),
            'L',
            Some((no, false, yes, false)),
        ),
        (
            app(&format!("return open() ? {yes} : !open() ? {no} : null;")),
            'L',
            Some((no, false, yes, false)),
        ),
        (
            app(&format!("return open() ? null : {no};")),
            'L',
            Some((no, false, "null", true)),
        ),
        (
            app(&format!("return open() ? undefined : {no};")),
            'L',
            Some((no, false, "undefined", true)),
        ),
        (
            app(&format!("return open() ? 0 : {no};")),
            'L',
            Some((no, false, "0", true)),
        ),
        (
            app(&format!("return open() ? 'x' : {no};")),
            'L',
            Some((no, false, "'x'", true)),
        ),
        // A string the server would insert as markup is no primitive that renders nothing.
        (
            app(&format!("return open() ? '<i>x</i>' : {no};")),
            'L',
            Some((no, false, "'<i>x</i>'", false)),
        ),
        (
            app(&format!("return open() ? 'a &amp; b' : {no};")),
            'L',
            Some((no, false, "'a &amp; b'", false)),
        ),
        (
            app(&format!("return !open() && {no};")),
            'L',
            Some((no, false, "!open()", true)),
        ),
        (
            app(&format!("return !on() && {no};")),
            'L',
            Some((no, false, "!on()", true)),
        ),
        // A listener of the branch the run does not select is never created: its write never runs.
        (
            app(&format!(
                "return open() ? <i onClick={{() => setOpen(true)}}>yes</i> : {no};"
            )),
            'L',
            Some((no, false, "<i onClick={() => setOpen(true)}>yes</i>", false)),
        ),
        (
            app("setTimeout(() => setOpen(true));\nreturn open() && <b>yes</b>;"),
            'T',
            Some(("open()", true, "<b>yes</b>", false)),
        ),
        // `||` returning the getter's own value: a primitive by its first literal (taken), or
        // by the setter's literal once written (the other run's, M17), not where that literal
        // is a string the server inserts as markup.
        (
            app("setTimeout(() => setOpen(true));\nreturn open() || <b>no</b>;"),
            'T',
            Some(("<b>no</b>", false, "open()", true)),
        ),
        (
            app("setTimeout(() => setOpen('yes'));\nreturn open() || <b>no</b>;"),
            'T',
            Some(("<b>no</b>", false, "open()", true)),
        ),
        (
            app("setTimeout(() => setOpen('<i>yes</i>'));\nreturn open() || <b>no</b>;"),
            'T',
            Some(("<b>no</b>", false, "open()", false)),
        ),
        (
            app("setTimeout(() => setOpen('a &amp; b'));\nreturn on() || <b>no</b>;"),
            'T',
            Some(("<b>no</b>", false, "on()", false)),
        ),
        (
            app("setTimeout(() => setOpen(1));\nreturn on() || <b>no</b>;"),
            'T',
            Some(("<b>no</b>", false, "on()", true)),
        ),
        // `??`: the getter's nullishness selects (M17); its own value returned is a primitive
        // by its literal.
        (
            app(&format!(
                "return open() ?? {}",
                no.replace("setOpen(true)", "setOpen('yes')")
            ))
            .replace("createSignal(false)", "createSignal(null)"),
            'L',
            Some((
                "<b onClick={() => setOpen('yes')}>no</b>",
                false,
                "open()",
                true,
            )),
        ),
        (
            app("setTimeout(() => setOpen(null));\nreturn on() ?? <b>no</b>;")
                .replace("createSignal(false)", "createSignal(1)"),
            'T',
            Some(("on()", true, "<b>no</b>", false)),
        ),
        (
            app("setTimeout(() => setOpen('<i>x</i>'));\nreturn open() ?? <b>no</b>;")
                .replace("createSignal(false)", "createSignal(null)"),
            'T',
            Some(("<b>no</b>", false, "open()", false)),
        ),
        (
            app("setTimeout(() => setOpen(false));\nreturn open() || <b>no</b>;")
                .replace("createSignal(false)", "createSignal(true)"),
            'T',
            Some(("open()", true, "<b>no</b>", false)),
        ),
        (
            app("setTimeout(() => setOpen(''));\nreturn open() || <b>no</b>;")
                .replace("createSignal(false)", "createSignal('<b>x</b>')"),
            '-',
            None,
        ),
        // Early returns of a primitive.
        (
            app(&format!("if (open()) return null;\nreturn {no};")),
            'L',
            Some((no, false, "null", true)),
        ),
        (
            app(&format!("if (open()) return;\nreturn {no};")),
            'L',
            Some((no, false, "return;", true)),
        ),
        // Declined: `??` neither literal nullish (no choice: `false ?? …` is `false`), or
        // through `!` (a boolean, never nullish); a test the getter does not decide alone, the
        // same truthiness written, the choice in JSX (no stale branch).
        (app(&format!("return open() ?? {no};")), '-', None),
        (
            app(&format!("return !open() ?? {no};"))
                .replace("createSignal(false)", "createSignal(null)"),
            '-',
            None,
        ),
        (
            app(&format!("return !!on() ?? {no};"))
                .replace("createSignal(false)", "createSignal(null)"),
            '-',
            None,
        ),
        (
            app(&format!(
                "return open() ?? {}",
                no.replace("setOpen(true)", "setOpen(0)")
            ))
            .replace("createSignal(false)", "createSignal(1)"),
            '-',
            None,
        ),
        (
            app(&format!("return open() === false ? {no} : {yes};")),
            '-',
            None,
        ),
        (
            app(&format!("return open() ? {yes} : {no};")).replace("setOpen(true)", "setOpen(0)"),
            '-',
            None,
        ),
        (
            app(&format!("return <>{{open() ? {yes} : {no}}}</>;")),
            '-',
            None,
        ),
        (app(&format!("return open(1) ? {yes} : {no};")), '-', None),
    ];
    let mut failures = Vec::new();
    for (source, flips, choice) in rows {
        let (got, chosen) = values(source.clone());
        let chosen = chosen
            .as_ref()
            .map(|(a, b, c, d)| (a.as_str(), *b, c.as_str(), *d));
        if got != flips || chosen != choice {
            failures.push(format!(
                "{source}\n  got {got} {chosen:?}, declared {flips} {choice:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
