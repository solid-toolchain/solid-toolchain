//! A type-granted fix against Solid 2.0.4 (the T-gates of the adviser rulings of 2026-12-07 §4):
//! `solid/components-return-once`'s `<Show when={a}>b</Show>` for a final `return a && b`, offered
//! where the type layer proves `a` never `0`, `""`, `0n` or `NaN` (`CheckCx::never_blank_renders`).
//!
//! Each probe is a component module the rule reports, checked with every type question
//! answering yes (what tsrs answers for these shapes: `solid_types_tsrs`'s
//! `tests/components_return_once.rs` runs the same ones), so it offers both fixes: the
//! `<Show>` (granted) and the fragment `<>{a && b}</>` (always). The two fixed modules, with
//! the same harness appended (an `App` rendering the component, and a timer the harness fires
//! once the first render settles, writing the source `a` reads, or clicking what writes it),
//! run in the fresh client, the server and the client hydrating its own server's HTML, before
//! and after the write:
//!
//! - **Granted shapes** (`props.open: boolean` given a boolean signal, a `createSignal<boolean>`
//!   written a boolean `const`): the two fixes render the same, before and after the update.
//! - **The residual** (T6, documented in `docs/rules/listing/components-return-once.md`): a
//!   caller passing `any` (a database's `0`/`1` boolean) breaks the unseen-caller premise: the
//!   fragment renders `0`, the `<Show>` nothing. The sides differ, as documented.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::types::Answer;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Severity, SourceType, Suggestion};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

struct Probe {
    name: &'static str,
    /// The component module the rule checks.
    component: &'static str,
    /// Appended to both fixed modules: what renders the component and writes its source.
    harness: &'static str,
    /// Whether the two fixes render differently (the residual only).
    differ: bool,
}

const PROBES: &[Probe] = &[
    Probe {
        name: "prop-boolean-false-to-true",
        component: "export function A(props: { open: boolean }) {\n  return props.open && <b>shown</b>;\n}\n",
        harness: "import { createSignal } from \"solid-js\";\nconst [t, setT] = createSignal(false);\nsetTimeout(() => setT(true));\nexport const App = () => <div><A open={t()} />{t() ? \"NEW\" : \"OLD\"}</div>;\n",
        differ: false,
    },
    Probe {
        name: "prop-boolean-true-to-false",
        component: "export function A(props: { open: boolean }) {\n  return props.open && <b>shown</b>;\n}\n",
        harness: "import { createSignal } from \"solid-js\";\nconst [t, setT] = createSignal(true);\nsetTimeout(() => setT(false));\nexport const App = () => <div><A open={t()} />{t() ? \"OLD\" : \"NEW\"}</div>;\n",
        differ: false,
    },
    Probe {
        name: "signal-boolean-const",
        // Written at a user's click (a timer's write withholds every fix, #318): the harness
        // clicks once the first render settles.
        component: "import { createSignal } from \"solid-js\";\nconst [open, setOpen] = createSignal<boolean>(false);\nconst flag = 2 > 1;\nexport const Toggle = () => <button onClick={() => setOpen(flag)} />;\nexport function A() {\n  return open() && <b>shown NEW</b>;\n}\n",
        harness: "export const App = () => <div><A /><Toggle /></div>;\nsetTimeout(() => { if (typeof document !== \"undefined\") document.querySelector(\"button\")?.click(); });\n",
        differ: false,
    },
    // The residual: a caller passing `any` holding `0` (and then `1`).
    Probe {
        name: "residual-any-caller",
        component: "export function A(props: { open: boolean }) {\n  return props.open && <b>shown</b>;\n}\n",
        harness: "import { createSignal } from \"solid-js\";\nconst [t, setT] = createSignal<any>(0);\nsetTimeout(() => setT(1));\nexport const App = () => <div><A open={t()} />{t() ? \"NEW\" : \"OLD\"}</div>;\n",
        differ: true,
    },
];

/// The rule's suggestions on `source`, a TSX module compiled for the DOM, every type question
/// answering yes.
fn granted(source: &str) -> Vec<Suggestion> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        effect_wrapper: Known::Known(true),
        ..RenderConfig::UNKNOWN
    };
    // Solid 2.0.4's built-ins, which the compiler imports: `<Show>` resolves there.
    let built_ins: Vec<String> = [
        "For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic",
        "Errored",
    ]
    .iter()
    .map(|name| (*name).to_owned())
    .collect();
    let options = AnalysisOptions {
        built_ins: &built_ins,
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/components-return-once").unwrap();
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    let mut found = checked.diagnostics;
    for case in &checked.pending {
        found.extend(case.resolve(|_| Answer::Yes).iter().cloned());
    }
    found
        .into_iter()
        .flat_map(|found| found.suggestions)
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_granted_show_renders_as_the_fragment() {
    let mut failures = Vec::new();
    let mut cases = Vec::new();
    for probe in PROBES {
        let suggestions = granted(probe.component);
        let messages: Vec<&str> = suggestions.iter().map(|fix| fix.message.as_str()).collect();
        if messages != ["Render it with <Show>", "Wrap the condition in a fragment"] {
            failures.push(format!("{}: suggestions {messages:?}", probe.name));
            continue;
        }
        let show = format!("{}{}", suggestions[0].apply(probe.component), probe.harness);
        let fragment = format!("{}{}", suggestions[1].apply(probe.component), probe.harness);
        let input = |source: &str| Input {
            path: format!("type-grants/{}.tsx", probe.name).into(),
            filename: format!("{}.tsx", probe.name),
            source: source.to_owned(),
            kind: InputKind::Jsx,
        };
        let mut case = CaseInput::single(input(&fragment));
        case.variants = Some([[None, None], [Some(input(&show)), None]]);
        cases.push(case);
    }
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: true,
        fix_check: None,
        dump: true,
        progress: false,
    };
    for (probe, result) in PROBES.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{}: crashed: {:?}", probe.name, result.crash));
            continue;
        }
        if result.stats["rendered"].as_bool() != Some(true) {
            failures.push(format!(
                "{}: nothing rendered: {}",
                probe.name, result.stats
            ));
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if !logs.contains("NEW") {
            failures.push(format!("{}: the write never showed: {logs}", probe.name));
        }
        if logs.contains("\"error ") {
            failures.push(format!("{}: logged an error: {logs}", probe.name));
        }
        let differences: Vec<_> = result
            .differences
            .iter()
            .map(|difference| {
                (
                    difference.scenario.clone(),
                    difference.category.clone(),
                    difference.digest.clone(),
                )
            })
            .collect();
        let dom = differences.iter().any(|(_, category, _)| category == "dom");
        if probe.differ != dom || (!probe.differ && !differences.is_empty()) {
            failures.push(format!(
                "{}: expected {}, got {differences:#?}",
                probe.name,
                if probe.differ {
                    "a different DOM"
                } else {
                    "no difference"
                }
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
