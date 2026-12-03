//! The fix check's gate (FACTS.md X, `solid_fuzz::fixes`): every fix every rule offers, on the
//! rules' own tests, the in-repo inputs and a fixed fuzz run, keeps the contract its rule
//! declares. A new rule is in it by default, with the strictest contract (the same code).
//!
//! The gate and the runtime probes run `solid_equiv`'s Node workers (`pnpm install` first), so
//! they are `#[ignore]`d here and run by CI's `solid-equiv` job (`--include-ignored`); the
//! static probes run everywhere.
#![cfg(feature = "harness")]

use solid_diff::{Input, InputKind};
use solid_fuzz::fixes::{self, Before, Case, Contract, Failure, Offer, Verdict};

const SEED: u64 = 0x5eed;
/// About 5 s on 8 threads (a third of the generated and mutated modules are no valid program).
const ITERATIONS: u64 = 10_000;

/// Fixes of merged rules that fail their contract today (rule, input key, fix message; a test
/// literal's key stands for its three variants), each a finding in `crates/solid_fuzz/README.md`
/// ("Known failures") with its reproduction in `crates/solid_fuzz/fixes/`. Exact: a new failure
/// fails the gate, and so does a listed one that passes (fix the rule, then remove its entries).
const KNOWN: &[(&str, &str, &str)] = &[
    // F1: a destructured function prop called bare becomes a call through `props` (or the
    // destructured object), so the callee's `this` is that object instead of `undefined`. SSR
    // calls a member tag (`<props.Icon>`) the same way.
    (
        "solid/no-destructure",
        "crates/solid_check/tests/no_destructure.rs#ff1b6adf",
        "Use `props` and read each prop where it is used",
    ),
    (
        "solid/no-destructure",
        "crates/solid_fuzz/fixes/no-destructure-call.tsx",
        "Use `props` and read each prop where it is used",
    ),
    (
        "solid/no-destructure",
        "crates/solid_fuzz/fixes/no-destructure-member-call.tsx",
        "Read each member where it is used",
    ),
    (
        "solid/no-destructure",
        "crates/solid_fuzz/fixes/no-destructure-member-tag.tsx",
        "Use `props` and read each prop where it is used",
    ),
];

fn known(finding: &fixes::Finding) -> bool {
    KNOWN.iter().any(|(rule, key, fix)| {
        finding.offer.rule == *rule
            && finding.offer.fix == *fix
            && (finding.case.key == *key || finding.case.key.starts_with(&format!("{key}/")))
    })
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, usize::from)
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn every_fix_keeps_its_contract() {
    let started = std::time::Instant::now();
    let mut cases = fixes::rule_test_cases();
    let tests = cases.len();
    cases.extend(fixes::golden_cases());
    let golden = cases.len() - tests;
    cases.extend(fixes::reproduction_cases());
    cases.extend(fixes::fuzz_cases(SEED, 0, ITERATIONS));
    assert!(tests > 1_000, "only {tests} test literals");
    assert!(golden > 1_000, "only {golden} in-repo inputs");
    let (rules, ids) = fixes::every_rule();
    let (stats, findings) = fixes::check(&cases, &rules, threads());
    eprintln!("{stats:?} in {:.1}s", started.elapsed().as_secs_f64());
    let new: Vec<String> = findings
        .iter()
        .filter(|finding| !known(finding))
        .map(|finding| {
            format!(
                "{} on {}: {} ({:?})\n{}\n--- source\n{}\n--- fixed\n{}",
                finding.offer.rule,
                finding.case.key,
                finding.offer.fix,
                finding.offer.contract(),
                finding.failure.describe(),
                finding.case.input.source,
                finding.offer.apply(&finding.case.input.source)
            )
        })
        .collect();
    assert!(
        new.is_empty(),
        "fixes that break their contract (replay: `solid-fuzz --fixes --rule <id>`):\n\n{}",
        new.join("\n\n")
    );
    for (rule, key, fix) in KNOWN {
        assert!(
            findings.iter().any(|finding| finding.offer.rule == *rule
                && finding.offer.fix == *fix
                && finding.case.key.starts_with(key)),
            "{rule} on {key} ({fix}) keeps its contract now: remove it from KNOWN"
        );
    }
    // The check reaches every rule with a fix, and the runtime half renders.
    for rule in [
        "solid/components-return-once",
        "solid/event-handlers",
        "solid/no-destructure",
        "solid/no-react-specific-props",
        "solid/prefer-for",
        "solid/reactivity",
        "solid/self-closing-comp",
    ] {
        assert!(ids.iter().any(|id| id == rule), "{rule} is no rule");
        assert!(
            stats.fixes.get(rule).copied().unwrap_or_default() >= 5,
            "{rule}: {stats:?}"
        );
    }
    assert!(stats.runtime.rendered >= 700, "{stats:?}");
}

// Probes: the check catches a fix that changes what it may not.

fn case(source: &str) -> Case {
    Case {
        key: "probe".to_owned(),
        check_js: Some(false),
        input: Input {
            path: "probe.tsx".into(),
            filename: "probe.tsx".to_owned(),
            source: source.to_owned(),
            kind: InputKind::Jsx,
        },
    }
}

/// `rule`'s offers on `source`: the first with the message `fix`.
fn offer(source: &str, rule: &str, fix: &str) -> (Case, Offer) {
    let case = case(source);
    let offer = fixes::offers(&case, &fixes::fix_tasks(), &fixes::one_rule(rule))
        .into_iter()
        .find(|offer| offer.fix == fix)
        .unwrap_or_else(|| panic!("{rule} offers no `{fix}` on {source}"));
    (case, offer)
}

/// `offer` with its edits replaced by `edit` (byte range of `from` in the source, replaced).
fn tampered(case: &Case, offer: &Offer, from: &str, to: &str) -> Offer {
    let start = case.input.source.find(from).expect("in the source");
    let mut edits = offer.edits.clone();
    edits.push(fixes::Edit {
        start,
        end: start + from.len(),
        replacement: to.to_owned(),
    });
    edits.sort();
    Offer {
        edits,
        ..offer.clone()
    }
}

fn verdict(case: &Case, offer: &Offer) -> Verdict {
    let tasks = fixes::fix_tasks();
    let before = Before::new(&case.input, &tasks);
    fixes::check_offer(case, offer, &before)
}

fn runtime(case: &Case, offer: &Offer) -> Option<Failure> {
    match verdict(case, offer) {
        Verdict::Pass => None,
        Verdict::Fail(failure) => Some(failure),
        Verdict::Run => {
            let pair = fixes::Pair {
                case: case.clone(),
                offer: offer.clone(),
            };
            fixes::run_pairs(&[pair], 1).0.remove(0)
        }
    }
}

#[test]
fn a_spelling_fix_keeps_the_code() {
    let source = "export const a = <div class=\"x\"></div>;\n";
    let (case, offer) = offer(source, "solid/self-closing-comp", "Self-close the element");
    assert_eq!(
        offer.contract(),
        Contract::SameCode {
            comments_may_move: true
        }
    );
    assert!(matches!(verdict(&case, &offer), Verdict::Pass));
    // Self-closed, and the class changed with it: different code under every task.
    let bad = tampered(&case, &offer, "\"x\"", "\"y\"");
    let Verdict::Fail(Failure::Code { task, .. }) = verdict(&case, &bad) else {
        panic!("{:?}", verdict(&case, &bad));
    };
    assert_eq!(task, "jsx/dom");
}

#[test]
fn a_fix_that_does_not_compile_or_leaves_the_report_fails() {
    let source = "export const a = <div class=\"x\"></div>;\nexport const b = 1;\n";
    let (case, offer) = offer(source, "solid/self-closing-comp", "Self-close the element");
    let broken = tampered(&case, &offer, "export const b = 1;", "export const b = <;");
    assert!(
        matches!(
            verdict(&case, &broken),
            Verdict::Fail(Failure::Breaks { .. })
        ),
        "{:?}",
        verdict(&case, &broken)
    );
    // An edit that changes nothing the rule reports.
    let idle = Offer {
        edits: vec![fixes::Edit {
            start: 0,
            end: 0,
            replacement: "// a fix\n".to_owned(),
        }],
        ..offer
    };
    assert!(
        matches!(
            verdict(&case, &idle),
            Verdict::Fail(Failure::StillReported {
                before: 1,
                after: 1
            })
        ),
        "{:?}",
        verdict(&case, &idle)
    );
}

#[test]
fn undeclared_rules_keep_the_code() {
    assert_eq!(
        fixes::contract("solid/a-new-rule", "Do it"),
        Contract::SameCode {
            comments_may_move: false
        }
    );
    assert_eq!(
        fixes::contract("solid/reactivity", "Read `x` here"),
        Contract::SAME_FIRST_RENDER
    );
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_tracked_read_renders_the_same_first() {
    let source = "export function Row(props) { const v = props.v; return <i>{v}</i>; }\n";
    let (case, offer) = offer(source, "solid/reactivity", "Read `props.v` here");
    assert!(matches!(verdict(&case, &offer), Verdict::Run));
    assert!(runtime(&case, &offer).is_none());
    // Read another prop: the first render differs.
    let bad = tampered(&case, &offer, "<i>", "<i>!");
    let failure = runtime(&case, &bad).expect("a different first render");
    assert!(
        matches!(&failure, Failure::Behaviour { category, .. } if category == "dom" || category == "html"),
        "{failure:?}"
    );
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_list_renders_the_same_through_for() {
    let source = "export function List(props) { return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>; }\n";
    let (case, offer) = offer(source, "solid/prefer-for", "Render the list with <For>");
    assert!(runtime(&case, &offer).is_none());
    // The same `<For>` over one item less: the first render differs.
    let bad = tampered(&case, &offer, "props.items.map", "props.items.slice(1).map");
    assert!(runtime(&case, &bad).is_some());
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_destructured_call_keeps_its_receiver() {
    // F1's shape: the fix calls the prop as a method of `props`.
    let source = "export function Spinner({ show }) { return <i>{show()}</i>; }\n";
    let (case, offer) = offer(
        source,
        "solid/no-destructure",
        "Use `props` and read each prop where it is used",
    );
    let failure = runtime(&case, &offer).expect("`this` changes");
    assert!(
        matches!(&failure, Failure::Behaviour { category, after, .. } if category == "calls" && after.contains("this=stub:")),
        "{failure:?}"
    );
}
