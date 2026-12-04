//! The fix check's gate (FACTS.md X, `solid_fuzz::fixes`): every fix every rule offers, on the
//! rules' own tests, the in-repo inputs and a fixed fuzz run, keeps the contract its rule
//! declares. A new rule is in it by default, with the strictest contract (the same code).
//!
//! The gate and the runtime probes run `solid_equiv`'s Node workers (`pnpm install` first), so
//! they are `#[ignore]`d here and run by CI's `solid-equiv` job (`--include-ignored`); the
//! static probes run everywhere.
#![cfg(feature = "harness")]

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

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
const KNOWN: &[(&str, &str, &str, &str)] = &[];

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
        "solid/no-innerhtml",
        "solid/no-react-specific-props",
        "solid/no-restated-default-options",
        "solid/prefer-for",
        "solid/reactivity",
        "solid/self-closing-comp",
        "solid/style-prop",
    ] {
        assert!(ids.iter().any(|id| id == rule), "{rule} is no rule");
        assert!(
            stats.fixes.get(rule).copied().unwrap_or_default() >= 5,
            "{rule}: {stats:?}"
        );
    }
    assert!(stats.runtime.rendered >= 700, "{stats:?}");
    // The type half compares fixes to TypeScript files it accepts (#146).
    assert!(stats.typed >= 100, "{stats:?}");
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
    // An edit that changes nothing the rule reports (nor the code: an added comment is a code
    // change, fable-pr50 X1).
    let idle = Offer {
        edits: vec![fixes::Edit {
            start: 0,
            end: 0,
            replacement: "\n".to_owned(),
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
        Contract::SAME_FIRST_RENDER_READS
    );
    assert_eq!(
        fixes::contract(
            "solid/components-return-once",
            "Render the branches with <Show>"
        ),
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
    // `Array.from`: `solid/prefer-for` offers `<For>` only over a receiver proven an array.
    let source = "export function List(props) { return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>; }\n";
    let (case, offer) = offer(source, "solid/prefer-for", "Render the list with <For>");
    assert!(runtime(&case, &offer).is_none());
    // The same `<For>` over one item less: the first render differs.
    let bad = tampered(
        &case,
        &offer,
        "Array.from(props.items).map",
        "Array.from(props.items).slice(1).map",
    );
    assert!(runtime(&case, &bad).is_some());
}

/// `offer` with each unbound callee it writes (`(0, props.show)`) bound again (`props.show`):
/// F1's fix as it was, which calls the prop as a method of `props`.
fn bound(offer: &Offer) -> Offer {
    let edits = offer
        .edits
        .iter()
        .map(|edit| fixes::Edit {
            replacement: edit
                .replacement
                .strip_prefix("(0, ")
                .and_then(|rest| rest.strip_suffix(')'))
                .unwrap_or(&edit.replacement)
                .to_owned(),
            ..edit.clone()
        })
        .collect();
    Offer {
        edits,
        ..offer.clone()
    }
}

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_destructured_call_keeps_its_receiver() {
    // F1: the fix keeps the call unbound, `(0, props.show)()`, so `this` stays `undefined`, and
    // `{show()}` still inserts the callee itself (with no props, nothing renders).
    let source = "export function Spinner({ show }) { return <i>{show()}</i>; }\n";
    let (case, offer) = offer(
        source,
        "solid/no-destructure",
        "Use `props` and read each prop where it is used",
    );
    assert!(
        offer
            .apply(&case.input.source)
            .contains("(0, props.show)()"),
        "{offer:?}"
    );
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    // Bound, as F1's fix was: the callee sees `props` as `this`.
    let failure = runtime(&case, &bound(&offer)).expect("`this` changes");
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
        matches!(&failure, Failure::Behaviour { all, .. } if all.iter().any(|at| at.contains(&format!("[{category}] #")))),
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
    // `// @ts-nocheck` here and in the other probes of this rule: in a file TypeScript checks it
    // reports these names itself (TS2322), and the rule leaves them to it.
    let source =
        "// @ts-nocheck\nexport const A = () => <label className=\"a\" title=\"t\">x</label>;\n";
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
    let source = "// @ts-nocheck\nexport const A = () => <label htmlFor=\"i\">x</label>;\n";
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
fn a_style_fix_changes_nothing_else() {
    // A style string's object form declares no rename: both sides are compared as written,
    // `style` included, in the DOM, SSR (bytes and tree) and hydration.
    let source = "export const A = () => <p title=\"t\" style=\"color: red; width: 1px\">x</p>;\n";
    let (case, offer) = fix_of(source, "solid/style-prop", "Write the style as an object");
    assert!(fixes::fix_renames(&case, &offer).is_empty());
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    // Another value, a declaration dropped, another attribute: each seen.
    let value = with_edits(
        &case,
        &offer,
        &[(
            "\"color: red; width: 1px\"",
            "{{\"color\":\"blue\",\"width\":\"1px\"}}",
        )],
    );
    behaviour_fails(&case, &value, "dom");
    let dropped = with_edits(
        &case,
        &offer,
        &[("\"color: red; width: 1px\"", "{{\"color\":\"red\"}}")],
    );
    behaviour_fails(&case, &dropped, "dom");
    let title = with_edits(
        &case,
        &offer,
        &[(
            "title=\"t\" style=\"color: red; width: 1px\"",
            "title=\"u\" style={{\"color\":\"red\",\"width\":\"1px\"}}",
        )],
    );
    behaviour_fails(&case, &title, "dom");
    // The fixes the rule no longer offers, each applied by hand (`forced`) and seen.
    let forced = |source: &str, from: &str, to: &str, category: &str| {
        let original = case_of(source);
        behaviour_fails(
            &original,
            &with_edits(&original, &offer, &[(from, to)]),
            category,
        );
    };
    // An empty custom property (pr25 H1): `--x:` holds an empty value, which no object writes.
    forced(
        "export const A = () => <p style=\"--x:; color: red\">x</p>;\n",
        "\"--x:; color: red\"",
        "{{\"color\":\"red\"}}",
        "html-bytes",
    );
    // A trailing `;` (sol-pr25 3): the server keeps it, an object has none, and
    // `[style="color:red;"]` stops matching the server's markup and the hydrated DOM.
    forced(
        "export const A = () => <p style=\"color:red;\">x</p>;\n",
        "\"color:red;\"",
        "{{\"color\":\"red\"}}",
        "html-bytes",
    );
    // The same after hydration: what a selector reads there is the server's text.
    forced(
        "import { log } from \"solid-equiv\";\nexport const A = () => <p ref={(el) => setTimeout(() => log(String(el.matches('[style$=\";\"]'))))} style=\"color:red;\">x</p>;\n",
        "style=\"color:red;\"",
        "style={{\"color\":\"red\"}}",
        "order",
    );
    // A doubled `;` (sol-pr25 4): the run's CSS parser reads the two texts apart, which the
    // comparison now shows instead of rebuilding both blocks.
    forced(
        "export const A = () => <p style=\"color:red;;width:3px\">x</p>;\n",
        "\"color:red;;width:3px\"",
        "{{\"color\":\"red\",\"width\":\"3px\"}}",
        "dom",
    );
    // An uppercase name, a space before the `:`: other texts.
    forced(
        "export const A = () => <p style=\"COLOR:red\">x</p>;\n",
        "\"COLOR:red\"",
        "{{\"color\":\"red\"}}",
        "dom",
    );
    forced(
        "export const A = () => <p style=\"color :red\">x</p>;\n",
        "\"color :red\"",
        "{{\"color\":\"red\"}}",
        "html-bytes",
    );
    // A priority (sol-pr25 4's control): `!important` and its value are compared.
    forced(
        "export const A = () => <p ref={(el) => el.setAttribute(\"style\", \"color:red !important\")} style=\"width:1px\">x</p>;\n",
        "\"color:red !important\")} style=\"width:1px\"",
        "\"color:blue !important\")} style={{\"width\":\"1px\"}}",
        "dom",
    );
    forced(
        "export const A = () => <p ref={(el) => el.setAttribute(\"style\", \"color:red !important\")} style=\"width:1px\">x</p>;\n",
        "\"color:red !important\")} style=\"width:1px\"",
        "\"color:red\")} style={{\"width\":\"1px\"}}",
        "dom",
    );
    // Beside an earlier spread (rev-facts-pr25 B1): each spread update writes a string as
    // `cssText`, wiping what a `ref` set; an object keeps it.
    forced(
        "import { createSignal } from \"solid-js\";\nconst [t, setT] = createSignal(\"a\");\nsetTimeout(() => setT(\"b\"));\nconst s = () => ({ title: t() });\nexport const A = () => <p {...s()} ref={(el) => { el.style.color = \"blue\"; }} style=\"width: 1px\">x</p>;\n",
        "\"width: 1px\"",
        "{{\"width\":\"1px\"}}",
        "dom",
    );

    // A camelCase key renamed: the destination's declaration is added, nothing else changes.
    // `// @ts-nocheck`: a `.tsx` TypeScript checks rejects the key itself (TS2561).
    let source = "// @ts-nocheck\nexport const A = () => <p ref={(el) => el.style.setProperty(\"color\", \"red\", \"important\")} style={{ fontSize: \"10px\", marginTop: \"1px\", \"--x\": \"a\" }}>x</p>;\n";
    let (case, offer) = fix_of(source, "solid/style-prop", "Rename to \"font-size\"");
    assert_eq!(
        fixes::fix_renames(&case, &offer).style_renames,
        [("fontSize".to_owned(), "font-size".to_owned())]
    );
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    // Renamed to another property, another value, another key's value, a priority: seen.
    let other = with_edits(&case, &offer, &[("fontSize", "\"font-weight\"")]);
    behaviour_fails(&case, &other, "html-bytes");
    // (Each beside the declared rename, so the style's reading is what sees it.)
    let renamed = ("fontSize", "\"font-size\"");
    let value = with_edits(&case, &offer, &[renamed, ("\"10px\"", "\"11px\"")]);
    behaviour_fails(&case, &value, "html-bytes");
    let custom = with_edits(&case, &offer, &[renamed, ("\"a\"", "\"b\"")]);
    behaviour_fails(&case, &custom, "dom");
    let priority = with_edits(&case, &offer, &[renamed, (", \"important\")", ")")]);
    behaviour_fails(&case, &priority, "dom");
    // A dynamic value: every CSSOM write is compared, the key under its new name.
    let source = "// @ts-nocheck\nimport { createSignal } from \"solid-js\";\nconst [n, setN] = createSignal(1);\nsetTimeout(() => setN(2));\nexport const A = () => <p style={{ fontSize: `${n()}px` }}>x</p>;\n";
    let (case, offer) = fix_of(source, "solid/style-prop", "Rename to \"font-size\"");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    let value = with_edits(
        &case,
        &offer,
        &[("fontSize", "\"font-size\""), ("n()}px", "n() + 1}px")],
    );
    behaviour_fails(&case, &value, "order");
    // The renames the rule no longer offers, each applied by hand and seen.
    let forced = |source: &str, category: &str| {
        let original = case_of(source);
        behaviour_fails(
            &original,
            &with_edits(&original, &offer, &[("fontSize", "\"font-size\"")]),
            category,
        );
    };
    // The destination already written through CSS syntax (sol-pr25 1): the markup's
    // `font-size :20px` is `font-size`, which the rename would replace with `10px`.
    forced(
        "// @ts-nocheck\nexport const A = () => <p style={{ \"font-size \": \"20px\", fontSize: \"10px\" }}>x</p>;\n",
        "dom",
    );
    // Already written by its own name through a value's text.
    forced(
        "// @ts-nocheck\nexport const A = () => <p style={{ \"--x\": \"1;font-size:30px\", fontSize: \"10px\" }}>x</p>;\n",
        "dom",
    );
    // Already written by a shorthand: `font` sets `font-size`.
    forced(
        "// @ts-nocheck\nexport const A = () => <p style={{ font: \"20px serif\", fontSize: \"10px\" }}>x</p>;\n",
        "dom",
    );
    // A second definition (sol-pr25 2): the getter's `undefined` is the object's value, and
    // the rename revives the first definition's `10px`.
    forced(
        "// @ts-nocheck\nexport const A = () => <p style={{ fontSize: \"10px\", get fontSize() { return undefined; } }}>x</p>;\n",
        "html-bytes",
    );
    forced(
        "// @ts-nocheck\nexport const A = () => <p style={{ fontSize: \"10px\", get fontSize() { return undefined; } }}>x</p>;\n",
        "order",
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
    let source = "export function List(props) { return <ul>{Array.from(props.items).map((item) => <li onClick={() => props.pick(item)}>{item}</li>)}</ul>; }\n";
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
    // fable-pr50 X1: a comment may move, never be added, removed or rewritten.
    let source = "/*! license one */\nexport const a = <div></div>;\nexport const m = /* @__PURE__ */ make();\nexport const n = make();\nexport const l = () => import(/* webpackChunkName: \"one\" */ \"./x\");\n";
    let (case, offer) = fix_of(source, "solid/self-closing-comp", "Self-close the element");
    assert!(
        matches!(verdict(&case, &offer), Verdict::Pass),
        "{:?}",
        verdict(&case, &offer)
    );
    for (from, to) in [
        ("n = make()", "n = /* @__PURE__ */ make()"),
        ("/* @__PURE__ */ make()", "make()"),
        ("\"one\"", "\"two\""),
        ("license one", "license two"),
        // #58: the same comments in the same order, the annotation on another call: a bundler
        // now keeps `m` and may drop `n`.
        (
            "m = /* @__PURE__ */ make();\nexport const n = make()",
            "m = make();\nexport const n = /* @__PURE__ */ make()",
        ),
    ] {
        code_fails(&case, &tampered(&case, &offer, from, to));
    }
}

// Review round 3 (sol-pr40, rev2-pr40): each mutant the reviews found passing, under its rule's
// real contract, now fails; the real fixes still pass.

/// sol-pr40 P1: a declared rename applies only to the elements the fix's edits touch. A fix
/// that also renames a sibling (`classname`, another `key`, a listener added by hand) the same
/// way is a difference.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_rename_reaches_only_the_edited_elements() {
    let source = "// @ts-nocheck\nexport const A = () => <div><b className=\"fix\">x</b><i classname=\"inert\">y</i></div>;\n";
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
    behaviour_fails(
        &case,
        &tampered(&case, &offer, "classname=\"inert\"", "class=\"inert\""),
        "dom",
    );
    // One `key` removed; the other element's changed with it.
    let source = "// @ts-nocheck\nexport const A = () => <div><b key=\"a\">x</b><i key=\"keep\">y</i></div>;\n";
    let case = case_of(source);
    let offer = fixes::offers(
        &case,
        &fixes::fix_tasks(),
        &fixes::one_rule("solid/no-react-specific-props"),
    )
    .into_iter()
    .find(|offer| {
        offer.fix != "--fix"
            && offer.edits.len() == 1
            && offer.edits[0].start < source.find("<i").unwrap()
    })
    .expect("a `key` removal on <b>");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    behaviour_fails(
        &case,
        &tampered(&case, &offer, "key=\"keep\"", "key=\"wrong\""),
        "dom",
    );
    // React's double click renamed; an unrelated listener added by hand renamed with it.
    let source = "// @ts-nocheck\nexport function A(props) { return <div><b onDoubleClick={() => props.c()}>x</b><i ref={(el) => el.addEventListener(\"doubleclick\", () => props.d())}>y</i></div>; }\n";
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
        &tampered(&case, &offer, "\"doubleclick\"", "\"dblclick\""),
        "calls",
    );
}

/// sol-pr40 P1: only what the compiler or runtime writes is masked: a location the user wrote,
/// a literal that looks like a function, and text that looks like a resolver are compared.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn user_text_is_never_masked() {
    let source = "export const a = <div title=\"probe.tsx:12:37\"></div>;\n";
    let (case, offer) = fix_of(source, "solid/self-closing-comp", "Self-close the element");
    assert!(matches!(verdict(&case, &offer), Verdict::Pass));
    code_fails(
        &case,
        &tampered(&case, &offer, "probe.tsx:12:37", "probe.tsx:4:9"),
    );
    let source = "// @ts-nocheck\nexport const A = () => <label className=\"a\" title=\"() => 1\">settings.r[\"one\"]</label>;\n";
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
    behaviour_fails(&case, &tampered(&case, &offer, "() => 1", "() => 2"), "dom");
    behaviour_fails(
        &case,
        &tampered(&case, &offer, "settings.r[\"one\"]", "settings.r[\"two\"]"),
        "dom",
    );
}

/// sol-pr40 P1: an original error after its first render (a disposal) hides nothing, and a fix
/// that never finishes where the original does fails.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn late_errors_and_loops_hide_nothing() {
    let source = "import { onCleanup } from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\nexport function Row(props) { const v = props.v; if (!isServer) onCleanup(() => { throw Error(\"late\"); }); return <i>{v}</i>; }\n";
    let (case, offer) = fix_of(source, "solid/reactivity", "Read `props.v` here");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    // The server's text changes; the client's late error is the same on both sides.
    behaviour_fails(
        &case,
        &tampered(&case, &offer, "<i>", "<i>{isServer ? \"!\" : \"\"}"),
        "html",
    );
    // A loop before the fixed component renders.
    let looped = tampered(
        &case,
        &offer,
        "export function Row(props) {",
        "export function Row(props) { while (true) {}",
    );
    assert!(
        matches!(runtime(&case, &looped), Some(Failure::NeverFinishes)),
        "{:?}",
        runtime(&case, &looped)
    );
}

/// rev2-pr40 B1, B2, S1, the call order and sol-pr40 P1's handler side effects: what a
/// dispatched handler does is compared exactly under a first-render contract too.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_handler_is_observed_whole() {
    let source = "export function Row(props) { const v = props.v; return <i onClick={(e) => { props.a(1); props.b(2); props.close(); props.pick({ id: 1 }, [1, 2]); console.log(\"original\"); e.currentTarget.setAttribute(\"title\", \"t\"); }}>{v}</i>; }\n";
    let (case, offer) = fix_of(source, "solid/reactivity", "Read `props.v` here");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    // B1: the handler throws after its calls.
    behaviour_fails(
        &case,
        &tampered(
            &case,
            &offer,
            "console.log(\"original\");",
            "console.log(\"original\"); throw Error(\"x\");",
        ),
        "error",
    );
    // B2: an object's value, an array's order.
    behaviour_fails(
        &case,
        &tampered(&case, &offer, "{ id: 1 }", "{ id: 2 }"),
        "calls",
    );
    behaviour_fails(&case, &tampered(&case, &offer, "[1, 2]", "[2, 1]"), "calls");
    // S1: a zero-argument call made twice by the handler.
    behaviour_fails(
        &case,
        &tampered(
            &case,
            &offer,
            "props.close();",
            "props.close(); props.close();",
        ),
        "calls",
    );
    // The order of two calls.
    behaviour_fails(
        &case,
        &tampered(
            &case,
            &offer,
            "props.a(1); props.b(2);",
            "props.b(2); props.a(1);",
        ),
        "calls",
    );
    // The handler's console output and its own DOM write.
    behaviour_fails(
        &case,
        &tampered(&case, &offer, "\"original\"", "\"wrong\""),
        "console",
    );
    behaviour_fails(
        &case,
        &tampered(&case, &offer, "\"title\", \"t\"", "\"title\", \"u\""),
        "dom",
    );
}

/// fable-pr50 X2: what a `Portal` mounts outside the container, and the built-in properties a
/// `prop:` binding sets that no attribute reflects, under "the same behaviour" and "the same
/// first render".
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn portals_and_stateful_properties_are_observed() {
    let source = "// @ts-nocheck\nimport { Portal } from \"@solidjs/web\";\nexport const A = () => <label className=\"a\"><input type=\"checkbox\" prop:indeterminate={true} /><video prop:volume={0.5} /><Portal><b>in portal</b></Portal></label>;\n";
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
    for (from, to) in [
        ("in portal", "in PORTAL"),
        ("prop:indeterminate={true}", "prop:indeterminate={false}"),
        ("prop:volume={0.5}", "prop:volume={0.25}"),
    ] {
        behaviour_fails(&case, &tampered(&case, &offer, from, to), "dom");
    }
    let source = "import { Portal } from \"@solidjs/web\";\nexport function Row(props) { const v = props.v; return <i>{v}<input type=\"checkbox\" prop:indeterminate={true} /><Portal><b>in portal</b></Portal></i>; }\n";
    let (case, offer) = fix_of(source, "solid/reactivity", "Read `props.v` here");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    for (from, to) in [
        ("in portal", "in PORTAL"),
        ("prop:indeterminate={true}", "prop:indeterminate={false}"),
    ] {
        behaviour_fails(&case, &tampered(&case, &offer, from, to), "dom");
    }
}

/// #58: what the fix check did not observe. Each mutant changes only that aspect beside a real
/// fix (`className` → `class`: the same behaviour, update steps included) and fails; the real
/// fix passes.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn the_blind_spots_of_58_are_observed() {
    // `<Portal>`s mounted outside the container's end of `body`: on `document.head`, on
    // `<html>`, on a detached element, on an element before the container.
    let source = "// @ts-nocheck\nimport { Portal } from \"@solidjs/web\";\nconst before = document.createElement(\"section\");\ndocument.body.prepend(before);\nconst detached = document.createElement(\"aside\");\nexport const A = () => <label className=\"a\"><Portal mount={document.head}><b>head</b></Portal><Portal mount={document.documentElement}><b>root</b></Portal><Portal mount={detached}><b>detached</b></Portal><Portal mount={before}><b>before</b></Portal><Portal><b>body</b></Portal></label>;\n";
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
    for (from, to) in [
        ("<b>head</b>", "<b>HEAD</b>"),
        ("<b>root</b>", "<b>ROOT</b>"),
        ("<b>detached</b>", "<b>DETACHED</b>"),
        ("<b>before</b>", "<b>BEFORE</b>"),
        // The same content, mounted elsewhere.
        (
            "<Portal><b>body</b>",
            "<Portal mount={document.head}><b>body</b>",
        ),
        ("<Portal mount={before}>", "<Portal mount={document.body}>"),
    ] {
        behaviour_fails(&case, &tampered(&case, &offer, from, to), "dom");
    }
    // A ref's writes outside the container: the title, `<html>`'s attributes.
    let source = "// @ts-nocheck\nexport const A = () => <label className=\"a\" ref={() => { document.title = \"one\"; document.documentElement.lang = \"en\"; }}>x</label>;\n";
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
    for (from, to) in [("\"one\"", "\"two\""), ("\"en\"", "\"fr\"")] {
        behaviour_fails(&case, &tampered(&case, &offer, from, to), "dom");
    }

    // An object-valued property swapped for another that prints the same shape: other data,
    // another class, or another object of the same data where one was shared.
    let source = "// @ts-nocheck\nclass Stream { constructor(id) { this.id = id; } }\nclass Track { constructor(id) { this.id = id; } }\nconst one = new Stream(1);\nconst same = new Stream(1);\nexport const A = () => <label className=\"a\"><video prop:srcObject={one} /><audio prop:srcObject={one} /><canvas prop:data={{ n: 1 }} /></label>;\n";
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
    for (from, to) in [
        (
            "<video prop:srcObject={one}",
            "<video prop:srcObject={new Stream(2)}",
        ),
        (
            "<video prop:srcObject={one}",
            "<video prop:srcObject={new Track(1)}",
        ),
        (
            "<audio prop:srcObject={one}",
            "<audio prop:srcObject={same}",
        ),
        ("{{ n: 1 }}", "{{ n: 2 }}"),
    ] {
        behaviour_fails(&case, &tampered(&case, &offer, from, to), "dom");
    }

    // A render-time call with no arguments made twice: a read counts once only where the
    // contract declares `reads`.
    let source = "// @ts-nocheck\nexport const A = (props) => { props.init(); return <label className=\"a\">x</label>; };\n";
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
    behaviour_fails(
        &case,
        &tampered(
            &case,
            &offer,
            "props.init();",
            "props.init(); props.init();",
        ),
        "calls",
    );

    // A declaration the run's CSS parser drops (`light-dark()` in jsdom 25) on an element a
    // style rename marks: the DOM alone shows it (a ref writes it; the server never runs it).
    let source = "// @ts-nocheck\nexport const A = () => <p ref={(el) => el.setAttribute(\"style\", \"color: light-dark(red, blue)\")} style={{ fontSize: \"10px\" }}>x</p>;\n";
    let (case, offer) = fix_of(source, "solid/style-prop", "Rename to \"font-size\"");
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    behaviour_fails(
        &case,
        &tampered(
            &case,
            &offer,
            "light-dark(red, blue)",
            "light-dark(red, green)",
        ),
        "dom",
    );
}

/// sol-pr40 P1: a pin is its difference exactly. F1's input (its fix bound, as it was before
/// #61) with one more server-only call keeps the categories of the pin, not its digests.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_pin_holds_only_its_own_difference() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixes/no-destructure-call.tsx"),
    )
    .expect("the reproduction");
    let (case, offer) = fix_of(
        &source,
        "solid/no-destructure",
        "Use `props` and read each prop where it is used",
    );
    // F1's fix as it was (bound), which the gate pinned.
    let offer = bound(&offer);
    let pinned = runtime(&case, &offer).expect("F1").signature();
    let extra = tampered(
        &case,
        &offer,
        "export function",
        "import { isServer } from \"@solidjs/web\";\nexport function",
    );
    let more = tampered(
        &case,
        &extra,
        "return",
        "if (isServer) props.show(\"extra\"); return",
    );
    let signature = runtime(&case, &more).expect("F1 and more").signature();
    assert_ne!(signature, pinned);
}

/// #118 over F3's module (`fuzz/5eed/8062`): a list in a component's children, with a later
/// list whose rows set a `prop:` binding. `module(component)` declares the component and renders
/// the list in it.
fn f3_module(component: &str) -> String {
    format!(
        "{component}\nexport function C2(props) {{\n  return <Box flag b={{true}}>&nbsp;{{Array.from(props.list).map((item) => <b contenteditable />)}}</Box>;\n}}\nexport const list3 = (props) => props.list.map((item) => <i prop:value={{props.v}} value=\"l\"><details $key={{item}}>{{props.b()}}</details></i>);\n"
    )
}

/// #118: a component of the module that inserts its children in place (`<div>{props.children}
/// </div>`) creates `.map`'s rows and `<For>`'s in the same insertion: `solid/prefer-for`
/// offers `<For>` there, and it keeps the contract (hydration included). In a component that
/// reads its children without inserting them, the rule offers nothing, and the same `<For>`
/// written by hand fails the check (F3's hydration difference, or the value it reads).
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_list_in_children_inserted_in_place_renders_the_same_through_for() {
    for component in [
        "function Box(props) { return <div>{props.children}</div>; }",
        "const Box = (props) => <section class=\"s\"><Inner>{props.children}</Inner></section>;\nfunction Inner(props) { return <p>{props.children}</p>; }",
        "function Box(props) { return <div title={props.flag ? \"a\" : \"b\"}><span>{props.children}</span></div>; }",
    ] {
        let source = f3_module(component);
        let (case, offer) = offer(&source, "solid/prefer-for", "Render the list with <For>");
        if let Some(failure) = runtime(&case, &offer) {
            panic!("{source}\n{}", failure.describe());
        }
    }
    // A component that reads its children without inserting them: F3's stub (an import the
    // check stands in for, which reads every prop), and one that prints them (`.map` hands it
    // the rows, `<For>` its accessor).
    for component in [
        "import { Other as Box } from \"./ui\";",
        "function Box(props) { return <div title={String(props.children)} />; }",
        // #135 B1: through `arguments[0]`, alone or beside the in-place read.
        "function Box(props) { return <div title={String(arguments[0].children)} />; }",
        "function Box(props) { return <div><u>{String(arguments[0].children)}</u>{props.children}</div>; }",
        "const Box = function (props) { const [p] = arguments; return <div title={String(p.children)} />; };",
    ] {
        let source = f3_module(component);
        let case = case_of(&source);
        let offers = fixes::offers(
            &case,
            &fixes::fix_tasks(),
            &fixes::one_rule("solid/prefer-for"),
        );
        assert!(offers.is_empty(), "{source}: {offers:?}");
        // The fix the rule withholds, written by hand.
        let (_, model) = offer(
            &f3_module("function Box(props) { return <div>{props.children}</div>; }"),
            "solid/prefer-for",
            "Render the list with <For>",
        );
        let by_hand = with_edits(
            &case,
            &model,
            &[(
                "{Array.from(props.list).map((item) => <b contenteditable />)}",
                "<For each={Array.from(props.list)}>{(item) => <b contenteditable />}</For>",
            )],
        );
        let by_hand = tampered(
            &case,
            &by_hand,
            "export function C2",
            "import { For } from \"solid-js\";\nexport function C2",
        );
        assert!(runtime(&case, &by_hand).is_some(), "{source}");
    }
}

/// #134: F3's module importing its component from another module (`./ui`, written beside it
/// on disk, so the run loads it instead of a stub). The project (`solid_project`, module
/// summaries) offers `<For>` exactly where the exporter proves the component inserts its
/// children in place; the runtime half compiles and runs both modules (DOM, SSR, hydration).
/// `files`: the modules beside the entry; the entry is `app.tsx`.
fn cross_module(name: &str, files: &[(&str, &str)]) -> (Case, Option<Offer>) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("in-place-134")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the probe's directory");
    let entry = f3_module("import { Box } from \"./ui\";");
    let mut texts: Vec<(String, String)> = files
        .iter()
        .map(|(file, text)| {
            (
                dir.join(file).to_string_lossy().into_owned(),
                (*text).to_owned(),
            )
        })
        .collect();
    let app = dir.join("app.tsx");
    texts.push((app.to_string_lossy().into_owned(), entry.clone()));
    for (path, text) in &texts {
        std::fs::write(path, text).expect("a probe module");
    }
    let rules = solid_project::Checks {
        rules: vec![solid_compile::RuleSetting::new(
            solid_compile::check::rule("solid/prefer-for").expect("the rule"),
            solid_kernel::Severity::Warning,
        )],
        ..solid_project::Checks::default()
    };
    let mut project =
        solid_project::Project::with_checks(solid_project::RelativeResolver::default(), rules);
    project.update_many(
        texts
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let file = project
        .graph()
        .file(&app.to_string_lossy())
        .expect("the entry");
    let diagnostics = project.local_diagnostics(file);
    // F3's list, reported (its fix offered or not); `list3` is no component's child.
    let list = diagnostics
        .iter()
        .find(|diagnostic| entry[diagnostic.span.start as usize..].starts_with("Array.from"))
        .unwrap_or_else(|| panic!("{name}: no report on F3's list: {diagnostics:?}"));
    let case = Case {
        key: format!("in-place-134/{name}"),
        check_js: Some(false),
        input: Input {
            path: app.clone(),
            filename: "app.tsx".to_owned(),
            source: entry.clone(),
            kind: InputKind::Jsx,
        },
    };
    // Offered where, and as often reported as, the same rule offers it in one module (#118's
    // model: F3's module with a local in-place `Box`).
    let model = offer_of_local_box().1;
    let offer = project.fixes(file, list).first().map(|suggestion| Offer {
        rule: "solid/prefer-for".to_owned(),
        diagnostic: list.message.clone(),
        fix: suggestion.message.clone(),
        edits: suggestion
            .edits
            .iter()
            .map(|edit| fixes::Edit {
                start: edit.span.start as usize,
                end: edit.span.end as usize,
                replacement: edit.replacement.clone(),
            })
            .collect(),
        families: model.families.clone(),
        task: model.task.clone(),
        reports: model.reports,
    });
    (case, offer)
}

/// #134: across modules, `solid/prefer-for` offers `<For>` inside an imported component its
/// module proves to insert the children in place (directly, through local components and
/// built-ins, through a barrel's `export *`), and the fix keeps the contract with both modules
/// run (hydration included). Where the exporter only reads them (prints them, or reads
/// `arguments`), the project offers nothing, and the same `<For>` written by hand fails.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_list_in_an_imported_component_inserted_in_place_renders_the_same_through_for() {
    for (name, files) in [
        (
            "direct",
            vec![(
                "ui.tsx",
                "export function Box(props) { return <div>{props.children}</div>; }\n",
            )],
        ),
        (
            "chain",
            vec![(
                "ui.tsx",
                "import { Show } from \"solid-js\";\nfunction Inner(props) { return <p>{props.children}</p>; }\nexport const Box = (props) => <section class=\"s\"><Inner><Show when={props.flag}>{props.children}</Show></Inner></section>;\n",
            )],
        ),
        (
            "barrel",
            vec![
                ("ui.ts", "export * from \"./primitives\";\n"),
                (
                    "primitives.tsx",
                    "export function Box(props) { return <div title={props.flag ? \"a\" : \"b\"}><span>{props.children}</span></div>; }\n",
                ),
            ],
        ),
        // Renamed on the way, and two hops of `export *` (#141's review).
        (
            "renamed",
            vec![
                ("ui.ts", "export { Panel as Box } from \"./primitives\";\n"),
                (
                    "primitives.tsx",
                    "export function Panel(props) { return <div>{props.children}</div>; }\nexport function Box(props) { return <div title={String(props.children)} />; }\n",
                ),
            ],
        ),
        (
            "star-chain",
            vec![
                ("ui.ts", "export * from \"./mid\";\n"),
                ("mid.ts", "export * from \"./primitives\";\n"),
                (
                    "primitives.tsx",
                    "export function Box(props) { return <div>{props.children}</div>; }\n",
                ),
            ],
        ),
    ] {
        let (case, offer) = cross_module(name, &files);
        let offer = offer.unwrap_or_else(|| panic!("{name}: no fix offered"));
        assert_eq!(offer.fix, "Render the list with <For>");
        if let Some(failure) = runtime(&case, &offer) {
            panic!("{name}\n{}", failure.describe());
        }
    }
    for (name, files) in [
        (
            "prints",
            vec![(
                "ui.tsx",
                "export function Box(props) { return <div title={String(props.children)} />; }\n",
            )],
        ),
        (
            "arguments",
            vec![(
                "ui.tsx",
                "export function Box(props) { return <div><u>{String(arguments[0].children)}</u>{props.children}</div>; }\n",
            )],
        ),
        // #141 B1: a named default function the module rebinds to one that prints.
        (
            "default-reassigned",
            vec![
                ("ui.ts", "export { default as Box } from \"./d\";\n"),
                (
                    "d.tsx",
                    "export default function Box(props) { return <div>{props.children}</div>; }\nBox = (props) => <div title={String(props.children)} />;\n",
                ),
            ],
        ),
        // #141 B2: a type-only re-export of the in-place `Box`, erased: the star's printing
        // `Box` is the value.
        (
            "type-reexport",
            vec![
                (
                    "ui.ts",
                    "export type { Box } from \"./a\";\nexport * from \"./b\";\n",
                ),
                (
                    "a.tsx",
                    "export function Box(props) { return <div>{props.children}</div>; }\n",
                ),
                (
                    "b.tsx",
                    "export function Box(props) { return <div title={String(props.children)} />; }\n",
                ),
            ],
        ),
        (
            "type-specifier",
            vec![
                (
                    "ui.ts",
                    "export { type Box } from \"./a\";\nexport * from \"./b\";\n",
                ),
                (
                    "a.tsx",
                    "export function Box(props) { return <div>{props.children}</div>; }\n",
                ),
                (
                    "b.tsx",
                    "export function Box(props) { return <div title={String(props.children)} />; }\n",
                ),
            ],
        ),
    ] {
        let (case, offer) = cross_module(name, &files);
        assert!(offer.is_none(), "{name}: {offer:?}");
        // The fix the project withholds, written by hand.
        let (_, model) = offer_of_local_box();
        let by_hand = with_edits(
            &case,
            &model,
            &[(
                "{Array.from(props.list).map((item) => <b contenteditable />)}",
                "<For each={Array.from(props.list)}>{(item) => <b contenteditable />}</For>",
            )],
        );
        let by_hand = tampered(
            &case,
            &by_hand,
            "export function C2",
            "import { For } from \"solid-js\";\nexport function C2",
        );
        assert!(runtime(&case, &by_hand).is_some(), "{name}");
    }
}

/// #118's offer on F3's module with a local in-place `Box`: a model for hand-written edits.
fn offer_of_local_box() -> (Case, Offer) {
    offer(
        &f3_module("function Box(props) { return <div>{props.children}</div>; }"),
        "solid/prefer-for",
        "Render the list with <For>",
    )
}

/// sol-pr40's scaling: a `--fix` over `n` sites in one file (`n` independent self-closing fixes)
/// is built and applied in linear work: the overlap check looks up one kept range per edit, the
/// fixed source is built in one forward pass. `offers` (the rule run under every task) and the
/// combined edit, at n / 2n / 4n, counted (`solid_kernel::work`), never timed.
#[test]
fn a_fix_all_scales_linearly() {
    scaling::assert_linear(
        "--fix over n sites",
        250,
        |n| {
            let source: String = (0..n)
                .map(|at| format!("export const v{at} = <i></i>;\n"))
                .collect();
            (case_of(&source), source, n)
        },
        |(case, source, n)| {
            let all = fixes::offers(
                case,
                &fixes::fix_tasks()[..1],
                &fixes::one_rule("solid/self-closing-comp"),
            )
            .into_iter()
            .find(|offer| offer.fix == "--fix")
            .expect("a --fix");
            let fixed = all.apply(source);
            assert_eq!(all.edits.len(), *n);
            assert_eq!(fixed.matches("<i />").count(), *n, "{}", &fixed[..80]);
        },
    );
}

/// sol-pr28-r2 P1, P2: `solid/no-restated-default-options` offers nothing where something can
/// tell the option from its absence (a sibling getter or method reads the options object,
/// `Object.prototype` supplies the option once the own one is gone), and the check catches the
/// removal: the same edit, made by hand, breaks `Contract::SAME_BEHAVIOUR`.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_restated_default_something_observes_gets_no_fix() {
    const RULE: &str = "solid/no-restated-default-options";
    // A module the rule fixes, for an offer to carry the hand-made edits.
    let fixable = "import { For } from \"solid-js\";\nexport const App = () => <ul><For each={[1]} keyed>{(x) => <li>{x}</li>}</For></ul>;\n";
    let (fixable_case, template) = offer(fixable, RULE, "Remove the `keyed` prop");
    assert!(runtime(&fixable_case, &template).is_none());
    for (source, removed) in [
        (
            r#"import { createRenderEffect } from "solid-js";
export const App = () => {
  createRenderEffect(() => 1, () => console.log("apply"), {
    schedule: false,
    get defer() {
      return Object.hasOwn(this, "schedule");
    },
  });
  return <b>ok</b>;
};
"#,
            "    schedule: false,\n",
        ),
        (
            r#"import { mapArray } from "solid-js";
export const App = () => {
  const rows = mapArray(() => [], (x) => x, {
    keyed: true,
    get fallback() {
      const text = Object.hasOwn(this, "keyed") ? "explicit" : "missing";
      return () => text;
    },
  });
  return <b>{rows()}</b>;
};
"#,
            "    keyed: true,\n",
        ),
        (
            r#"import { mapArray } from "solid-js";
export const App = () => {
  const rows = mapArray(() => [], (x) => x, {
    keyed: true,
    fallback() {
      return "keyed" in this ? "explicit" : "missing";
    },
  });
  return <b>{rows()}</b>;
};
"#,
            "    keyed: true,\n",
        ),
        (
            r#"import { For } from "solid-js";
export const App = () => {
  Object.defineProperty(Object.prototype, "keyed", { value: false, configurable: true });
  try {
    return <For each={[1]} keyed>{(x) => <b>{typeof x}</b>}</For>;
  } finally {
    Reflect.deleteProperty(Object.prototype, "keyed");
  }
};
"#,
            " keyed>",
        ),
        (
            r#"import { mapArray } from "solid-js";
export const App = () => {
  Object.defineProperty(Object.prototype, "keyed", { value: false, configurable: true });
  try {
    const rows = mapArray(() => [1], (x) => typeof x, { keyed: true });
    return <b>{rows()}</b>;
  } finally {
    Reflect.deleteProperty(Object.prototype, "keyed");
  }
};
"#,
            ", { keyed: true }",
        ),
    ] {
        let case = case(source);
        let offers = fixes::offers(&case, &fixes::fix_tasks(), &fixes::one_rule(RULE));
        assert!(offers.is_empty(), "{source}: {offers:#?}");
        let start = source.find(removed).expect("in the source");
        let by_hand = Offer {
            edits: vec![fixes::Edit {
                start,
                end: start + removed.len() - usize::from(removed.ends_with('>')),
                replacement: String::new(),
            }],
            reports: 1,
            ..template.clone()
        };
        let failure = match verdict(&case, &by_hand) {
            // Nothing is reported before or after: the report count cannot fall.
            Verdict::Fail(Failure::StillReported { .. }) | Verdict::Run => {
                let pair = fixes::Pair {
                    case: case.clone(),
                    offer: by_hand.clone(),
                };
                fixes::run_pairs(&[pair], 1).0.remove(0)
            }
            Verdict::Fail(failure) => Some(failure),
            Verdict::Pass => None,
        };
        assert!(
            matches!(&failure, Some(Failure::Behaviour { .. })),
            "{source}: the removal by hand should change the behaviour, got {failure:?}"
        );
    }
}

/// #146: `solid/prefer-for`'s rows must show after an update what `.map`'s show (FP-PF1/PF2 of
/// the third audit): the DOM the events leave is compared (`after_events`). The fix that reads
/// the index where the compiler tracks `i()` passes; the same fix with the index read once
/// where the callback runs, or a signal read there, fails on that DOM.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_list_shows_after_an_update_what_map_shows() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixes/prefer-for-index-in-jsx.tsx"),
    )
    .expect("the reproduction");
    let (case, offer) = offer(
        &source,
        "solid/prefer-for",
        "Render the list with <For>, reading its index accessor",
    );
    assert!(matches!(
        offer.contract(),
        Contract::Runtime {
            after_events: true,
            ..
        }
    ));
    assert!(
        runtime(&case, &offer).is_none(),
        "{:?}",
        runtime(&case, &offer)
    );
    // The index read once, where the callback runs (FP-PF1): the rows keep their first number.
    let stale = rewritten(&case, &offer, "{(x, i) => (", "{(x, i) => ((n) => (");
    let stale = rewritten(
        &case,
        &stale,
        "{i() + 1}:{x}\n          </li>\n        )",
        "{n}:{x}\n          </li>\n        ))(i() + 1)",
    );
    behaviour_fails(&case, &stale, "dom");
    // A signal read where the callback runs (FP-PF2): the selection no longer moves.
    let untracked = rewritten(
        &case,
        &offer,
        "class={selected() === x ? \"on\" : \"\"}",
        "class={/*@static*/ selected() === x ? \"on\" : \"\"}",
    );
    behaviour_fails(&case, &untracked, "dom");
}

/// #146: the type half. A fix TypeScript rejects where it accepted the original fails
/// (`Failure::Types`): FIX-1's read without the initializer's `!`, FP-PF3's annotated index.
#[test]
#[ignore = "runs the type half's Node script (`pnpm install`): CI's solid-equiv job"]
fn a_fix_typescript_rejects_fails() {
    let source = "function Child(props: { text: string }) {\n  return <i>{props.text}</i>;\n}\n\nexport function Wrapped(props: { text?: string }) {\n  const a = props.text!;\n  return <b><Child text={a} /></b>;\n}\n";
    let (case, offer) = offer(source, "solid/reactivity", "Read `props.text` here");
    assert!(fixes::type_checked(&case));
    let fixed = offer.apply(source);
    assert!(fixed.contains("<Child text={(props.text!)} />"), "{fixed}");
    let dropped = rewritten(&case, &offer, "(props.text!)", "props.text");
    let answers = fixes::typecheck(&[(&case, vec![fixed, dropped.apply(source)])]);
    assert_eq!(answers[0][0], fixes::Typed::Accepted);
    assert!(
        matches!(&answers[0][1], fixes::Typed::Rejected(error) if error.starts_with("TS2322 ")),
        "{answers:?}"
    );
    // A file TypeScript does not check, or an original it rejects, is not compared.
    let unchecked = Case {
        input: Input {
            source: format!("// @ts-nocheck\n{source}"),
            ..case.input.clone()
        },
        ..case.clone()
    };
    assert!(!fixes::type_checked(&unchecked));
    let rejected = Case {
        input: Input {
            source: format!("{source}const n: number = \"s\";\n"),
            ..case.input.clone()
        },
        ..case.clone()
    };
    let broken = format!("{}const n: number = \"s\";\n", dropped.apply(source));
    assert_eq!(
        fixes::typecheck(&[(&rejected, vec![broken])]),
        [[fixes::Typed::NotCompared]]
    );
}

const SNAPSHOT_CONST: &str = "fixes/components-return-once-snapshot-const.tsx";

/// #149 B3 (review of #157): `const missing = !props.user; if (missing) return …` holds a
/// snapshot. `<Show when={missing}>` or `<>{missing ? … : …}</>` reads the same snapshot: the
/// first render is the same (the rule's contract), and so is every later one, so such a fix
/// changes nothing at run time and only silences the report. The rule offers none there (it did
/// before; the reproduction is in `fixes/`, so the gate runs whatever it offers).
#[test]
fn a_snapshot_condition_gets_no_fix() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SNAPSHOT_CONST),
    )
    .expect("the reproduction");
    let offers = fixes::offers(
        &case(&source),
        &fixes::fix_tasks(),
        &fixes::one_rule("solid/components-return-once"),
    );
    assert!(
        offers.is_empty(),
        "{:?}",
        offers.iter().map(|offer| &offer.fix).collect::<Vec<_>>()
    );
}

/// The runtime half of [`a_snapshot_condition_gets_no_fix`], under Solid 2.0.4 (`solid_equiv`:
/// client, SSR, hydration), the prop written once the first render settles: the fix the rule
/// used to offer shows no difference from the original in any scenario (it changes nothing);
/// the source moved into JSX does differ (the report is true).
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_snapshot_condition_fix_would_change_nothing() {
    use solid_equiv::{Backend, CaseInput, Config, run};
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SNAPSHOT_CONST),
    )
    .expect("the reproduction");
    let timed = source.replace(
        "      <button onClick={() => setUser(undefined)}>clear</button>\n",
        "",
    ) + "setTimeout(() => setUser(undefined));\n";
    let branches = "  if (missing) return <i>nobody</i>;\n  return <b>someone</b>;";
    assert!(timed.contains(branches));
    let old_fix = timed.replace(
        branches,
        "  return <>{missing ? <i>nobody</i> : <b>someone</b>}</>;",
    );
    let moved = timed.replace(
        &format!("  const missing = !props.user;\n{branches}"),
        "  return <>{!props.user ? <i>nobody</i> : <b>someone</b>}</>;",
    );
    assert_ne!(moved, timed);
    let pair = |name: &str, other: &str| {
        let input = |source: &str| Input {
            path: format!("fixes/{name}.tsx").into(),
            filename: format!("{name}.tsx"),
            source: source.to_owned(),
            kind: InputKind::Jsx,
        };
        let mut case = CaseInput::single(input(&timed));
        case.variants = Some([[None, None], [Some(input(other)), None]]);
        case
    };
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
    let results = run(
        &[
            pair("snapshot-old-fix", &old_fix),
            pair("snapshot-moved", &moved),
        ],
        &config,
    );
    for result in &results {
        assert!(result.crash.is_none(), "{:?}", result.crash);
        assert_eq!(
            result.stats["rendered"].as_bool(),
            Some(true),
            "{}",
            result.stats
        );
    }
    assert!(
        results[0].differences.is_empty(),
        "the old fix: {:?}",
        results[0].differences
    );
    assert!(
        results[1]
            .differences
            .iter()
            .any(|difference| difference.category == "dom"),
        "moved into JSX: {:?}",
        results[1].differences
    );
}

/// A type layer that answers each question from a table, by the question's spelling and its
/// token's text (`answer`): what `typed_offers` hands the project.
struct Canned<F: Fn(&str, &str) -> solid_compile::check::types::Answer>(F);

impl<F: Fn(&str, &str) -> solid_compile::check::types::Answer> solid_project::TypeOracle
    for Canned<F>
{
    fn identity(&self) -> String {
        "canned".to_owned()
    }

    fn answer(
        &mut self,
        batch: &solid_project::TypeBatch,
    ) -> Result<solid_project::TypeReply, String> {
        Ok(solid_project::TypeReply {
            answers: batch
                .requests
                .iter()
                .map(|request| {
                    Some(
                        request
                            .questions
                            .iter()
                            .map(|question| {
                                (self.0)(
                                    &question.ask.as_str(),
                                    &request.text
                                        [question.span.start as usize..question.span.end as usize],
                                )
                            })
                            .collect(),
                    )
                })
                .collect(),
            ..solid_project::TypeReply::default()
        })
    }
}

/// #154: the reproduction `no-destructure-member-<name>.tsx` (`crates/solid_fuzz/fixes`), and
/// the fixes `solid/no-destructure` offers on it through a project host whose type layer
/// answers `answer` (the binding's `check` has no type layer: it never offers the array
/// pattern's fix, so the gate's own run cannot see it). Each offer is the gate's, in the
/// families the rule's object-pattern fix is offered in.
fn typed_offers(
    name: &str,
    answer: impl Fn(&str, &str) -> solid_compile::check::types::Answer,
) -> (Case, Vec<Offer>) {
    let file = format!("no-destructure-member-{name}.tsx");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixes")
        .join(&file);
    let source = std::fs::read_to_string(&path).expect("the reproduction");
    let rules = solid_project::Checks {
        rules: vec![solid_compile::RuleSetting::new(
            solid_compile::check::rule("solid/no-destructure").expect("the rule"),
            solid_kernel::Severity::Warning,
        )],
        ..solid_project::Checks::default()
    };
    let mut project =
        solid_project::Project::with_checks(solid_project::RelativeResolver::default(), rules);
    let at = path.to_string_lossy().into_owned();
    project.update_many([(at.as_str(), source.as_str())]);
    let id = project.graph().file(&at).expect("the module");
    let batch = project.type_plan();
    let reply = solid_project::TypeOracle::answer(&mut Canned(answer), &batch);
    project.apply_types(&batch, reply);
    let model = offer(
        "function Tags(props: { tags: { a: string } }) {\n  const { a } = props.tags;\n  return <b>{a}</b>;\n}\n",
        "solid/no-destructure",
        "Read each member where it is used",
    )
    .1;
    let diagnostics = project.diagnostics(id);
    let offers = diagnostics
        .iter()
        .flat_map(|diagnostic| {
            diagnostic.suggestions.iter().map(|suggestion| Offer {
                rule: "solid/no-destructure".to_owned(),
                diagnostic: diagnostic.message.clone(),
                fix: suggestion.message.clone(),
                edits: suggestion
                    .edits
                    .iter()
                    .map(|edit| fixes::Edit {
                        start: edit.span.start as usize,
                        end: edit.span.end as usize,
                        replacement: edit.replacement.clone(),
                    })
                    .collect(),
                families: model.families.clone(),
                task: model.task.clone(),
                reports: diagnostics.len(),
            })
        })
        .collect();
    let case = Case {
        key: format!("crates/solid_fuzz/fixes/{file}"),
        check_js: Some(false),
        input: Input {
            path: path.clone(),
            filename: file,
            source,
            kind: InputKind::Jsx,
        },
    };
    (case, offers)
}

/// The gate's three halves on one offer: the static half, the runtime half (which must
/// render the original: `rendered`), then the type half (TypeScript accepts every
/// reproduction).
fn gated(case: &Case, offer: &Offer, rendered: bool) -> Option<Failure> {
    match verdict(case, offer) {
        Verdict::Pass => panic!("{}: the fix changes no code", case.key),
        Verdict::Fail(failure) => return Some(failure),
        Verdict::Run => {
            let pair = fixes::Pair {
                case: case.clone(),
                offer: offer.clone(),
            };
            let (mut results, stats) = fixes::run_pairs(&[pair], 1);
            if let Some(failure) = results.remove(0) {
                return Some(failure);
            }
            assert_eq!(
                stats.rendered,
                usize::from(rendered),
                "{}: {stats:?}",
                case.key
            );
        }
    }
    let fixed = offer.apply(&case.input.source);
    match fixes::typecheck(&[(case, vec![fixed])]).remove(0).remove(0) {
        fixes::Typed::Accepted => None,
        fixes::Typed::Rejected(error) => Some(Failure::Types { error }),
        fixes::Typed::NotCompared => panic!("TypeScript rejects {}", case.key),
    }
}

/// #154: what tsrs answers on the reproductions (`tools/types/solid_types_tsrs/tests/
/// no_destructure.rs` holds the real type layer to it): the props object read unnarrowed, and
/// the member an array or a tuple holding the indices read only for `tuple` and `array`.
fn tsrs_answer(name: &'static str) -> impl Fn(&str, &str) -> solid_compile::check::types::Answer {
    use solid_compile::check::types::Answer;
    move |ask, _| match ask {
        "unnarrowed" => Answer::Yes,
        _ if ask.starts_with("array-or-tuple:") && matches!(name, "tuple" | "array") => Answer::Yes,
        _ => Answer::Unknown,
    }
}

/// #154: `solid/no-destructure`'s array-pattern fix, offered where the type layer proves an
/// array (a tuple holding the indices read, a hole skipped; an array), keeps its contract (the
/// same first render, the reads at their uses) and TypeScript's verdict; over a `Set`, a string
/// or a union with a `Set` it is not offered. Offered there regardless of the types (every
/// answer yes: the rule before #146), each fails the gate: the reproductions are its witnesses.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn an_array_pattern_fix_keeps_its_contract_where_the_types_prove_an_array() {
    use solid_compile::check::types::Answer;
    for name in ["tuple", "array"] {
        let (case, offers) = typed_offers(name, tsrs_answer(name));
        assert_eq!(offers.len(), 1, "{name}: {offers:?}");
        let fixed = offers[0].apply(&case.input.source);
        assert!(
            fixed.contains("props.entry[2]") || fixed.contains("props.tags[1]"),
            "{fixed}"
        );
        let failure = gated(&case, &offers[0], true);
        assert!(failure.is_none(), "{name}: {failure:?}\n{fixed}");
        // The binding (no type layer) offers nothing there.
        assert!(
            fixes::offers(
                &case,
                &fixes::fix_tasks(),
                &fixes::one_rule("solid/no-destructure")
            )
            .is_empty(),
            "{name}"
        );
    }
    for name in ["set", "string", "union"] {
        let (case, offers) = typed_offers(name, tsrs_answer(name));
        assert!(offers.is_empty(), "{name}: {offers:?}");
        let (case_all, offers) = typed_offers(name, |_, _| Answer::Yes);
        assert_eq!(case_all.input.source, case.input.source);
        assert_eq!(offers.len(), 1, "{name}");
        let failure = gated(&case, &offers[0], true)
            .unwrap_or_else(|| panic!("{name}: the unproven fix passes the gate"));
        eprintln!("{name}: {}", failure.describe());
        // And TypeScript rejects it over a `Set` (no index signature: TS7053).
        let fixed = offers[0].apply(&case.input.source);
        let typed = fixes::typecheck(&[(&case, vec![fixed])])
            .remove(0)
            .remove(0);
        eprintln!("{name}: types {typed:?}");
        assert_eq!(
            matches!(typed, fixes::Typed::Rejected(_)),
            name != "string",
            "{name}: {typed:?}"
        );
    }
}
