//! `solid/validate-jsx-nesting` against Solid 2.0.4. The rule renames the compiler's template
//! verdict, so a probe it reports is one every web compile refuses (nothing to run), and a probe
//! it leaves alone that compiles is run: the fresh client (DOM), and the hydrating client over
//! the server's markup as jsdom's parser (parse5) builds it. Each silent probe's native tree is
//! logged as tags; the test holds what the probe says of it:
//!
//! - **kept**: the client tree, the server's markup and the hydrated tree hold the nesting as
//!   written (the `<div>` inside the `<p>`, ...);
//! - **moved**: the server's parser moves an inserted element (`<p>{c && <div/>}</p>`), each
//!   template being valid: a documented miss (the rule renames template verdicts only).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};

/// What a probe shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    /// Reported: every web compile refuses it.
    Reported,
    /// Silent: compiles, and every run keeps `needle` (the nesting as written, as tags).
    Kept(&'static str),
    /// Silent: compiles, the client keeps `needle`, the server's parsed markup does not.
    Moved(&'static str),
    /// Reported in every web mode though every compile accepts it (an attribute the compile's
    /// validator drops decides the parse): the run throws, or neither the client nor the
    /// server's parsed markup keeps `needle`.
    Rebuilt(&'static str),
}

use Expect::{Kept, Moved, Rebuilt, Reported};

const PROBES: &[(&str, Expect)] = &[
    ("const Inner = () => <p><div>x</div></p>;", Reported),
    (
        "const Inner = () => <a href=\"/\"><span><a href=\"/b\">y</a></span></a>;",
        Reported,
    ),
    (
        "const Inner = () => <table><tr><td>1</td></tr></table>;",
        Reported,
    ),
    (
        "const Inner = () => <ul><li>a<li>b</li></li></ul>;",
        Reported,
    ),
    // C10a (#92): `@jsxImportSource @solidjs/web` names Solid's runtime, whose transform reads
    // no pragma: it refuses the template all the same.
    (
        "/** @jsxImportSource @solidjs/web */\nconst Inner = () => <p><div>x</div></p>;",
        Reported,
    ),
    // Inserted: each template valid; the client inserts as written, the server's parser moves it.
    (
        "const c = () => true;\nconst Inner = () => <p>{c() && <div>ins</div>}</p>;",
        Moved("<p><div>"),
    ),
    // Dead or shadowed inserts (sol-pr26 P1 2): never rendered.
    (
        "const Inner = () => <p>{false && <div>Dead</div>}<b>k</b></p>;",
        Kept("<p><b>"),
    ),
    (
        "const Inner = () => <p>{true ? \"Live\" : <div>Dead</div>}<b>k</b></p>;",
        Kept("<p><b>"),
    ),
    // Through a component: the component's template is its own.
    (
        "const C = (p) => <span>{p.children}</span>;\nconst Inner = () => <p><C><b>x</b></C></p>;",
        Kept("<p><span><b>"),
    ),
    // Valid nesting the rule must not touch.
    (
        "const Inner = () => <ul><li><p><b>x</b></p></li></ul>;",
        Kept("<ul><li><p><b>"),
    ),
    (
        "const Inner = () => <table><tbody><tr><td>1</td></tr></tbody></table>;",
        Kept("<table><tbody><tr><td>"),
    ),
    // The attributes that decide a parse (lane A, eslint-plugin-solid's invalid #15, #18, #19;
    // #23 is refused by every compile).
    (
        "const Inner = () => <math><annotation-xml Encoding=\"text/html\"><a href=\"/one\"><a href=\"/two\" /></a></annotation-xml></math>;",
        Rebuilt("<a><a>"),
    ),
    (
        "const Inner = () => <math><annotation-xml encoding=\"text/html\"><a href=\"/one\"><a href=\"/two\" /></a></annotation-xml></math>;",
        Rebuilt("<a><a>"),
    ),
    (
        "const Inner = () => <svg><font color=\"red\"><a href=\"/one\"><a href=\"/two\" /></a></font></svg>;",
        Rebuilt("<svg><font><a><a>"),
    ),
    (
        "const Inner = () => <math><annotation-xml><svg><title><a href=\"/one\"><a href=\"/two\" /></a></title></svg></annotation-xml></math>;",
        Reported,
    ),
    // Without the attribute: kept as written.
    (
        "const Inner = () => <math><annotation-xml><a href=\"/one\"><a href=\"/two\" /></a></annotation-xml></math>;",
        Kept("<annotation-xml><a><a>"),
    ),
    (
        "const Inner = () => <svg><font><a href=\"/one\"><a href=\"/two\" /></a></font></svg>;",
        Kept("<svg><font><a><a>"),
    ),
];

const HARNESS: &str = r#"
import { log } from "solid-equiv";
const __tags = (node) => node.nodeType === 1
  ? "<" + node.localName + ">" + [...node.childNodes].map(__tags).join("") + "</" + node.localName + ">"
  : "";
const __scan = (label) => {
  if (typeof document === "undefined") return;
  log(label + " " + JSON.stringify(__tags(document.body)));
};
export const App = () => {
  __scan("before");
  setTimeout(() => __scan("after"));
  return <Inner />;
};
"#;

fn source(probe: &str) -> String {
    format!("{probe}\n{HARNESS}")
}

fn input(name: &str, source: &str) -> Input {
    Input {
        path: format!("validate-jsx-nesting/{name}.jsx").into(),
        filename: format!("{name}.jsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    }
}

/// The rule's reports on `source` in a check-only host (`check`), in each web mode, and whether
/// every web compile refuses it.
fn rule(source: &str) -> (Vec<usize>, bool) {
    use solidjs_compiler::{CheckOptions, CheckRule, CompileOptions, Generate, Severity};
    let mut reports = Vec::new();
    let mut refused = true;
    for (generate, hydratable) in [
        (Generate::Dom, false),
        (Generate::Dom, true),
        (Generate::Ssr, false),
        (Generate::Ssr, true),
    ] {
        let options = CompileOptions {
            filename: Some("probe.jsx".to_owned()),
            generate,
            hydratable,
            ..CompileOptions::default()
        };
        refused &= solidjs_compiler::compile(source, &options)
            .is_err_and(|error| error.message().contains("The HTML provided is malformed"));
        let found = solidjs_compiler::check(
            source,
            &CheckOptions {
                compile: options,
                rules: Some(vec![CheckRule::new(
                    "solid/validate-jsx-nesting",
                    Severity::Error,
                )]),
            },
        )
        .map(|diagnostics| diagnostics.len())
        .unwrap_or(usize::MAX);
        reports.push(found);
    }
    (reports, refused)
}

/// The last tag tree a run logged under `label`.
fn scan(logs: &serde_json::Value, run: &str, label: &str) -> Option<String> {
    let (_, lines) = logs
        .as_object()?
        .iter()
        .find(|(name, _)| name.starts_with(run))?;
    let prefix = format!("order log {label} ");
    let line = lines
        .as_array()?
        .iter()
        .filter_map(|line| line.as_str())
        .filter_map(|line| line.strip_prefix(prefix.as_str()))
        .next_back()?;
    serde_json::from_str(line).ok()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_rule_agrees_with_the_runtime() {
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
    let mut failures = Vec::new();
    let mut runs = Vec::new();
    for (at, (probe, expect)) in PROBES.iter().enumerate() {
        let source = source(probe);
        let (reports, refused) = rule(&source);
        match expect {
            Reported => {
                if !refused || reports != [1, 1, 1, 1] {
                    failures.push(format!(
                        "{probe}: refused {refused}, reports per mode {reports:?}"
                    ));
                }
            }
            Rebuilt(_) => {
                if refused || reports != [1, 1, 1, 1] {
                    failures.push(format!(
                        "{probe}: refused {refused}, reports per mode {reports:?}"
                    ));
                }
                runs.push((
                    *probe,
                    *expect,
                    CaseInput::single(input(&format!("probe-{at}"), &source)),
                ));
            }
            Kept(_) | Moved(_) => {
                if refused || reports != [0, 0, 0, 0] {
                    failures.push(format!(
                        "{probe}: refused {refused}, reports per mode {reports:?}"
                    ));
                }
                runs.push((
                    *probe,
                    *expect,
                    CaseInput::single(input(&format!("probe-{at}"), &source)),
                ));
            }
        }
    }
    let cases: Vec<CaseInput> = runs.iter().map(|(_, _, case)| case.clone()).collect();
    for ((probe, expect, _), result) in runs.iter().zip(run(&cases, &config)) {
        if matches!(expect, Rebuilt(_)) && result.crashed() {
            eprintln!("{probe}\n  throws {:?}", result.crash);
            continue;
        }
        assert!(!result.crashed(), "{probe}: {:?}", result.crash);
        let Some(logs) = result.logs.as_ref() else {
            failures.push(format!("{probe}: no run"));
            continue;
        };
        let (Some(dom), Some(server), Some(hydrated)) = (
            scan(logs, "client a:dom", "after"),
            scan(logs, "hydrate a:domH", "before"),
            scan(logs, "hydrate a:domH", "after"),
        ) else {
            failures.push(format!("{probe}: no scan: {logs:#}"));
            continue;
        };
        let held = match expect {
            Kept(needle) => {
                dom.contains(needle) && server.contains(needle) && hydrated.contains(needle)
            }
            Moved(needle) => dom.contains(needle) && !server.contains(needle),
            Rebuilt(needle) => !dom.contains(needle) && !server.contains(needle),
            Reported => unreachable!(),
        };
        eprintln!("{probe}\n  dom {dom}\n  server {server}\n  hydrated {hydrated}");
        if !held {
            failures.push(format!(
                "{probe}: {expect:?}\n  dom {dom}\n  server {server}\n  hydrated {hydrated}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
