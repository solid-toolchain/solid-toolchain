//! `solid/components-return-once` in code that never runs (#260, ruling M), under Solid 2.0.4.
//!
//! The rule's dead forms and their twins a token apart (`DEAD_FORMS`, shared with the rule's
//! tests: `solid_check/tests/support/cro_dead_forms.rs`), each with the bank's reach markers
//! (`bank::instrument`: `__reach_site = 1` right before the reported `return`, `__reach_host = 1`
//! at the module's end), run in the client DOM, SSR, hydratable SSR and hydration, production
//! and development. Each dead form the rule leaves silent never reaches the return, each twin the
//! rule reports reaches it in every run. Then the forms still reported, which no fact proves
//! dead in both builds (their runs recorded: never, or in one build only).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, Build, CaseInput, Config, run_in};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

#[path = "../../solid_check/tests/support/cro_dead_forms.rs"]
mod cro_dead_forms;
use cro_dead_forms::{DEAD_FORMS, STILL_REPORTED, dead_form_probe};

const RULE: &str = "solid/components-return-once";

/// The rule on `source`, a TSX module compiled for the DOM, with no type layer.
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

/// `source` on both sides, as one case.
fn case(name: &str, source: &str) -> CaseInput {
    let input = || Input {
        path: format!("components-return-once/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input());
    case.variants = Some([[None, None], [Some(input()), None]]);
    case
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dead_forms_never_return() {
    // (probe, reported, the return's runs per scenario: client, SSR, hydratable SSR,
    // hydration).
    let mut probes: Vec<(String, bool, [bool; 4])> = Vec::new();
    for (dead, twin) in DEAD_FORMS {
        probes.push((dead_form_probe(*dead), false, [false; 4]));
        probes.push((dead_form_probe(*twin), true, [true; 4]));
    }
    for (form, runs) in STILL_REPORTED {
        probes.push((dead_form_probe(*form), true, *runs));
    }

    let mut failures = Vec::new();
    for (source, reported, _) in &probes {
        let plain = source.replace("    SITE\n", "").replace("HOST\n", "");
        if rule(&plain).is_empty() == *reported {
            failures.push(format!(
                "the rule reports it: {}, the probe says {reported}\n{plain}",
                !reported
            ));
        }
    }
    let cases: Vec<CaseInput> = probes
        .iter()
        .enumerate()
        .map(|(at, (source, ..))| {
            let marked = solid_equiv::bank::instrument(
                &source
                    .replace("SITE", "__reach_site = 1;")
                    .replace("HOST", "__reach_host = 1;"),
            );
            case(&format!("dead-{at}"), &marked)
        })
        .collect();
    for (build, spec) in [
        (Build::Production, "ours"),
        (Build::Development, "ours+dev=true"),
    ] {
        let backend = Backend::parse(spec).unwrap();
        let config = Config {
            a: &backend,
            b: &backend,
            threads: 3,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        for ((source, _, expected), result) in probes.iter().zip(run_in(&cases, &config, build)) {
            let logs = result.logs.as_ref().and_then(|logs| logs.as_object());
            let Some(logs) = logs.filter(|_| result.crash.is_none()) else {
                failures.push(format!("{build:?}: no runs ({:?})\n{source}", result.crash));
                continue;
            };
            let mut runs = 0;
            for (run, entries) in logs.iter().filter(|(run, _)| run.contains(" a:")) {
                let reach = entries
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.as_str()?.strip_prefix("order log reach "))
                    .next()
                    .unwrap_or("none");
                let scenario = ["a:dom ", "a:ssr ", "a:ssrH ", "a:domH "]
                    .iter()
                    .position(|scenario| run.contains(scenario));
                let Some(scenario) = scenario else {
                    failures.push(format!("{build:?} {run}: an unknown run"));
                    continue;
                };
                runs += 1;
                if reach.ends_with("site=1") != expected[scenario] {
                    failures.push(format!(
                        "{build:?} {run}: {reach}, the probe says {}\n{source}",
                        expected[scenario]
                    ));
                }
            }
            if runs != 5 {
                failures.push(format!("{build:?}: {runs} runs, not 5\n{source}"));
            }
        }
    }
    eprintln!("components-return-once dead forms: {} probes", probes.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #346: a listener another module's code dispatches to before the first render settles. The
/// early return (side A) against the condition moved into JSX (side B, the fix's form), on the
/// first render alone (the fix check's contract, `FixRun::first_render`), with the clicking
/// module (`solid_fuzz/fixes/components-return-once-foreign/clicker.tsx`) loaded from disk:
/// where the click reaches the listener (an imported child inside its element; a helper handed
/// it; a component given it as children) the first render settles differently, so the rule
/// withholds the fix; where the clicking child is the element's sibling, the click bubbles past
/// it and the two settle alike: the rule keeps the fix.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_listener_foreign_code_dispatches_to_settles_otherwise() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../solid_fuzz/fixes");
    let head = "import { createSignal } from \"solid-js\";\nimport { Clicker, clickLater, Presser } from \"./components-return-once-foreign/clicker\";\nexport function App() {\n  const [s, setS] = createSignal(false);\n";
    // (name, the returned element with `NO` for where the condition's `<b>` goes, whether
    // the rule keeps the fix, whether the two sides settle alike)
    let probes = [
        (
            "bubble",
            "<b onClick={() => setS(true)}>no<Clicker /></b>",
            false,
            false,
        ),
        (
            "handed",
            "<b ref={(el) => clickLater(el)} onClick={() => setS(true)}>no</b>",
            false,
            false,
        ),
        (
            "holder",
            "<Presser><b onClick={() => setS(true)}>no</b></Presser>",
            false,
            false,
        ),
        (
            "sibling",
            "<div><b onClick={() => setS(true)}>no</b><Clicker /></div>",
            true,
            true,
        ),
    ];
    let mut failures = Vec::new();
    let mut cases = Vec::new();
    for (name, element, fixed, _) in &probes {
        let early = format!("{head}  if (s()) return <i>yes</i>;\n  return {element};\n}}\n");
        let inline = format!("{head}  return <>{{s() ? <i>yes</i> : {element}}}</>;\n}}\n");
        let found = rule(&early);
        if found.len() != 1 || found[0].suggestions.is_empty() == *fixed {
            failures.push(format!("{name}: the rule's fixes: {found:#?}"));
        }
        let input = |source: &str| Input {
            path: dir.join(format!("equiv-346-{name}.tsx")),
            filename: format!("equiv-346-{name}.tsx"),
            source: source.to_owned(),
            kind: InputKind::Jsx,
        };
        let mut case = CaseInput::single(input(&early));
        case.variants = Some([[None, None], [Some(input(&inline)), None]]);
        cases.push(case);
    }
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 2,
        save_a: None,
        normalize_keys: true,
        fix_check: Some(solid_equiv::FixRun {
            first_render: true,
            cases: Vec::new(),
        }),
        dump: true,
        progress: false,
    };
    for ((name, _, _, alike), result) in
        probes
            .iter()
            .zip(run_in(&cases, &config, Build::Production))
    {
        if result.crash.is_some() {
            failures.push(format!("{name}: crashed: {:?}", result.crash));
            continue;
        }
        let client = result
            .differences
            .iter()
            .any(|difference| difference.category == "dom");
        eprintln!(
            "{name}: {:?}",
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        if client == *alike || (*alike && !result.differences.is_empty()) {
            failures.push(format!(
                "{name}: expected {}, got {:#?}",
                if *alike {
                    "no difference"
                } else {
                    "a different DOM"
                },
                result.differences
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
