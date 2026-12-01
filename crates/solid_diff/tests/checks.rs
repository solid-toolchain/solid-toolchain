//! The lint rules (`solidjs_compiler::check`, ARCHITECTURE.md D6) over every JSX input: the
//! in-repo ones (probes, Babel fixtures, pass fixtures, Solid's own tests and examples) and the
//! fetched corpus when present.
//!
//! - **Golden.** Every diagnostic on an in-repo input is listed in `checks.golden` (`path:line:
//!   column rule`), each one reviewed as genuine: a new one is either a real finding to add or a
//!   false positive to fix (`SOLID_DIFF_UPDATE_CHECKS=1` rewrites the file).
//! - **Fixes.** Every suggestion, on every input, applied: the result compiles (DOM) when the
//!   input did, and the rule reports one diagnostic fewer.
//! - **Transform.** A compile with every rule on prints exactly what a compile without them
//!   prints, and reports the same rule diagnostics as `check` (the whole harness also runs with
//!   `solid-diff --checks`).
//!
//! `SOLID_DIFF_CHECKS_REPORT=<file>` writes every diagnostic (the corpus's too) to a file.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use solid_diff::{Input, InputKind};
use solidjs_compiler::{
    CheckOptions, CheckRule, CompileOptions, Diagnostic, Severity, check, check_rules, compile,
};

fn inputs() -> Vec<Input> {
    solid_diff::inputs::discover()
        .into_iter()
        .filter(|input| input.kind == InputKind::Jsx)
        .collect()
}

fn compile_options(input: &Input) -> CompileOptions {
    CompileOptions {
        filename: Some(input.filename.clone()),
        ..CompileOptions::default()
    }
}

fn is_rule(diagnostic: &Diagnostic) -> bool {
    check_rules().iter().any(|rule| rule.id == diagnostic.code)
}

fn rule_diagnostics(source: &str, options: &CompileOptions) -> Option<Vec<Diagnostic>> {
    let options = CheckOptions {
        compile: options.clone(),
        rules: None,
    };
    check(source, &options)
        .ok()
        .map(|diagnostics| diagnostics.into_iter().filter(is_rule).collect())
}

fn line_column(source: &str, offset: u32) -> (usize, usize) {
    let before = &source[..offset as usize];
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |index| index + 1) + 1;
    (line, column)
}

#[test]
fn rules_over_every_input() {
    let inputs = inputs();
    let mut golden = String::new();
    let mut report = String::new();
    let mut counts: BTreeMap<(&'static str, String), usize> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut fixes = 0;
    for input in &inputs {
        let options = compile_options(input);
        let Some(diagnostics) = rule_diagnostics(&input.source, &options) else {
            continue;
        };
        let group = if input.in_corpus() { "corpus" } else { "repo" };
        for diagnostic in &diagnostics {
            let (line, column) = line_column(&input.source, diagnostic.start);
            let location = format!("{}:{line}:{column} {}", input.key(), diagnostic.code);
            if !input.in_corpus() {
                golden.push_str(&location);
                golden.push('\n');
            }
            let _ = writeln!(
                report,
                "{location}\n  {}\n  > {}",
                diagnostic.message,
                input.source[diagnostic.start as usize..diagnostic.end as usize]
                    .lines()
                    .next()
                    .unwrap_or("")
            );
            *counts.entry((group, diagnostic.code.clone())).or_default() += 1;
        }
        // Every fix compiles and removes one diagnostic of its rule.
        let compiled = compile(&input.source, &options).is_ok();
        for diagnostic in &diagnostics {
            for suggestion in &diagnostic.suggestions {
                fixes += 1;
                let fixed = suggestion.apply(&input.source);
                if compiled && let Err(error) = compile(&fixed, &options) {
                    failures.push(format!(
                        "{}: fix `{}` of {} does not compile: {}",
                        input.key(),
                        suggestion.message,
                        diagnostic.code,
                        error.message()
                    ));
                    continue;
                }
                let count = |diagnostics: &[Diagnostic]| {
                    diagnostics
                        .iter()
                        .filter(|other| other.code == diagnostic.code)
                        .count()
                };
                let after = rule_diagnostics(&fixed, &options).unwrap_or_default();
                if count(&after) >= count(&diagnostics) {
                    failures.push(format!(
                        "{}: fix `{}` of {} at {} leaves the rule as many diagnostics",
                        input.key(),
                        suggestion.message,
                        diagnostic.code,
                        diagnostic.start
                    ));
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("SOLID_DIFF_CHECKS_REPORT") {
        std::fs::write(path, &report).expect("write the report");
    }
    eprintln!(
        "{} inputs, {fixes} fixes applied; diagnostics: {counts:#?}",
        inputs.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("checks.golden");
    if std::env::var_os("SOLID_DIFF_UPDATE_CHECKS").is_some() {
        std::fs::write(&path, &golden).expect("write checks.golden");
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        expected == golden,
        "the rules' diagnostics on the in-repo inputs moved (review them; SOLID_DIFF_UPDATE_CHECKS=1 rewrites checks.golden):\n{}",
        diff(&expected, &golden)
    );
}

fn diff(expected: &str, actual: &str) -> String {
    let expected: std::collections::BTreeSet<&str> = expected.lines().collect();
    let actual: std::collections::BTreeSet<&str> = actual.lines().collect();
    let mut out = String::new();
    for line in expected.difference(&actual) {
        let _ = writeln!(out, "- {line}");
    }
    for line in actual.difference(&expected) {
        let _ = writeln!(out, "+ {line}");
    }
    out
}

#[test]
fn transform_is_the_same_with_checks() {
    let all: Vec<CheckRule> = check_rules()
        .iter()
        .map(|rule| CheckRule::new(rule.id, Severity::Warning))
        .collect();
    let mut checked = 0;
    for input in inputs().iter().filter(|input| !input.in_corpus()) {
        let options = CompileOptions {
            source_map: true,
            ..compile_options(input)
        };
        let with = CompileOptions {
            checks: all.clone(),
            ..options.clone()
        };
        match (
            compile(&input.source, &options),
            compile(&input.source, &with),
        ) {
            (Ok(plain), Ok(with)) => {
                assert_eq!(plain.code, with.code, "{}", input.key());
                assert_eq!(plain.source_map, with.source_map, "{}", input.key());
                let (rules, rest): (Vec<_>, Vec<_>) =
                    with.diagnostics.into_iter().partition(is_rule);
                assert_eq!(plain.diagnostics, rest, "{}", input.key());
                let expected = rule_diagnostics(&input.source, &options).unwrap_or_default();
                assert_eq!(rules, expected, "{}", input.key());
                checked += 1;
            }
            (Err(plain), Err(with)) => assert_eq!(plain, with, "{}", input.key()),
            (plain, with) => panic!("{}: {plain:?} against {with:?}", input.key()),
        }
    }
    assert!(checked > 1000, "{checked}");
}

#[test]
fn unknown_rule() {
    let options = CompileOptions {
        checks: vec![CheckRule::new("solid/nope", Severity::Warning)],
        ..CompileOptions::default()
    };
    let error = compile("const a = <i />;", &options).unwrap_err();
    assert_eq!(error.code(), Some("solid/configuration"));
    assert!(
        error.message().contains("solid/nope"),
        "{}",
        error.message()
    );
}
