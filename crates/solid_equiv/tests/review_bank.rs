//! The review bank (`solid_equiv::bank`): its shapes calibrated against Solid 2.0.4, its gates
//! shown to fail what they must, and a worked example on a merged rule.
//!
//! - `every_shape_is_calibrated`: every shape of the library on two rule-independent snippets
//!   whose site writes a rendered signal (from a timer a component starts, from a click
//!   handler). Each shape's dead form shows no difference in either build and the reach gate
//!   holds (the code around the site ran, the site ran exactly when the shape says); each
//!   snippet's twin (the site as written) and each shape's live form (`expect-diff`) differ.
//! - `a_disabled_wrapper_is_caught`, `the_reach_gate_fails_a_marker_that_never_logs`: the
//!   bank cannot pass vacuously. A shape with its transformation turned off differs as its twin
//!   does and fails the reach gate; a probe that says its site ran when it did not, or whose
//!   markers never log, fails the gate.
//! - The worked example, `solid/no-write-in-pure-computation` (the reporting controls `c1
//!   memo` and `c0 div` of `tests/pure_writes.rs`, made to render the written signal): the rule
//!   reports each twin's site and is silent on its site under every S1, S2, S3, S8 and S9 shape
//!   (`the_rule_is_silent_under_the_shapes`, no Node needed), and it is said for which shapes
//!   the rule reports the live carrier (only there does its silence say something about the
//!   shape); the runtime agrees (each dead form shows no difference, and the reach gate holds)
//!   and each twin, the snippet's and each shape's live form, differs: the write lands in
//!   production, and throws `REACTIVE_WRITE_IN_OWNED_SCOPE` in development
//!   (`the_runtime_agrees_with_the_rule_under_the_shapes`).
//! - The audit (`review_bank/audit.rs`): the bank wired to every behavioural rule, report-only
//!   (a rule's report in dead code is printed, never a failure; calibration and the reach gate
//!   fail hard).
//!
//! The harness's workers: `BANK_THREADS` (default 3).
//! The Node-backed tests need `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::bank::{self, At, Kind, Probe, Rewrite, Row, SHAPES, Shape, Snippet};
use solid_kernel::{Document, Severity};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Build, Host, RenderConfig};

/// The bank wired to every behavioural rule, report-only (`review_bank/audit.rs`).
#[path = "review_bank/audit.rs"]
mod audit;

/// The harness's worker count: `BANK_THREADS`, 3 by default (the bank shares the machine with
/// other gates; raise it where the machine is free).
fn threads() -> usize {
    std::env::var("BANK_THREADS")
        .ok()
        .and_then(|threads| threads.parse().ok())
        .filter(|&threads| threads > 0)
        .unwrap_or(3)
}

// ---- Calibration ---------------------------------------------------------------------------

/// A component starts a timer whose callback writes the signal the app renders.
const TIMER: Snippet = Snippet {
    element: Some("<Writer />"),
    gated: true,
    ..Snippet::new(
        "timer",
        r#"import { createSignal } from "solid-js";
const [n, setN] = createSignal(0);
const Writer = () => {
  setTimeout(() => {
    @SITE@
  });
  return <b>w</b>;
};
export const App = () => <p>{n()}<Writer /></p>;
"#,
        "setN(n() + 1);",
        At::Function,
    )
};

/// A click handler writes the signal the app renders (the harness clicks every element).
const HANDLER: Snippet = Snippet {
    writer: Some("<button"),
    gated: true,
    ..Snippet::new(
        "handler",
        r#"import { createSignal } from "solid-js";
const [n, setN] = createSignal(0);
export const App = () => (
  <p>
    {n()}
    <button onClick={() => { @SITE@ }}>w</button>
  </p>
);
"#,
        "setN(n() + 1);",
        At::Function,
    )
};

fn all_shapes() -> Vec<&'static Shape> {
    SHAPES.iter().collect()
}

fn assert_held(probes: &[Probe], failures: &[Vec<String>]) {
    let failed: Vec<&String> = failures.iter().flatten().collect();
    assert!(
        failed.is_empty(),
        "{}",
        failed
            .iter()
            .map(|failure| failure.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    eprintln!("{} probes held\n{}", probes.len(), bank::counts(probes));
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn every_shape_is_calibrated() {
    let probes: Vec<Probe> = [TIMER, HANDLER]
        .iter()
        .flat_map(|snippet| bank::probes(snippet, &all_shapes()))
        .collect();
    // Every shape of the library applies to one of the snippets.
    for shape in SHAPES {
        assert!(
            probes
                .iter()
                .any(|probe| probe.shape.is_some_and(|s| s.id == shape.id)),
            "{} is applied to no calibration snippet",
            shape.id
        );
    }
    let failures = bank::run(&probes, threads());
    assert_held(&probes, &failures);
}

/// `shape` (a statement shape) with its transformation turned off: its dead form is the slot
/// where the site stood, as written.
fn disabled(shape: &Shape) -> Shape {
    let Rewrite::Statement {
        live, in_function, ..
    } = shape.rewrite
    else {
        panic!("{}: not a statement shape", shape.id)
    };
    Shape {
        rewrite: Rewrite::Statement {
            dead: "@HOST@; @SLOT@",
            live,
            in_function,
        },
        ..*shape
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_disabled_wrapper_is_caught() {
    let off: &'static Shape = Box::leak(Box::new(disabled(bank::shape("if-false"))));
    let probes = bank::probes(&TIMER, &[off]);
    assert_eq!(
        probes.iter().map(|p| p.kind).collect::<Vec<_>>(),
        [Kind::Twin, Kind::Shaped, Kind::Live]
    );
    let failures = bank::run(&probes, threads());
    // The twins hold: the probe sees the site's difference, the carrier left live included.
    assert!(failures[0].is_empty(), "{:#?}", failures[0]);
    assert!(failures[2].is_empty(), "{:#?}", failures[2]);
    // The dead form, no longer dead, differs as its twins do, and the gate sees its site run.
    let joined = failures[1].join("\n");
    for build in ["Production", "Development"] {
        assert!(
            failures[1]
                .iter()
                .any(|f| f.contains(build) && f.contains("expected no difference")),
            "{joined}"
        );
        assert!(
            failures[1]
                .iter()
                .any(|f| f.contains(build) && f.contains("site=1, the probe says site=0")),
            "{joined}"
        );
    }
    eprintln!("caught:\n{joined}");
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_reach_gate_fails_a_marker_that_never_logs() {
    // A shape that says the site runs, where it never does.
    let lying: &'static Shape = Box::leak(Box::new(Shape {
        site_runs: true,
        ..*bank::shape("if-false")
    }));
    let mut probes = bank::probes(&TIMER, &[lying]);
    // A probe whose module carries no markers at all.
    let mut bare = probes[0].clone();
    bare.key = "timer/uninstrumented".to_owned();
    bare.a = TIMER.source.replacen("@SITE@", TIMER.site, 1);
    bare.b = TIMER.source.replacen("@SITE@", "", 1);
    probes.push(bare);
    let failures = bank::run(&probes, threads());
    assert!(failures[0].is_empty(), "{:#?}", failures[0]);
    assert!(failures[2].is_empty(), "{:#?}", failures[2]);
    // The dead form shows no difference: only the gate fails it.
    assert!(!failures[1].is_empty());
    assert!(
        failures[1]
            .iter()
            .all(|f| f.contains("reach gate") && f.contains("site=0, the probe says site=1")),
        "{:#?}",
        failures[1]
    );
    // The twin without markers differs, as it must, and fails the gate in every run: client
    // and hydration (twice a side), both sides, both builds.
    assert!(
        failures[3]
            .iter()
            .all(|f| f.contains("never logged its markers")),
        "{:#?}",
        failures[3]
    );
    assert_eq!(failures[3].len(), 2 * (1 + 2) * 2, "{:#?}", failures[3]);
    eprintln!(
        "caught:\n{}\n{}",
        failures[1].join("\n"),
        failures[3].join("\n")
    );
}

// ---- The worked example: solid/no-write-in-pure-computation --------------------------------

const RULE: &str = "solid/no-write-in-pure-computation";

/// `tests/pure_writes.rs`'s `c1 memo`: a write in a memo's computation, the signal rendered.
/// The module renders its component itself (an exported JSX value, the harness's root): the
/// rule leaves an exported component alone (another module may call it anywhere).
const MEMO: Snippet = Snippet {
    gated: true,
    ..Snippet::new(
        "c1-memo",
        r#"import { createSignal, createMemo } from "solid-js";
const [n, setN] = createSignal(0);
const App = () => {
  createMemo(() => {
    @SITE@
    return 1;
  });
  return <p>{n()}</p>;
};
export const view = <App />;
"#,
        "setN(1);",
        At::Function,
    )
};

/// `tests/pure_writes.rs`'s `c0 div`: a write in the body of a component a native element
/// holds, the signal rendered beside it (inside the `<div>`, before `<Bye />`, the rule is
/// silent: a missed report, allowed).
const COMPONENT: Snippet = Snippet {
    element: Some("<Bye />"),
    gated: true,
    ..Snippet::new(
        "c0-div",
        r#"import { createSignal } from "solid-js";
const [n, setN] = createSignal(0);
const Bye = () => {
  @SITE@
  return null;
};
const App = () => <div><Bye /></div>;
export const view = <><App /><p>{n()}</p></>;
"#,
        "setN(1);",
        At::Function,
    )
};

/// The rows whose shapes model the rule's claim (a write in a pure computation runs, and the
/// development build refuses it). S5 does not: the development build refuses any owned write,
/// the value it already holds included; S4 needs a handler, which the rule never reports.
const ROWS: &[Row] = &[Row::S1, Row::S2, Row::S3, Row::S8, Row::S9];

/// Reports of the rule under a shape where the runtime shows the site never runs: (snippet,
/// shape, why). Each is a false report found by the bank, recorded, not fixed here.
const KNOWN_FALSE_REPORTS: &[(&str, &str, &str)] = &[];

fn worked_probes() -> Vec<Probe> {
    let shapes: Vec<&'static Shape> = SHAPES
        .iter()
        .filter(|shape| ROWS.contains(&shape.row))
        .collect();
    [MEMO, COMPONENT]
        .iter()
        .flat_map(|snippet| bank::probes(snippet, &shapes))
        .collect()
}

/// The rule's reports on `source` (a client build's DOM compile, as `tests/pure_writes.rs`
/// asks): their byte ranges.
fn reports(source: &str) -> Vec<std::ops::Range<usize>> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = RenderConfig {
        build: Ok(Build::Client),
        // The probe's program is the module and Solid 2.0.4: no other module installs a hook or
        // changes a built-in, as a project host would attest (review 3 of lane B, B1-B3).
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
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
    let check = solid_check::rule(RULE).expect("the rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .iter()
    .map(|diagnostic| diagnostic.span.start as usize..diagnostic.span.end as usize)
    .collect()
}

/// Whether the rule reports the probe's site (a report overlapping it).
fn reports_site(probe: &Probe) -> bool {
    let site = probe.site_range();
    reports(&probe.a)
        .iter()
        .any(|range| range.start < site.end && site.start < range.end)
}

fn known_false_report(probe: &Probe) -> Option<&'static str> {
    let shape = probe.shape?.id;
    KNOWN_FALSE_REPORTS
        .iter()
        .find(|(snippet, id, _)| *snippet == probe.snippet.name && *id == shape)
        .map(|(_, _, why)| *why)
}

#[test]
fn the_rule_is_silent_under_the_shapes() {
    let probes = worked_probes();
    let mut failures = Vec::new();
    let (mut silent, mut followed, mut unfollowed) = (0, Vec::new(), Vec::new());
    for probe in &probes {
        let reported = reports_site(probe);
        match (probe.kind, known_false_report(probe)) {
            (Kind::Twin, _) if !reported => {
                failures.push(format!("{}: the twin's site is not reported", probe.label()));
            }
            (Kind::Twin, _) => {}
            // The shape's carrier left live: the rule follows it or does not (a missed report,
            // allowed; its silence under the dead form then proves nothing).
            (Kind::Live, _) if reported => followed.push(probe.label()),
            (Kind::Live, _) => unfollowed.push(probe.label()),
            (Kind::Shaped, None) if reported => failures.push(format!(
                "{}: reported under a shape where the site never runs (a false report: record it in KNOWN_FALSE_REPORTS and report it)\n{}",
                probe.label(),
                probe.a
            )),
            (Kind::Shaped, Some(_)) if !reported => failures.push(format!(
                "{}: a known false report is no longer reported: drop it from KNOWN_FALSE_REPORTS",
                probe.label()
            )),
            (Kind::Shaped, Some(why)) => {
                eprintln!("{}: known false report: {why}", probe.label());
            }
            (Kind::Shaped, None) => silent += 1,
        }
    }
    eprintln!(
        "{RULE}: silent on {silent} shaped sites\nthe rule reports the live carrier (its silence under the shape is informative):\n  {}\nthe rule does not report the live carrier (a missed report; its silence under the shape proves nothing):\n  {}\n{}",
        followed.join("\n  "),
        unfollowed.join("\n  "),
        bank::counts(&probes)
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // S1 and S2 each reach the rule on both snippets with a carrier it follows. (Its silence
    // under S3, S8 and S9 says nothing: it reports none of their live carriers, a call of a
    // local function or a callback in a memo or a component's body: missed reports, allowed.)
    for row in [Row::S1, Row::S2] {
        for snippet in [MEMO.name, COMPONENT.name] {
            assert!(
                probes.iter().any(|probe| probe.row() == Some(row)
                    && probe.snippet.name == snippet
                    && probe.kind == Kind::Live
                    && followed.contains(&probe.label())),
                "{snippet}: no {row:?} shape whose live carrier the rule reports"
            );
        }
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_runtime_agrees_with_the_rule_under_the_shapes() {
    let probes = worked_probes();
    let failures = bank::run(&probes, threads());
    assert_held(&probes, &failures);
}
