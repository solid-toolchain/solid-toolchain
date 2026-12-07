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
