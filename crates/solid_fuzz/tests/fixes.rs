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

/// Fixes of merged rules that fail their contract today (rule, input key, fix message, the
/// failure's signature: every undeclared difference; a test literal's key stands for its three
/// variants), each a finding in `crates/solid_fuzz/README.md` ("Known failures") with its
/// reproduction in `crates/solid_fuzz/fixes/`. Exact: a new failure fails the gate, so does
/// another failure on a listed input (a signature that differs), and so does a listed one that
/// passes (fix the rule, then remove its entries).
const KNOWN: &[(&str, &str, &str, &str)] = &[
    // F1: a destructured function prop called bare becomes a call through `props` (or the
    // destructured object), so the callee's `this` is that object instead of `undefined`. SSR
    // calls a member tag (`<props.Icon>`) the same way.
    (
        "solid/no-destructure",
        "crates/solid_check/tests/no_destructure.rs#ff1b6adf",
        "Use `props` and read each prop where it is used",
        "behaviour ssr [calls], ssr-hydratable [calls]",
    ),
    // In a handler (found by the events the check dispatches): `onClick={() => onPick()}`.
    (
        "solid/no-destructure",
        "crates/solid_check/tests/no_destructure.rs#73998ea6",
        "Use `props` and read each prop where it is used",
        "behaviour client [calls], hydrate B/B vs A/A [calls]",
    ),
    // With no props, the original's `{show()}` renders nothing (the compiler inserts `show`
    // itself, `undefined`), the fix's `props.show()` throws.
    (
        "solid/no-destructure",
        "crates/solid_fuzz/fixes/no-destructure-call.tsx",
        "Use `props` and read each prop where it is used",
        "behaviour client [calls], client (no props) [console], client (no props) [dom], client (no props) [error], ssr [calls], ssr-hydratable [calls], hydrate B/B vs A/A [calls]",
    ),
    (
        "solid/no-destructure",
        "crates/solid_fuzz/fixes/no-destructure-member-call.tsx",
        "Read each member where it is used",
        "behaviour client [calls], ssr [calls], ssr-hydratable [calls], hydrate B/B vs A/A [calls]",
    ),
    (
        "solid/no-destructure",
        "crates/solid_fuzz/fixes/no-destructure-member-tag.tsx",
        "Use `props` and read each prop where it is used",
        "behaviour ssr [calls], ssr-hydratable [calls]",
    ),
];

fn known(finding: &fixes::Finding) -> bool {
    KNOWN.iter().any(|(rule, key, fix, signature)| {
        finding.offer.rule == *rule
            && finding.offer.fix == *fix
            && (finding.case.key == *key || finding.case.key.starts_with(&format!("{key}/")))
            && finding.failure.signature() == *signature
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
                "{} on {}: {} ({:?})\n[{}]\n{}\n--- source\n{}\n--- fixed\n{}",
                finding.offer.rule,
                finding.case.key,
                finding.offer.fix,
                finding.offer.contract(),
                finding.failure.signature(),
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
    for (rule, key, fix, signature) in KNOWN {
        assert!(
            findings.iter().any(|finding| finding.offer.rule == *rule
                && finding.offer.fix == *fix
                && finding.case.key.starts_with(key)
                && finding.failure.signature() == *signature),
            "{rule} on {key} ({fix}) no longer fails as {signature}: remove it from KNOWN"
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

fn case_of(source: &str) -> Case {
    case(source)
}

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

// Review round 2 (rev-pr40): the fix check's equivalences hide nothing but the declared change.

fn fix_of(source: &str, rule: &str, fix: &str) -> (Case, Offer) {
    offer(source, rule, fix)
}

/// `offer` with its edits replaced by `edits`, each (the first occurrence of `from` in the
/// source, its replacement): a fix that renames by these names and does what else they do.
fn with_edits(case: &Case, offer: &Offer, edits: &[(&str, &str)]) -> Offer {
    let mut out: Vec<fixes::Edit> = edits
        .iter()
        .map(|(from, to)| {
            let start = case.input.source.find(from).expect("in the source");
            fixes::Edit {
                start,
                end: start + from.len(),
                replacement: (*to).to_owned(),
            }
        })
        .collect();
    out.sort();
    Offer {
        edits: out,
        ..offer.clone()
    }
}

/// `offer`'s fixed source with `from` replaced by `to`, as one edit of the whole source: a fix
/// that also does that.
fn rewritten(case: &Case, offer: &Offer, from: &str, to: &str) -> Offer {
    let fixed = offer.apply(&case.input.source);
    assert!(fixed.contains(from), "{from:?} not in {fixed}");
    Offer {
        edits: vec![fixes::Edit {
            start: 0,
            end: case.input.source.len(),
            replacement: fixed.replacen(from, to, 1),
        }],
        ..offer.clone()
    }
}

#[track_caller]
fn behaviour_fails(case: &Case, offer: &Offer, category: &str) {
    let failure = runtime(case, offer)
        .unwrap_or_else(|| panic!("passes: {}", offer.apply(&case.input.source)));
    assert!(
        matches!(&failure, Failure::Behaviour { all, .. } if all.iter().any(|at| at.ends_with(&format!("[{category}]")))),
        "{failure:?}"
    );
}

#[track_caller]
fn code_fails(case: &Case, offer: &Offer) {
    assert!(
        matches!(verdict(case, offer), Verdict::Fail(Failure::Code { .. })),
        "{:?}\n{}",
        verdict(case, offer),
        offer.apply(&case.input.source)
    );
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn an_event_handler_rename_changes_nothing_else() {
    let source = "// @ts-nocheck\nexport function A(props) { return <div title=\"t\" onclick={() => props.a(1)}><b>x</b></div>; }\n";
    let (case, offer) = fix_of(
        source,
        "solid/event-handlers",
        "Rename `onclick` to `onClick`",
    );
    assert!(matches!(verdict(&case, &offer), Verdict::Run));
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    // Another event: the click no longer runs the handler.
    behaviour_fails(
        &case,
        &with_edits(&case, &offer, &[("onclick", "onDblClick")]),
        "calls",
    );
    // Another handler.
    let other = with_edits(
        &case,
        &offer,
        &[("onclick={() => props.a(1)}", "onClick={() => props.b(1)}")],
    );
    behaviour_fails(&case, &other, "calls");
    // A sibling attribute dropped with the rename.
    let dropped = with_edits(&case, &offer, &[("title=\"t\" onclick", "onClick")]);
    behaviour_fails(&case, &dropped, "dom");

    // React's double click, as the listener and as the attribute.
    let source = "// @ts-nocheck\nexport function A(props) { return <b onDoubleClick={() => props.c()}>x</b>; }\n";
    let (case, offer) = fix_of(
        source,
        "solid/event-handlers",
        "Rename `onDoubleClick` to `onDblClick`",
    );
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    behaviour_fails(
        &case,
        &with_edits(&case, &offer, &[("onDoubleClick", "onClick")]),
        "calls",
    );

    // gate-pr14 B2: a fix-all that renames both spellings of one element's double click to
    // `onDblClick`, so the second replaces the first and `h` never runs.
    let source = "// @ts-nocheck\nexport function A(props) { return <i ondblclick={() => props.h()} onDoubleClick={() => props.alt()}>x</i>; }\n";
    // The rule offers no fix here now; B2's, replayed under the rule's contract.
    let (_, template) = fix_of(
        "// @ts-nocheck\nexport function A(props) { return <i ondblclick={() => props.h()}>x</i>; }\n",
        "solid/event-handlers",
        "Rename `ondblclick` to `onDblClick`",
    );
    let case = case_of(source);
    let any = Offer {
        reports: 2,
        ..template
    };
    let b2 = Offer {
        fix: "--fix".to_owned(),
        ..with_edits(
            &case,
            &any,
            &[
                ("ondblclick", "onDblClick"),
                ("onDoubleClick", "onDblClick"),
            ],
        )
    };
    behaviour_fails(&case, &b2, "calls");

    // A spread's constant listener becomes the attribute.
    let source = "// @ts-nocheck\nexport function A() { return <u {...{ title: \"t\" }} onClick=\"code()\">x</u>; }\n";
    let (case, offer) = fix_of(
        source,
        "solid/event-handlers",
        "Rename `onClick` to `onclick`",
    );
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    behaviour_fails(
        &case,
        &with_edits(
            &case,
            &offer,
            &[("onClick=\"code()\"", "onclick=\"other()\"")],
        ),
        "dom",
    );
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_react_prop_rename_changes_nothing_else() {
    let source = "export const A = () => <label className=\"a\" title=\"t\">x</label>;\n";
    let (case, offer) = fix_of(
        source,
        "solid/no-react-specific-props",
        "Rename `className` to `class`",
    );
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    let value = with_edits(&case, &offer, &[("className=\"a\"", "class=\"b\"")]);
    behaviour_fails(&case, &value, "dom");
    let dropped = with_edits(
        &case,
        &offer,
        &[("className=\"a\" title=\"t\"", "class=\"a\"")],
    );
    behaviour_fails(&case, &dropped, "dom");
    let source = "export const A = () => <label htmlFor=\"i\">x</label>;\n";
    let (case, offer) = fix_of(
        source,
        "solid/no-react-specific-props",
        "Rename `htmlFor` to `for`",
    );
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    behaviour_fails(
        &case,
        &with_edits(&case, &offer, &[("htmlFor", "class")]),
        "dom",
    );
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_first_render_fix_keeps_its_handlers_and_calls() {
    // The handler's call changes: seen when the element is clicked on the first render.
    let source = "export function Row(props) { const v = props.v; return <i onClick={() => props.a(1)}>{v}</i>; }\n";
    let (case, offer) = fix_of(source, "solid/reactivity", "Read `props.v` here");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    behaviour_fails(
        &case,
        &tampered(&case, &offer, "props.a(1)", "props.b(1)"),
        "calls",
    );
    let source = "export function List(props) { return <ul>{props.items.map((item) => <li onClick={() => props.pick(item)}>{item}</li>)}</ul>; }\n";
    let (case, offer) = fix_of(source, "solid/prefer-for", "Render the list with <For>");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    behaviour_fails(
        &case,
        &rewritten(&case, &offer, "props.pick(item)", "props.pick()"),
        "calls",
    );
    // A call with arguments made twice.
    let source =
        "export function Row(props) { const v = props.v; props.init(\"x\"); return <i>{v}</i>; }\n";
    let (case, offer) = fix_of(source, "solid/reactivity", "Read `props.v` here");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    let twice = tampered(
        &case,
        &offer,
        "props.init(\"x\");",
        "props.init(\"x\"); props.init(\"x\");",
    );
    behaviour_fails(&case, &twice, "calls");
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn absent_props_reach_else_branches_and_defaults() {
    let source =
        "export function A(props) { if (!props.x) return <b>none</b>; return <i>{props.x}</i>; }\n";
    let case = case_of(source);
    let offer = fixes::offers(
        &case,
        &fixes::fix_tasks(),
        &fixes::one_rule("solid/components-return-once"),
    )
    .into_iter()
    .find(|offer| offer.fix != "--fix")
    .expect("a components-return-once fix");
    assert!(
        runtime(&case, &offer).is_none(),
        "{} {:?}",
        offer.fix,
        runtime(&case, &offer)
    );
    behaviour_fails(&case, &rewritten(&case, &offer, "none", "nope"), "dom");
    // The rule offers no fix where a prop has a default; a fix that dropped it (written here
    // under the rule's contract) renders the default only when the prop is absent.
    let (_, template) = fix_of(
        "export function A({ a }) { return <i>{a}</i>; }\n",
        "solid/no-destructure",
        "Use `props` and read each prop where it is used",
    );
    let source = "export function A({ a = \"dflt\" }) { return <i>{a}</i>; }\n";
    let case = case_of(source);
    let dropped = Offer {
        edits: vec![fixes::Edit {
            start: 0,
            end: source.len(),
            replacement: "export function A(props) { return <i>{props.a}</i>; }\n".to_owned(),
        }],
        ..template
    };
    behaviour_fails(&case, &dropped, "dom");
}

#[test]
fn a_moved_comment_excuses_no_other_change() {
    let source = "export const a = <div title=\"a b\"></div>;\nexport const b = <p>a b</p>;\nexport const c = <b> </b>;\n";
    let (case, offer) = fix_of(source, "solid/self-closing-comp", "Self-close the element");
    assert!(matches!(verdict(&case, &offer), Verdict::Pass));
    code_fails(&case, &rewritten(&case, &offer, "\"a b\"", "\"a  b\""));
    code_fails(&case, &rewritten(&case, &offer, "<p>a b</p>", "<p>ab</p>"));
    code_fails(&case, &rewritten(&case, &offer, "<b> </b>", "<b/>"));
    // A comment the fix moves still passes.
    let source = "export const a = <div // c\n></div>;\n";
    let (case, offer) = fix_of(source, "solid/self-closing-comp", "Self-close the element");
    assert!(
        matches!(verdict(&case, &offer), Verdict::Pass),
        "{:?}",
        verdict(&case, &offer)
    );
}
