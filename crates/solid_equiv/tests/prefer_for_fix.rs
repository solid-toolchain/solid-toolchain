//! `solid/prefer-for`'s `.map` → `<For>` fix against Solid 2.0.4 (#232): where the row's code
//! can tell the two forms apart after an update, the rule reports the list and withholds the
//! fix; where it offers the fix, the fixed module behaves the same.
//!
//! Each twin is one module written twice: side A maps the list with `.map`, side B is the
//! fix written out (`<For each={…}>{callback}</For>`). Both write the list once from a timer
//! after the first render (a third item: `.map` makes every row again, `<For>` keeps the two
//! rows it has and makes one). The harness renders each side in the client and on the server,
//! and hydrates each side's server markup with its own client.
//!
//! - **Withheld** (the rule reports, no fix): the sides differ, in what they log or in the
//!   DOM: a call in a tracked slot (the issue's `console.log` row), a value converted per run
//!   (an object's `toString`, a `using` resource's `Symbol.toPrimitive` after its disposal),
//!   a value the server's build renders apart (`isServer`, under hydration), a patched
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

/// The list, written once after the first render settles.
const PRELUDE: &str = "import { createSignal, For } from \"solid-js\";\nconst [rows, setRows] = createSignal([\"a\", \"b\"]);\nsetTimeout(() => setRows([\"a\", \"b\", \"c\"]));\n";

struct Twin {
    name: &'static str,
    /// Module code before the component.
    setup: &'static str,
    /// The callback, `(x) => <li …/>`.
    callback: &'static str,
    /// Whether the rule offers the fix (side B is then exactly its fix).
    offered: bool,
}

const TWINS: &[Twin] = &[
    // The issue's row: a call in a tracked slot runs per remake under `.map`, once per row
    // under `<For>`.
    Twin {
        name: "console-log",
        setup: "",
        callback: "(item) => <li title={(console.log(\"row\", item), item)}>{item}</li>",
        offered: false,
    },
    // An object converted in a tracked slot: `.map` converts it again for every row it makes.
    Twin {
        name: "to-string",
        setup: "let n = 0;\nconst tag = { toString() { n += 1; return \"t\" + n; } };\n",
        callback: "(x) => <li data-tag={tag}>-</li>",
        offered: false,
    },
    // The issue's second comment: a `using` resource whose disposer changes what
    // `Symbol.toPrimitive` returns, disposed before one more item is added.
    Twin {
        name: "using-resource",
        setup: "let state = \"open\";\nlet release;\nconst gate = new Promise((done) => { release = done; });\nasync function hold() {\n  using resource = { [Symbol.dispose]() { state = \"closed\"; }, [Symbol.toPrimitive]() { return state; } };\n  globalThis.__resource = resource;\n  await gate;\n}\nconst held = hold();\nconst resource = globalThis.__resource;\nsetTimeout(() => { release(); held.then(() => setRows([\"a\", \"b\", \"c\", \"d\"])); });\n",
        callback: "(x) => <li data-resource={resource}>-</li>",
        offered: false,
    },
    // Under hydration: `<For>` keeps the rows the server rendered with its value.
    Twin {
        name: "is-server",
        setup: "import { isServer } from \"@solidjs/web\";\n",
        callback: "(x) => <li title={isServer ? \"s\" : \"c\"}>-</li>",
        offered: false,
    },
    // A patched built-in the runtime calls: `<For>` makes other calls than `.map`'s run.
    Twin {
        name: "patched-push",
        setup: "const A = Array.prototype;\nconst push = A.__push || (A.__push = A.push);\nlet pushes = 0;\nA.push = function (...a) { pushes++; return push.apply(this, a); };\nsetTimeout(() => console.log(\"pushes\", pushes), 5);\n",
        callback: "(x) => <li>{typeof x === \"string\" && x}</li>",
        offered: false,
    },
    // Review (opus-232): a getter read in a slot the compiler wraps (tracked or not), a
    // statement in the callback, a `ref`, a user component's body: each runs per remake under
    // `.map`, once per row under `<For>`.
    Twin {
        name: "review-getter",
        setup: "const [sel] = createSignal(\"a\");\nconst o = { get v() { console.log(\"get\"); return \"a\"; } };\n",
        callback: "(x) => <li class={sel() === o.v ? \"on\" : \"\"}>-</li>",
        offered: false,
    },
    Twin {
        name: "review-body",
        setup: "const o = { get v() { console.log(\"get\"); return \"a\"; } };\n",
        callback: "(x) => { const t = o.v; return <li title={t === \"a\" ? \"y\" : \"n\"}>-</li>; }",
        offered: false,
    },
    Twin {
        name: "review-ref",
        setup: "",
        callback: "(x) => <li ref={(el) => console.log(\"ref\")}>-</li>",
        offered: false,
    },
    Twin {
        name: "review-component",
        setup: "function Row() { console.log(\"row\"); return <span>r</span>; }\n",
        callback: "(x) => <li><Row /></li>",
        offered: false,
    },
    Twin {
        name: "review-untracked-member",
        setup: "const o = { get v() { console.log(\"get\"); return \"a\"; } };\n",
        callback: "(x) => <li title={o.v === \"a\" ? \"y\" : \"n\"}>-</li>",
        offered: false,
    },
    // Kept: a Solid accessor's read and primitives only.
    Twin {
        name: "fix-kept",
        setup: "const [sel] = createSignal(\"a\");\n",
        callback: "(x) => <li class={sel() === x ? \"on\" : \"\"}>{typeof x === \"string\" && x}</li>",
        offered: true,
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
    let sides: Vec<(String, String)> = TWINS
        .iter()
        .map(|twin| {
            let module = |list: String| {
                format!(
                    "{PRELUDE}{}export const App = () => <ul>{list}</ul>;\n",
                    twin.setup
                )
            };
            (
                module(format!("{{[...rows()].map({})}}", twin.callback)),
                module(format!(
                    "<For each={{[...rows()]}}>{{{}}}</For>",
                    twin.callback
                )),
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
            case.variants = Some([[None, None], [Some(input(twin.name, fixed)), None]]);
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
