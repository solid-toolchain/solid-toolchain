//! `solid/prefer-for`'s lists that never change (recall-map §3) against Solid 2.0.4: a list
//! made from a member of a literal list's row (`Array.from({ length: item.lines })` inside
//! `ITEMS.map((item) => …)`, the ark toc examples), and a `.map` over a `const` snapshot of a
//! plain signal (`const inv = list()`, triage B's `b.tsx:11`), each rendered by this compiler with
//! their controls.
//!
//! Each probe's module writes its sources once, from a timer, after the first render settles,
//! having kept the rows it rendered (every `<li>` and `<i>`); a second timer logs whether every
//! one of them is still in the document (`kept true`): `.map` re-run re-creates every row, so a
//! child that re-runs logs `kept false`.
//!
//! - **Silent**: the rule reports nothing, and the client keeps every row through the writes
//!   (an unrelated signal, the snapshot's own signal, a store record a literal list holds):
//!   `.map` runs once, as `<For>` would.
//! - **Reported**: the rule reports the list, and the client re-creates its rows (a store's row,
//!   a store's array spread): the twins the facts must keep apart from the silent shapes.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, Build, CaseInput, Config, run_in};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    /// Not reported; every row kept.
    Silent,
    /// Reported (this many reports); rows re-created.
    Reported(usize),
}

use Expect::{Reported, Silent};

struct Probe {
    name: &'static str,
    /// Module code: the sources, `write` (the writes), and `App`.
    body: &'static str,
    expect: Expect,
}

const PRELUDE: &str = r#"import { createSignal, createStore } from "solid-js";
import { log } from "solid-equiv";
const [t, setT] = createSignal(0);
const [st, setSt] = createStore({ list: [1, 2], row: { lines: 2 } });
let first;
setTimeout(() => {
  first = [...document.querySelectorAll("li, i")];
  write();
});
setTimeout(() => {
  if (first && first.length > 0) log("kept " + first.every((node) => node.isConnected));
}, 5);
"#;

const PROBES: &[Probe] = &[
    // recall-map/fp1.jsx: the ark toc shape.
    Probe {
        name: "literal-row",
        body: "const items = [{ lines: 2 }, { lines: 3 }];\nconst write = () => setT(1);\nexport const App = () => <div><b>{t()}</b>{items.map((item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>)}</div>;",
        expect: Silent,
    },
    Probe {
        name: "literal-row-function-and-index",
        body: "const items = [{ lines: 2, label: \"a\" }];\nconst write = () => setT(1);\nexport const App = () => <div><b>{t()}</b>{items.map(function (row, i) { return <ol data-i={i}>{Array.from({ length: row.lines }).map(() => <li>{row.label}</li>)}{[row.lines, row.label].map((v) => <i>{v}</i>)}</ol>; })}</div>;",
        expect: Silent,
    },
    // Triage B's `b.tsx:11`: the snapshot's own signal written, and another.
    Probe {
        name: "signal-snapshot",
        body: "const [l, setL] = createSignal([1, 2]);\nconst write = () => { setT(1); setL((p) => [...p, 3]); };\nfunction Inv() { const inv = l(); return <p><b>{t()}</b>{inv.map((x) => <i>{x}</i>)}</p>; }\nexport const App = () => <Inv />;",
        expect: Silent,
    },
    // A literal list of a store's record, only mapped: the list never changes, its rows read
    // in their own JSX.
    Probe {
        name: "literal-list-of-store-records",
        body: "const items = [st.row, { lines: 1 }];\nconst write = () => { setT(1); setSt((d) => { d.row.lines = 3; }); };\nexport const App = () => <div><b>{t()}</b>{items.map((item) => <i>{item.lines}</i>)}</div>;",
        expect: Silent,
    },
    // Twins: the row a store's (the inner list re-runs; the outer, a literal list, does not),
    // the list a store's array.
    Probe {
        name: "store-row",
        body: "const items = [st.row];\nconst write = () => setSt((d) => { d.row.lines = 3; });\nexport const App = () => <div>{items.map((item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>)}</div>;",
        expect: Reported(1),
    },
    // Review: a getter installed on the rows' prototype through `row.__proto__`, read through
    // a key the records lack: the inner list re-runs.
    Probe {
        name: "row-prototype-getter",
        body: "const items = [{ lines: 2 }];\nconst write = () => setT(1);\nexport const App = () => <div>{items.map((item) => { Object.defineProperty(item.__proto__, \"more\", { get: () => t() + 2, configurable: true }); return <ul>{Array.from({ length: item.more }).map(() => <li />)}</ul>; })}</div>;",
        expect: Reported(1),
    },
    Probe {
        name: "store-array",
        body: "const write = () => setSt((d) => { d.list.push(3); });\nfunction Inv() { return <p>{[...st.list].map((x) => <i>{x}</i>)}</p>; }\nexport const App = () => <Inv />;",
        expect: Reported(1),
    },
];

fn rule(source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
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
    let check = solid_check::rule("solid/prefer-for").unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    )
}

fn input(name: &str, source: &str) -> CaseInput {
    CaseInput::single(Input {
        path: format!("prefer-for-rows/{name}.jsx").into(),
        filename: format!("{name}.jsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    })
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn rows_that_never_change_are_kept() {
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let sources: Vec<String> = PROBES
        .iter()
        .map(|probe| format!("{PRELUDE}{}\n", probe.body))
        .collect();
    let inputs: Vec<CaseInput> = PROBES
        .iter()
        .zip(&sources)
        .map(|(probe, source)| input(probe.name, source))
        .collect();
    let results = run_in(&inputs, &config, Build::Production);
    let mut failures = Vec::new();
    for ((probe, source), result) in PROBES.iter().zip(&sources).zip(&results) {
        let name = probe.name;
        let reports = rule(source).len();
        let expected = match probe.expect {
            Silent => 0,
            Reported(n) => n,
        };
        if reports != expected {
            failures.push(format!("{name}: {reports} reports, expected {expected}"));
        }
        if result.crashed() {
            failures.push(format!("{name}: crashed: {:?}", result.crash));
            continue;
        }
        let logs = result.logs.as_ref();
        let kept: Vec<&str> = logs
            .and_then(|logs| logs.as_object())
            .into_iter()
            .flatten()
            .filter(|(run, _)| run.starts_with("client a:"))
            .flat_map(|(_, lines)| lines.as_array().into_iter().flatten())
            .filter_map(|line| line.as_str())
            .filter(|line| line.contains("kept "))
            .collect();
        let want = match probe.expect {
            Silent => "kept true",
            Reported(_) => "kept false",
        };
        if kept.is_empty() || !kept.iter().all(|line| line.contains(want)) {
            failures.push(format!(
                "{name}: expected {want}, the client logged {kept:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
