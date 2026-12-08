//! `solid/prefer-for`'s `.map` → `<For>` fix against Solid 2.0.4 (#232): where the row's code
//! can tell the two forms apart after an update, the rule reports the list and withholds the
//! fix; where it offers the fix, the fixed module behaves the same.
//!
//! Each twin is one module written twice: side A maps the list with `.map`, side B is the
//! fix written out (`<For each={…}>{callback}</For>`). Both write the list once from a button's
//! click handler, which the harness dispatches after the first render (a third item: `.map`
//! makes every row again, `<For>` keeps the two rows it has and makes one). The harness renders
//! each side in the client and on the server, and hydrates each side's server markup with its
//! own client. A twin whose list differs between the builds (`builds`: an import standing for a
//! value its module computes per build, a prop given one) compiles another source for each.
//!
//! - **Withheld** (the rule reports, no fix): the sides differ, in what they log or in the
//!   DOM: a call in a tracked slot (the issue's `console.log` row), a value converted per run
//!   (an object's `toString`, a `using` resource's `Symbol.toPrimitive` after its disposal),
//!   a value the server's build renders apart (`isServer`, under hydration), a list whose items
//!   the builds hold apart (an import's, a prop's: #232 (c)), a patched
//!   `Array.prototype.push` (the fix-offer gate, #232 part A).
//! - **Kept** (the rule's fix is side B): the sides differ in nothing but the rows `<For>`
//!   keeps (the runtime's trace and the nodes a hydration reuses: the fix's purpose).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const RULE: &str = "solid/prefer-for";

const PRELUDE: &str = "import { createSignal, For } from \"solid-js\";\n";

/// The list: a literal seed, written once by the button's click handler.
const LIST: &str = "const [rows, setRows] = createSignal([\"a\", \"b\"]);\n";

/// The component; `@LIST@` stands for the list's child.
const APP: &str = "export const App = () => <><button onClick={() => setRows([...rows(), \"c\"])}>+</button><ul>@LIST@</ul></>;\n";

struct Twin {
    name: &'static str,
    /// Module code before the component.
    setup: &'static str,
    /// The callback, `(x) => <li …/>`.
    callback: &'static str,
    /// Whether the rule offers the fix (side B is then exactly its fix).
    offered: bool,
    /// The list's declaration, as the rule reads it.
    list: &'static str,
    /// The list's declaration in the client's build and in the server's, where they differ.
    builds: Option<[&'static str; 2]>,
    /// The receiver.
    receiver: &'static str,
    /// The component.
    app: &'static str,
}

const BASE: Twin = Twin {
    name: "",
    setup: "",
    callback: "",
    offered: false,
    list: LIST,
    builds: None,
    receiver: "[...rows()]",
    app: APP,
};

const TWINS: &[Twin] = &[
    // The issue's row: a call in a tracked slot runs per remake under `.map`, once per row
    // under `<For>`.
    Twin {
        name: "console-log",
        setup: "",
        callback: "(item) => <li title={(console.log(\"row\", item), item)}>{item}</li>",
        offered: false,
        ..BASE
    },
    // An object converted in a tracked slot: `.map` converts it again for every row it makes.
    Twin {
        name: "to-string",
        setup: "let n = 0;\nconst tag = { toString() { n += 1; return \"t\" + n; } };\n",
        callback: "(x) => <li data-tag={tag}>-</li>",
        offered: false,
        ..BASE
    },
    // The issue's second comment: a `using` resource whose disposer changes what
    // `Symbol.toPrimitive` returns, disposed before one more item is added.
    Twin {
        name: "using-resource",
        setup: "let state = \"open\";\nlet release;\nconst gate = new Promise((done) => { release = done; });\nasync function hold() {\n  using resource = { [Symbol.dispose]() { state = \"closed\"; }, [Symbol.toPrimitive]() { return state; } };\n  globalThis.__resource = resource;\n  await gate;\n}\nconst held = hold();\nconst resource = globalThis.__resource;\nsetTimeout(() => { release(); held.then(() => setRows([\"a\", \"b\", \"c\", \"d\"])); });\n",
        callback: "(x) => <li data-resource={resource}>-</li>",
        offered: false,
        ..BASE
    },
    // Under hydration: `<For>` keeps the rows the server rendered with its value.
    Twin {
        name: "is-server",
        setup: "import { isServer } from \"@solidjs/web\";\n",
        callback: "(x) => <li title={isServer ? \"s\" : \"c\"}>-</li>",
        offered: false,
        ..BASE
    },
    // A patched built-in the runtime calls: `<For>` makes other calls than `.map`'s run.
    Twin {
        name: "patched-push",
        setup: "const A = Array.prototype;\nconst push = A.__push || (A.__push = A.push);\nlet pushes = 0;\nA.push = function (...a) { pushes++; return push.apply(this, a); };\nsetTimeout(() => console.log(\"pushes\", pushes), 5);\n",
        callback: "(x) => <li>{typeof x === \"string\" && x}</li>",
        offered: false,
        ..BASE
    },
    // Review (opus-232): a getter read in a slot the compiler wraps (tracked or not), a
    // statement in the callback, a `ref`, a user component's body: each runs per remake under
    // `.map`, once per row under `<For>`.
    Twin {
        name: "review-getter",
        setup: "const [sel] = createSignal(\"a\");\nconst o = { get v() { console.log(\"get\"); return \"a\"; } };\n",
        callback: "(x) => <li class={sel() === o.v ? \"on\" : \"\"}>-</li>",
        offered: false,
        ..BASE
    },
    Twin {
        name: "review-body",
        setup: "const o = { get v() { console.log(\"get\"); return \"a\"; } };\n",
        callback: "(x) => { const t = o.v; return <li title={t === \"a\" ? \"y\" : \"n\"}>-</li>; }",
        offered: false,
        ..BASE
    },
    Twin {
        name: "review-ref",
        setup: "",
        callback: "(x) => <li ref={(el) => console.log(\"ref\")}>-</li>",
        offered: false,
        ..BASE
    },
    Twin {
        name: "review-component",
        setup: "function Row() { console.log(\"row\"); return <span>r</span>; }\n",
        callback: "(x) => <li><Row /></li>",
        offered: false,
        ..BASE
    },
    Twin {
        name: "review-untracked-member",
        setup: "const o = { get v() { console.log(\"get\"); return \"a\"; } };\n",
        callback: "(x) => <li title={o.v === \"a\" ? \"y\" : \"n\"}>-</li>",
        offered: false,
        ..BASE
    },
    // #232 (c), the list: items the builds hold apart. The client's item adopts the row the
    // server rendered for its own; `<For>` keeps it, `.map` makes it again.
    Twin {
        name: "list-import",
        callback: "(x) => <li title={typeof x === \"string\" ? x : \"\"}>-</li>",
        list: "import { LIST } from \"./list\";\nconst [rows, setRows] = createSignal(LIST);\n",
        builds: Some([
            "const LIST = [\"a\", \"b\"];\nconst [rows, setRows] = createSignal(LIST);\n",
            "const LIST = [\"s\", \"t\"];\nconst [rows, setRows] = createSignal(LIST);\n",
        ]),
        ..BASE
    },
    Twin {
        name: "list-props",
        callback: "(x) => <li title={typeof x === \"string\" ? x : \"\"}>-</li>",
        builds: Some([
            "const [rows, setRows] = createSignal([\"a\", \"b\"]);\n",
            "const [rows, setRows] = createSignal([\"s\", \"t\"]);\n",
        ]),
        receiver: "[...props.rows()]",
        app: "function List(props) { return <ul>@LIST@</ul>; }\nexport const App = () => <><button onClick={() => setRows([...rows(), \"c\"])}>+</button><List rows={rows} /></>;\n",
        ..BASE
    },
    // Kept (review opus-232-2): a handler written in place that runs before the rows hydrate,
    // in the client only. A `ref` dispatches it while the client hydrates (`el.click()` on the
    // claimed, connected button: the delegated listener runs it); a module-scope element's
    // listener runs it before any render, and `flush()` commits the write before the
    // hydration (standing in for any async gap before `hydrate`). Solid 2.0.4 hydrates the
    // same DOM under both forms: a write pending at the hydration commits after it (`.map`
    // makes the rows again, `<For>` keeps them), and a write committed before it makes both
    // forms create their rows anew (`reused 2/4`, where an unwritten seed the builds hold
    // apart is adopted: `list-import`). Only the nodes reused differ (the fix's purpose).
    Twin {
        name: "review-ref-click",
        callback: "(x) => <li>{typeof x === \"string\" && x}</li>",
        offered: true,
        app: "export const App = () => <><button ref={(el) => el.click()} onClick={() => setRows([\"c\", ...rows()])}>+</button><ul>@LIST@</ul></>;\n",
        ..BASE
    },
    Twin {
        name: "review-module-click",
        setup: "import { flush } from \"solid-js\";\nconst early = <button onPing={() => { setRows([\"s\", \"t\"]); }}>e</button>;\nconst ev = early.ownerDocument?.createEvent?.(\"Event\");\nif (ev) { ev.initEvent(\"ping\"); early.dispatchEvent(ev); }\nflush();\n",
        callback: "(x) => <li>{typeof x === \"string\" && x}</li>",
        offered: true,
        ..BASE
    },
    // Kept: a Solid accessor's read and primitives only, over a literal seed written by a
    // native element's handler written in place.
    Twin {
        name: "fix-kept",
        setup: "const [sel] = createSignal(\"a\");\n",
        callback: "(x) => <li class={sel() === x ? \"on\" : \"\"}>{typeof x === \"string\" && x}</li>",
        offered: true,
        ..BASE
    },
    // Kept: the same list's items in an attribute, through a filter of its own.
    Twin {
        name: "fix-kept-filter",
        callback: "(x) => <li title={typeof x === \"string\" ? x : \"\"}>-</li>",
        offered: true,
        receiver: "[...rows()].filter((x) => x !== \"z\")",
        ..BASE
    },
];

fn rule(source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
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
    let check = solid_check::rule(RULE).unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn rows_that_tell_the_forms_apart() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("prefer-for-232");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut failures = Vec::new();
    // Each twin's sides as the rule reads them, then per build ([client, server]) where the
    // builds differ.
    let module = |twin: &Twin, declared: &str, fixed: bool| {
        let child = if fixed {
            format!(
                "<For each={{{}}}>{{{}}}</For>",
                twin.receiver, twin.callback
            )
        } else {
            format!("{{{}.map({})}}", twin.receiver, twin.callback)
        };
        format!(
            "{PRELUDE}{declared}{}{}",
            twin.setup,
            twin.app.replace("@LIST@", &child)
        )
    };
    let sides: Vec<(String, String)> = TWINS
        .iter()
        .map(|twin| {
            (
                module(twin, twin.list, false),
                module(twin, twin.list, true),
            )
        })
        .collect();
    for (twin, (once, fixed)) in TWINS.iter().zip(&sides) {
        match rule(once).as_slice() {
            [found] if twin.offered => {
                if found.suggestions.len() != 1 || found.suggestions[0].apply(once) != *fixed {
                    failures.push(format!("{}: expected the fix: {found:#?}", twin.name));
                }
            }
            [found] if found.suggestions.is_empty() => {}
            found => failures.push(format!(
                "{}: expected a report, no fix: {found:#?}",
                twin.name
            )),
        }
    }
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 2,
        save_a: None,
        normalize_keys: true,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let input = |name: &str, source: &str| Input {
        path: dir.join(format!("{name}.tsx")),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let cases: Vec<CaseInput> = TWINS
        .iter()
        .zip(&sides)
        .map(|(twin, (once, fixed))| {
            let mut case = CaseInput::single(input(twin.name, once));
            case.variants = Some(match twin.builds {
                None => [[None, None], [Some(input(twin.name, fixed)), None]],
                Some([client, server]) => {
                    let build = |declared: &str, fixed: bool| {
                        Some(input(twin.name, &module(twin, declared, fixed)))
                    };
                    [
                        [build(client, false), build(server, false)],
                        [build(client, true), build(server, true)],
                    ]
                }
            });
            case
        })
        .collect();
    for (twin, result) in TWINS.iter().zip(run(&cases, &config)) {
        let name = twin.name;
        if result.crash.is_some() {
            failures.push(format!("{name}: crashed: {:?}", result.crash));
            continue;
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if result.stats["rendered"].as_bool() != Some(true) || logs.contains("\"error ") {
            failures.push(format!("{name}: did not render cleanly: {logs}"));
        }
        // One build's server and client from one source: a cross-build hydration (side A's
        // markup under side B's client) is not what a fix changes.
        let same_build: Vec<_> = result
            .differences
            .iter()
            .filter(|difference| {
                !difference.scenario.contains("A→B") && !difference.scenario.contains("B→A")
            })
            .collect();
        eprintln!(
            "{name}: {:?}",
            same_build
                .iter()
                .map(|difference| (
                    &difference.scenario,
                    &difference.category,
                    &difference.a,
                    &difference.b
                ))
                .collect::<Vec<_>>()
        );
        // What the fix changes by design: `<For>` keeps the rows (the runtime's own trace,
        // `order`; the nodes a hydration reuses, `hydration`). Anything else (the DOM, the
        // console) is behaviour.
        let behaviour: Vec<_> = same_build
            .iter()
            .filter(|difference| !matches!(difference.category.as_str(), "order" | "hydration"))
            .collect();
        if behaviour.is_empty() == !twin.offered {
            failures.push(format!(
                "{name}: expected {}, got {behaviour:#?}",
                if twin.offered {
                    "no difference but the rows kept"
                } else {
                    "a difference in behaviour"
                }
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
