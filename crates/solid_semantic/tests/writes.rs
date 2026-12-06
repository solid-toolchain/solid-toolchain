//! Effective writes (research F2, `solid_semantic::writes`): each shape the fact answers yes
//! for, and each shape it must decline (`None`): the round-3 findings, the tags that never
//! render, the self-review's attempts to make a flip not happen. `solid_equiv`'s
//! `tests/writes.rs` runs the runtime side of the same shapes under Solid 2.0.4.

use oxc_allocator::Allocator;
use oxc_ast::ast::Statement;
use solid_html::content::Context as Html;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::components::ComponentShapes;
use solid_semantic::effects::{Ask, Builds, Completion, Context, Oracle};
use solid_semantic::executes::{Exec, Executes};
use solid_semantic::modes::Modes;
use solid_semantic::writes::{Via, Writes, branches_differ, decides};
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
    let allocator = Allocator::default();
    let document = Document::new(&source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("parses");
    let program = &module.program;
    let scoping = build_scoping(&module);
    let imports = Imports::find(program);
    let modes = Modes::find(program, &scoping, &imports, None);
    let calls = Calls::find(program, &scoping, &imports, Host::SOLID);
    let completion = Completion::of(program, &scoping, &calls, &imports, false);
    let context = Context::default();
    let reach = |span| modes.of(span).client;
    let ready = |symbol| imports.from_solid(symbol);
    let oracle = Oracle {
        scoping: &scoping,
        context: &context,
        reach: &reach,
        ready: &ready,
        suspends: false,
        allow: None,
    };
    let ask = Ask {
        builds: Builds::Client,
        suspends: false,
    };
    let shapes = ComponentShapes::find_used(program, &calls);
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
    let owner = calls.bound(symbol("App")).expect("App is a function");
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
    let letter = |via: Option<Via>| match via {
        Some(Via::Listener) => 'L',
        Some(Via::Timer) => 'T',
        Some(Via::ArrayNow) => 'A',
        None => '-',
    };
    let flips = letter(writes.flips(symbol("open"), owner).map(|flip| flip.via));
    let text = |span: oxc_span::Span| source[span.start as usize..span.end as usize].to_owned();
    let chosen = writes.flips_choice(symbol("open"), owner).map(|choice| {
        (
            letter(Some(choice.flip.via)),
            text(choice.taken),
            text(choice.other),
        )
    });
    if let Some((via, taken, other)) = &chosen {
        assert_eq!(*via, flips, "flips_choice implies flips");
        assert_ne!(taken, other);
    }
    (flips, chosen)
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
        ("a dead write in the body", app("if (false) setOpen(true);", BUTTON), '-'),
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
            "premise: a prototype write only an importer calls",
            format!(
                "export const kill = () => {{ HTMLElement.prototype.disabled = true; }};\n{}",
                with("<div><span onClick={() => setOpen(true)}>x</span>OPEN</div>")
            ),
            'L',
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
        (
            "`!!open()`",
            ret("if (!!open()) return <p>a</p>;"),
            '-',
            false,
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
