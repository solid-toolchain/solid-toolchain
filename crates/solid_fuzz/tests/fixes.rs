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

/// The gate's inputs on which TypeScript 6.0.3's and 7.0.2's pragma scanners disagree on
/// whether they check the file (`fixes::pragmas`): `<key> ts6=<checks> ts7=<checks>`. Exact: a
/// new one fails the gate (a rule that relies on TypeScript checking such a file must answer
/// Unknown there), and so does a listed one that no longer disagrees.
const KNOWN_PRAGMAS: &[&str] = &[
    // #170 review: `// @ts-nocheck2`, written to disagree. no-destructure answers Unknown on
    // the pragma there and withholds its fix (the reproduction's contract).
    "crates/solid_fuzz/fixes/no-destructure-nocheck-digit.tsx ts6=true ts7=false",
];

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
    let pragmas: Vec<String> = stats
        .pragmas
        .iter()
        .map(|pragma| format!("{} ts6={} ts7={}", pragma.key, pragma.ts6, pragma.ts7))
        .collect();
    assert_eq!(
        pragmas, KNOWN_PRAGMAS,
        "the inputs on which TypeScript 6's and 7's pragma scanners disagree moved"
    );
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

/// #60: a fix must leave every next-node directive before the node it preceded. The check
/// reads the tools' own spellings, so a directive the classifier misses fails it.
#[test]
fn a_directive_stays_on_its_node() {
    let source = "f({\n  // deno-fmt-ignore\n  a: 1,\n  b: 2,\n});\n";
    let input = case(source).input;
    let edit = |from: &str, to: &str| {
        let start = source.find(from).expect("in the source");
        fixes::Edit {
            start,
            end: start + from.len(),
            replacement: to.to_owned(),
        }
    };
    // The node after the directive removed: the directive now applies to `b`.
    assert_eq!(
        fixes::moved_directive(&input, &[edit("  a: 1,\n", "")]).as_deref(),
        Some("// deno-fmt-ignore")
    );
    // An edit that rewrites the node from its first token is the node rewritten (a rename);
    // text inserted before it is another node the directive now applies to.
    assert!(fixes::moved_directive(&input, &[edit("a: 1", "c: 0, a: 1")]).is_none());
    assert_eq!(
        fixes::moved_directive(
            &input,
            &[fixes::Edit {
                start: source.find("a: 1").unwrap(),
                end: source.find("a: 1").unwrap(),
                replacement: "c: 0, ".to_owned(),
            }]
        )
        .as_deref(),
        Some("// deno-fmt-ignore")
    );
    // The node after it kept: another sibling removed, the node renamed in place, whitespace.
    assert!(fixes::moved_directive(&input, &[edit("  b: 2,\n", "")]).is_none());
    assert!(fixes::moved_directive(&input, &[edit("a", "aa")]).is_none());
    assert!(fixes::moved_directive(&input, &[edit("\n  a", "\n\n  a")]).is_none());
    // Every spelling of the gate's own list, and a plain comment.
    for directive in [
        "// @ts-expect-error",
        "// @ts-ignore",
        "// biome-ignore lint: x",
        "// eslint-disable-next-line",
        "// prettier-ignore",
        "// oxlint-disable-next-line",
        "/* istanbul ignore next */",
        "/* c8 ignore next */",
        "// dprint-ignore",
        "// v8 ignore next",
        "// deno-fmt-ignore",
    ] {
        let source = format!("f({{\n  {directive}\n  a: 1,\n  b: 2,\n}});\n");
        let start = source.find("  a: 1").unwrap();
        let removal = fixes::Edit {
            start,
            end: start + "  a: 1,\n".len(),
            replacement: String::new(),
        };
        assert_eq!(
            fixes::moved_directive(&case(&source).input, &[removal]).as_deref(),
            Some(directive)
        );
    }
    let plain = "f({\n  // a note\n  a: 1,\n  b: 2,\n});\n";
    let start = plain.find("  a: 1").unwrap();
    let removal = fixes::Edit {
        start,
        end: start + "  a: 1,\n".len(),
        replacement: String::new(),
    };
    assert!(fixes::moved_directive(&case(plain).input, &[removal]).is_none());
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
    let source = "export function List(props) { return <ul>{Array.from(props.items).map((item) => <li>{typeof item === \"string\" && item}</li>)}</ul>; }\n";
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

#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_destructured_call_keeps_its_receiver() {
    // F1's input: the parameter fix would keep the call unbound, `(0, props.show)()`. Since
    // #247 (train 6, B2) no-destructure withholds the parameter fix whenever a key is not
    // constant (`label={label()}` follows a signal), so the rule reports and offers no fix.
    // The receiver-keeping edit is unreachable until a premise brings the fix back (#247, C1).
    let source = "import { createSignal } from 'solid-js';\nconst [label, setLabel] = createSignal('x');\nexport { setLabel };\nfunction Spinner({ show, label }) { return <i>{show()}{label}</i>; }\nexport function App({ show }) { return <Spinner show={show} label={label()} />; }\n";
    assert!(no_offer(
        source,
        "solid/no-destructure",
        "Use `props` and read each prop where it is used",
    ));
}

/// Whether `rule` offers no `fix` on `source` (withheld).
fn no_offer(source: &str, rule: &str, fix: &str) -> bool {
    let case = case(source);
    !fixes::offers(&case, &fixes::fix_tasks(), &fixes::one_rule(rule))
        .into_iter()
        .any(|offer| offer.fix == fix)
}

// Review round 2 (rev-pr40): the fix check's equivalences hide nothing but the declared change.

fn fix_of(source: &str, rule: &str, fix: &str) -> (Case, Offer) {
    offer(source, rule, fix)
}

/// A fix the rule withholds on `source` (the fix-offer gate, #232 part A: the module patches,
/// observes or reaches a built-in F4 tracks), replayed: `rule`'s `fix` on `template` (the same
/// shape without what F4 sees), its edits `edits` on `source`. For a probe of the check itself,
/// whose module needs what F4 sees.
fn withheld_replay(
    source: &str,
    rule: &str,
    fix: &str,
    template: &str,
    edits: &[(&str, &str)],
) -> (Case, Offer) {
    let case = case_of(source);
    assert!(
        fixes::offers(&case, &fixes::fix_tasks(), &fixes::one_rule(rule))
            .iter()
            .all(|offer| offer.fix != fix),
        "{rule} offers `{fix}` on {source}: the gate should withhold it"
    );
    let (_, template) = fix_of(template, rule, fix);
    let offer = with_edits(&case, &template, edits);
    (case, offer)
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

    // A spread's constant listener becomes the attribute. F4 takes the string on an `on…`
    // attribute for code: the gate withholds the fix (#232 part A); replayed by hand.
    let source = "// @ts-nocheck\nexport function A() { return <u {...{ title: \"t\" }} onClick=\"code()\">x</u>; }\n";
    let case = case_of(source);
    assert!(
        fixes::offers(
            &case,
            &fixes::fix_tasks(),
            &fixes::one_rule("solid/event-handlers")
        )
        .is_empty()
    );
    let (_, template) = fix_of(
        "// @ts-nocheck\nexport function A(props) { return <div onclick={() => props.a(1)}>x</div>; }\n",
        "solid/event-handlers",
        "Rename `onclick` to `onClick`",
    );
    let offer = Offer {
        fix: "Rename `onClick` to `onclick`".to_owned(),
        ..with_edits(&case, &template, &[("onClick", "onclick")])
    };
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
    // The handler's call changes: seen when the element is clicked on the first render. (The
    // fixed child on an element of its own: a handler beside it withholds the fix, #241.)
    let source = "export function Row(props) { const v = props.v; return <i onClick={() => props.a(1)}><b>{v}</b></i>; }\n";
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
    let source = "export function List(props) { return <ul>{Array.from(props.items).map((item) => <li onClick={() => props.pick(item)}>{typeof item === \"string\" && item}</li>)}</ul>; }\n";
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
    // (The offer's template: this test's own offer, relabelled as no-destructure's fix. The
    // parameter fix it used to borrow is withheld since #247, train 6.)
    let template = Offer {
        rule: "solid/no-destructure".to_owned(),
        fix: "Use `props` and read each prop where it is used".to_owned(),
        ..offer.clone()
    };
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
    let source = "import { onCleanup } from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\nexport function Row(props) { const v = props.v; if (!isServer) onCleanup(() => { throw new Error(\"late\"); }); return <i>{v}</i>; }\n";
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
    // The fixed child on an element of its own, the handler's event unread: #241 keeps the fix
    // only there.
    let source = "export function Row(props) { const v = props.v; return <i onClick={() => { props.a(1); props.b(2); props.close(); props.pick({ id: 1 }, [1, 2]); console.log(\"original\"); }}><b>{v}</b></i>; }\n";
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
    // The handler's own DOM write, under another first-render fix (a handler that reaches its
    // element keeps no `reactivity` fix, #241).
    let source = "export function A(props) { if (!props.x) return <b>none</b>; return <i onClick={(e) => { e.currentTarget.setAttribute(\"title\", \"t\"); }}>{props.x}</i>; }\n";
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
        "{:?}",
        runtime(&case, &offer)
    );
    behaviour_fails(
        &case,
        &rewritten(&case, &offer, "\"title\", \"t\"", "\"title\", \"u\""),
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
    // A class's `constructor` reaches `Function` (F4): the gate withholds the fix here, so it
    // is replayed from the same element without the classes.
    let source = "// @ts-nocheck\nclass Stream { constructor(id) { this.id = id; } }\nclass Track { constructor(id) { this.id = id; } }\nconst one = new Stream(1);\nconst same = new Stream(1);\nexport const A = () => <label className=\"a\"><video prop:srcObject={one} /><audio prop:srcObject={one} /><canvas prop:data={{ n: 1 }} /></label>;\n";
    let (case, offer) = withheld_replay(
        source,
        "solid/no-react-specific-props",
        "Rename `className` to `class`",
        "// @ts-nocheck\nexport const A = () => <label className=\"a\">x</label>;\n",
        &[("className", "class")],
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
    // sol-pr40 P1 pinned F1's bound fix on this reproduction. Since #247 (train 6, B2) the
    // parameter fix is withheld here, so there is no offer to pin; the pin's own contract is
    // still exercised by the other pinned fixes. Follow-up: re-pin on another rule's fix.
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixes/no-destructure-call.tsx"),
    )
    .expect("the reproduction");
    assert!(no_offer(
        &source,
        "solid/no-destructure",
        "Use `props` and read each prop where it is used",
    ));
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
    cross_module_under(name, files, solid_semantic::host::Known::Known(false))
}

/// [`cross_module`] with the project's `hydratable` as given: a list read from props may be a
/// different list on the server than on the client, so under hydration that is not attested
/// off, the fix is withheld (#232).
fn cross_module_under(
    name: &str,
    files: &[(&str, &str)],
    hydratable: solid_semantic::host::Known<bool>,
) -> (Case, Option<Offer>) {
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
        render: solid_semantic::host::RenderConfig {
            hydratable,
            ..solid_semantic::host::RenderConfig::default()
        },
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
        // Under unknown hydration the same list is withheld: the server's may differ (#232).
        let (_, unknown) = cross_module_under(name, &files, solid_semantic::host::Known::Unknown);
        assert!(unknown.is_none(), "{name}: offered with hydration unknown");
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
        "{i() + 1}:{typeof x === \"string\" && x}\n          </li>\n        )",
        "{n}:{typeof x === \"string\" && x}\n          </li>\n        ))(i() + 1)",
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
/// (`Failure::Types`): a read of the wrong type (a number where a string is due), FP-PF3's
/// annotated index.
#[test]
#[ignore = "runs the type half's Node script (`pnpm install`): CI's solid-equiv job"]
fn a_fix_typescript_rejects_fails() {
    // A native element's attribute: a component's prop or a handler gets no fix (#241). The
    // attribute takes a string or `undefined`, so the fix TypeScript rejects writes a number.
    let source = "export function Wrapped(props: { text?: string }) {\n  const a = props.text!;\n  return <b><i title={a} /></b>;\n}\n";
    let (case, offer) = offer(source, "solid/reactivity", "Read `props.text` here");
    assert!(fixes::type_checked(&case));
    let fixed = offer.apply(source);
    assert!(fixed.contains("title={(props.text!)}"), "{fixed}");
    let dropped = rewritten(&case, &offer, "(props.text!)", "(props.text!.length)");
    let answers = fixes::typecheck(&[(&case, vec![fixed, dropped.apply(source)])]);
    assert_eq!(answers[0][0], fixes::Typed::Accepted);
    assert!(
        matches!(&answers[0][1], fixes::Typed::Rejected(error)
            if error.starts_with("TS2322 ") && error.ends_with("(tsc 6.0.3, strictNullChecks on)")),
        "{answers:?}"
    );
    // A configuration that rejects the original compares nothing; one that accepts it does:
    // `strictNullChecks` off accepts a read of a nullable value, so a fix's typo fails there.
    let nullable = case_of("export function f(x: string | null) {\n  return x.length;\n}\n");
    let nullable = Case {
        input: Input {
            filename: "input.ts".to_owned(),
            ..nullable.input
        },
        ..nullable
    };
    let typo = nullable.input.source.replace("x.length", "x.lengthh");
    let answers = fixes::typecheck(&[(&nullable, vec![typo])]);
    assert!(
        matches!(&answers[0][0], fixes::Typed::Rejected(error)
            if error.starts_with("TS2551 ") && error.ends_with("(tsc 6.0.3, strictNullChecks off)")),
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

/// The type half's pragma probe: TypeScript 6.0.3 and 7.0.2 read `@ts-nocheck` after a
/// no-break space and with a digit suffix differently (IMPLEMENTER-CHECKLIST P); the canonical
/// pragma, a prose comment naming it and `@ts-check` in JavaScript they read alike.
#[test]
#[ignore = "runs the type half's Node script (`pnpm install`): CI's solid-equiv job"]
fn pragma_scanners_that_disagree_are_flagged() {
    let body = "export const a: number = 1;\n";
    let cases: Vec<Case> = [
        ("canonical", "input.tsx", "// @ts-nocheck\n"),
        ("nbsp", "input.tsx", "//\u{a0}@ts-nocheck\n"),
        ("digit", "input.tsx", "// @ts-nocheck2\n"),
        ("prose", "input.tsx", "// we never use @ts-nocheck here\n"),
        (
            "canonical-then-prose",
            "input.tsx",
            "// @ts-nocheck\n// no @ts-nocheck below\n",
        ),
        ("check-js", "input.jsx", "// @ts-check\n"),
    ]
    .into_iter()
    .map(|(key, filename, pragma)| Case {
        key: key.to_owned(),
        check_js: Some(false),
        input: Input {
            path: key.into(),
            filename: filename.to_owned(),
            kind: InputKind::Jsx,
            source: format!("{pragma}{body}"),
        },
    })
    .collect();
    let flagged: Vec<(String, bool, bool)> = fixes::pragmas(&cases)
        .into_iter()
        .map(|pragma| (pragma.key, pragma.ts6, pragma.ts7))
        .collect();
    assert_eq!(
        flagged,
        [
            ("nbsp".to_owned(), false, true),
            ("digit".to_owned(), true, false)
        ]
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

// #138: the fixes only a project host offers.

/// The host-only rules: their fixes are gated on questions only a project host answers from
/// the installed packages' link facts (`Ask::MissingExport`, `Ask::ExportedBy`,
/// `Ask::Renamed`), so the binding's `check` never offers them and
/// `every_fix_keeps_its_contract` never reaches them.
const HOST_RULES: &[&str] = &["solid/imports", "solid/removed-api"];

/// Every fix the host offers on the fixture project (`crates/solid_fuzz/host/src`), by file,
/// rule and message: exact, under the browser conditions and the node ones, so a fix that
/// silently stops being offered (or a new one) fails the gate.
const HOST_OFFERS: &[(&str, &str, &str)] = &[
    // Joins the other module's braces: a trailing comma, an alias, a multi-line list.
    (
        "imports-alias.jsx",
        "solid/imports",
        "Import it from \"@solidjs/web\"",
    ),
    // #185: used only in a component's children, in a module whose `isServer` reaches JSX.
    (
        "imports-component-children.jsx",
        "solid/imports",
        "Import it from \"@solidjs/web\"",
    ),
    (
        "imports-join.jsx",
        "solid/imports",
        "Import it from \"@solidjs/web\"",
    ),
    // Alone in its declaration: the module rewritten.
    (
        "imports-module-rewritten.jsx",
        "solid/imports",
        "Import it from \"solid-js\"",
    ),
    // The preferred module imported only as a namespace: a declaration of its own.
    (
        "imports-new-declaration.jsx",
        "solid/imports",
        "Import it from \"solid-js\"",
    ),
    // Two broken names in one declaration: each fix alone.
    (
        "imports-two-names.jsx",
        "solid/imports",
        "Import it from \"@solidjs/web\"",
    ),
    (
        "imports-two-names.jsx",
        "solid/imports",
        "Import it from \"@solidjs/web\"",
    ),
    // `equalFn as same`, and `equalFn` written alone (`isEqual as equalFn`).
    (
        "removed-api-alias.jsx",
        "solid/removed-api",
        "Rename 'equalFn' to 'isEqual'",
    ),
    // #185: used only in a component's children, in a module whose `isServer` reaches a `let`.
    (
        "removed-api-component-children.jsx",
        "solid/removed-api",
        "Rename 'equalFn' to 'isEqual'",
    ),
    (
        "removed-api-equalfn.jsx",
        "solid/removed-api",
        "Rename 'equalFn' to 'isEqual'",
    ),
];

/// The fixture project (`crates/solid_fuzz/host`) as a project of its own: its `package.json`
/// and sources copied to a directory outside the repository (the checker skips `target/`),
/// a `.git` so the search of its configs ends there (its JavaScript runs as written: no
/// TypeScript program can emit it), and `node_modules` linked to the workspace's installed
/// Solid 2.0.4 packages (`pnpm install --frozen-lockfile`, the lockfile's store: offline in CI
/// as the other Node gates). Returns the directory and the sources, by file name, sorted.
fn host_project(tag: &str) -> (std::path::PathBuf, Vec<(String, String)>) {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("host");
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("solid-fuzz-host-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("the project's directory");
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).expect("its node_modules");
    std::fs::create_dir_all(dir.join(".git")).expect("its repository");
    std::fs::copy(fixture.join("package.json"), dir.join("package.json")).expect("package.json");
    let store = workspace.join("node_modules/.pnpm");
    for name in ["solid-js", "@solidjs/web", "@solidjs/signals"] {
        let prefix = format!("{}@2.0.4", name.replace('/', "+"));
        let entry = std::fs::read_dir(&store)
            .expect("the workspace's packages (`pnpm install`)")
            .flatten()
            .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
            .unwrap_or_else(|| panic!("{prefix} in {}", store.display()));
        let package = std::fs::canonicalize(entry.path().join("node_modules").join(name))
            .expect("an installed package");
        std::os::unix::fs::symlink(package, dir.join("node_modules").join(name))
            .expect("a package link");
    }
    let mut sources: Vec<(String, String)> = std::fs::read_dir(fixture.join("src"))
        .expect("the fixture's sources")
        .flatten()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(entry.path()).expect("a fixture source");
            (name, text)
        })
        .collect();
    sources.sort();
    for (name, text) in &sources {
        std::fs::write(dir.join("src").join(name), text).expect("a fixture source");
    }
    (std::fs::canonicalize(dir).expect("the project"), sources)
}

/// The host-only rules' reports on `texts` (`src/<name>`), each with the fixes the project
/// offers for it (`Project::fixes`): the project host over the installed packages, resolved
/// under `platform` and loaded as `solid-check` loads them.
fn host_reports(
    dir: &std::path::Path,
    platform: solid_resolve::Platform,
    texts: &[(String, String)],
) -> Vec<Vec<(solid_kernel::Diagnostic, Vec<solid_kernel::Suggestion>)>> {
    let options = solid_resolve::ResolveOptions {
        platform,
        lazy: true,
        ..solid_resolve::ResolveOptions::default()
    };
    let checks = solid_project::Checks {
        rules: HOST_RULES
            .iter()
            .map(|id| {
                solid_compile::RuleSetting::new(
                    solid_compile::check::rule(id).expect("a host-only rule"),
                    solid_kernel::Severity::Warning,
                )
            })
            .collect(),
        project_rules: Vec::new(),
        ..solid_project::Checks::default()
    };
    let resolver = solid_resolve::NodeResolver::new(options).with_workspace(vec![dir.to_owned()]);
    let mut project = solid_project::Project::with_checks(resolver, checks);
    let paths: Vec<String> = texts
        .iter()
        .map(|(name, _)| dir.join("src").join(name).display().to_string())
        .collect();
    project.update_many(
        paths
            .iter()
            .map(String::as_str)
            .zip(texts.iter().map(|(_, text)| text.as_str())),
    );
    let files: Vec<_> = project.graph().files().collect();
    solid_resolve::Packages::new()
        .load_lazy(&mut project, files, |_| solid_resolve::Source::Library);
    paths
        .iter()
        .map(|path| {
            let file = project.graph().file(path).expect("a fixture module");
            project
                .diagnostics(file)
                .into_iter()
                .filter(|diagnostic| HOST_RULES.contains(&diagnostic.code))
                .map(|diagnostic| {
                    let fixes = project
                        .fixes(file, diagnostic)
                        .into_iter()
                        .cloned()
                        .collect();
                    (diagnostic.clone(), fixes)
                })
                .collect()
        })
        .collect()
}

/// A host offer as the fix check's [`Offer`]: offered for a web app (the project's builds),
/// first under the DOM task, with the rule's report count before it.
fn host_offer(
    diagnostic: &solid_kernel::Diagnostic,
    suggestion: &solid_kernel::Suggestion,
    reports: usize,
) -> Offer {
    Offer {
        rule: diagnostic.code.to_owned(),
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
        families: [fixes::Family::Web].into_iter().collect(),
        task: "jsx/dom".to_owned(),
        reports,
    }
}

/// #138: every fix `solid/imports` and `solid/removed-api` offer on the fixture project (a
/// project host over the installed Solid 2.0.4 packages), as many as [`HOST_OFFERS`] lists
/// under both platforms' conditions, applied as the project offers it
/// (`Suggestion::apply`), keeps its contract (`fixes::DECLARED`, `Renames::Imports`):
///
/// - the project, checking the fixed source, reports that rule less;
/// - the fixed source compiles wherever the original did, and no directive moves (the static
///   half, `check_offer`);
/// - run under Solid 2.0.4 (`run_pairs`: client, SSR, hydration, every event), the original
///   read as the import meant behaves as the fix, every pair rendered and compared;
/// - TypeScript (the type half's own `typecheck.cjs`, `strict`, Solid's JSX types) accepts
///   the fixed source with its `@ts-nocheck` removed, as a `.tsx`, and rejects the original so
///   for the very name the fix moved (TS2305, TS2724): the rules report only where TypeScript
///   does not check the file, so this is the type half's view of what the fix imports.
#[test]
#[ignore = "runs solid-equiv's Node workers and the installed packages (`pnpm install`): CI's solid-equiv job"]
fn host_only_fixes_keep_their_contract() {
    let (dir, sources) = host_project("gate");
    let mut offered: Vec<(String, String, String)> = Vec::new();
    let mut pairs: Vec<fixes::Pair> = Vec::new();
    let mut by_platform = Vec::new();
    for platform in [
        solid_resolve::Platform::Browser,
        solid_resolve::Platform::Node,
    ] {
        let reports = host_reports(&dir, platform, &sources);
        let mut here = Vec::new();
        for ((name, source), reports) in sources.iter().zip(&reports) {
            for (diagnostic, suggestions) in reports {
                for suggestion in suggestions {
                    here.push((
                        name.clone(),
                        diagnostic.code.to_owned(),
                        suggestion.message.clone(),
                        suggestion.apply(source),
                    ));
                }
            }
        }
        by_platform.push(here);
        if platform != solid_resolve::Platform::Browser {
            continue;
        }
        for ((name, source), reports) in sources.iter().zip(&reports) {
            let case = Case {
                key: format!("host/{name}"),
                check_js: Some(false),
                input: Input {
                    path: dir.join("src").join(name),
                    filename: name.clone(),
                    source: source.clone(),
                    kind: InputKind::Jsx,
                },
            };
            for (diagnostic, suggestions) in reports {
                let count = reports
                    .iter()
                    .filter(|(other, _)| other.code == diagnostic.code)
                    .count();
                for suggestion in suggestions {
                    let offer = host_offer(diagnostic, suggestion, count);
                    // The project's own application is the check's.
                    assert_eq!(offer.apply(source), suggestion.apply(source), "{name}");
                    offered.push((name.clone(), offer.rule.clone(), offer.fix.clone()));
                    pairs.push(fixes::Pair {
                        case: case.clone(),
                        offer,
                    });
                }
            }
        }
    }
    // The same fixes under the node conditions (a server build's resolution).
    assert_eq!(by_platform[0], by_platform[1], "browser vs node offers");
    let mut expected: Vec<(String, String, String)> = HOST_OFFERS
        .iter()
        .map(|(file, rule, fix)| ((*file).to_owned(), (*rule).to_owned(), (*fix).to_owned()))
        .collect();
    expected.sort();
    let mut sorted = offered.clone();
    sorted.sort();
    assert_eq!(sorted, expected, "the fixes the host offers (HOST_OFFERS)");
    for rule in HOST_RULES {
        assert!(
            offered.iter().any(|(_, offered, _)| offered == rule),
            "{rule}"
        );
    }
    // The project checks each fixed source again (each beside the fixture's other modules, at
    // a path of its own): the rule reports less.
    let fixed: Vec<(String, String)> = pairs
        .iter()
        .enumerate()
        .map(|(index, pair)| {
            (
                format!("fixed{index}-{}", pair.case.input.filename),
                pair.offer.apply(&pair.case.input.source),
            )
        })
        .collect();
    // The names each fixed source still imports broken (its other reports), and the source with
    // every fix applied, a pass at a time, as a user applies the project's fixes again.
    let mut broken: Vec<Vec<String>> = Vec::new();
    let mut settled: Vec<String> = Vec::new();
    for ((pair, (name, text)), again) in
        pairs
            .iter()
            .zip(&fixed)
            .zip(host_reports(&dir, solid_resolve::Platform::Browser, &fixed))
    {
        let left = again
            .iter()
            .filter(|(diagnostic, _)| diagnostic.code == pair.offer.rule)
            .count();
        assert!(
            left < pair.offer.reports,
            "{name}: {} reports {left} after `{}` (before: {})\n{text}",
            pair.offer.rule,
            pair.offer.fix,
            pair.offer.reports
        );
        broken.push(
            again
                .iter()
                .map(|(diagnostic, _)| {
                    let at = &text[diagnostic.span.start as usize..diagnostic.span.end as usize];
                    at.trim_matches('"')
                        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                })
                .collect(),
        );
        let mut text = text.clone();
        for _ in 0..8 {
            let reports = host_reports(
                &dir,
                solid_resolve::Platform::Browser,
                &[(name.clone(), text.clone())],
            );
            let Some(fix) = reports[0].iter().find_map(|(_, fixes)| fixes.first()) else {
                break;
            };
            text = fix.apply(&text);
        }
        settled.push(text);
    }
    // The static half, then the runtime half.
    let tasks = fixes::fix_tasks();
    let mut run = Vec::new();
    for pair in &pairs {
        let before = Before::new(&pair.case.input, &tasks);
        match fixes::check_offer(&pair.case, &pair.offer, &before) {
            Verdict::Run => run.push(pair.clone()),
            verdict => panic!(
                "{} ({}): {verdict:?}\n{}",
                pair.case.key,
                pair.offer.fix,
                pair.offer.apply(&pair.case.input.source)
            ),
        }
    }
    let (failures, stats) = fixes::run_pairs(&run, threads());
    for (pair, failure) in run.iter().zip(failures) {
        if let Some(failure) = failure {
            panic!(
                "{} ({}): {}\n--- fixed\n{}",
                pair.case.key,
                pair.offer.fix,
                failure.describe(),
                pair.offer.apply(&pair.case.input.source)
            );
        }
    }
    assert_eq!(stats.pairs, run.len(), "{stats:?}");
    assert_eq!(stats.rendered, run.len(), "every pair renders: {stats:?}");
    assert_eq!(stats.not_comparable, 0, "{stats:?}");
    // The type half on each fixed source, and on its original, unchecked no more.
    let checked = |source: &str| source.replacen("// @ts-nocheck\n", "", 1);
    let accepted = Case {
        key: "host/accepted".to_owned(),
        check_js: Some(false),
        input: Input {
            path: "accepted.tsx".into(),
            filename: "accepted.tsx".to_owned(),
            source: "export {};\n".to_owned(),
            kind: InputKind::Jsx,
        },
    };
    let missing = |error: &str| error.starts_with("TS2305 ") || error.starts_with("TS2724 ");
    let sources: Vec<String> = pairs
        .iter()
        .zip(&settled)
        .flat_map(|(pair, settled)| {
            [
                checked(&pair.offer.apply(&pair.case.input.source)),
                checked(settled),
                checked(&pair.case.input.source),
            ]
        })
        .collect();
    let answers = fixes::typecheck(&[(&accepted, sources.clone())]).remove(0);
    for (((pair, answers), sources), broken) in pairs
        .iter()
        .zip(answers.chunks(3))
        .zip(sources.chunks(3))
        .zip(&broken)
    {
        let what = format!("{} ({})", pair.case.key, pair.offer.fix);
        // The fix alone: accepted, or rejected only for a name the project still reports.
        match &answers[0] {
            fixes::Typed::Accepted => {}
            fixes::Typed::Rejected(error)
                if missing(error)
                    && broken
                        .iter()
                        .any(|name| error.contains(&format!("'{name}'"))) => {}
            answer => panic!(
                "{what}: TypeScript rejects the fix: {answer:?}\n{}",
                sources[0]
            ),
        }
        assert_eq!(
            answers[1],
            fixes::Typed::Accepted,
            "{what}: TypeScript rejects every fix applied\n{}",
            sources[1]
        );
        assert!(
            matches!(&answers[2], fixes::Typed::Rejected(error) if missing(error)),
            "{what}: the original, checked: {:?}",
            answers[2]
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first fix the host offers on the fixture `file` (browser conditions), as a case and
/// an offer of the fix check.
fn host_fix(dir: &std::path::Path, sources: &[(String, String)], file: &str) -> (Case, Offer) {
    let at = sources
        .iter()
        .position(|(name, _)| name == file)
        .expect("a fixture");
    let reports = host_reports(dir, solid_resolve::Platform::Browser, sources).remove(at);
    let (diagnostic, suggestion) = reports
        .iter()
        .find_map(|(diagnostic, fixes)| Some((diagnostic, fixes.first()?)))
        .unwrap_or_else(|| panic!("no fix offered on {file}"));
    let count = reports
        .iter()
        .filter(|(other, _)| other.code == diagnostic.code)
        .count();
    let case = Case {
        key: format!("host/{file}"),
        check_js: Some(false),
        input: Input {
            path: dir.join("src").join(file),
            filename: file.to_owned(),
            source: sources[at].1.clone(),
            kind: InputKind::Jsx,
        },
    };
    (case, host_offer(diagnostic, suggestion, count))
}

/// #138: the host-only fixes' runtime check is no formality. The original runs with the
/// import it does not link read as meant (`Renames::Imports`), and nothing else is excused: a
/// fix that also changes what renders, drops the specifier instead of moving it, moves another
/// name, or binds another function to the local name fails. Read as written instead (an
/// undefined binding, as the runner loads the unlinked original), the right fix differs too:
/// the reading as meant is what makes the comparison hold.
#[test]
#[ignore = "runs solid-equiv's Node workers and the installed packages (`pnpm install`): CI's solid-equiv job"]
fn a_host_fix_that_changes_more_than_its_import_fails() {
    let (dir, sources) = host_project("probes");
    let (case, offer) = host_fix(&dir, &sources, "imports-join.jsx");
    assert_eq!(offer.fix, "Import it from \"@solidjs/web\"");
    assert!(runtime(&case, &offer).is_none(), "the fix itself");
    behaviour_fails(
        &case,
        &rewritten(&case, &offer, "\"client\"", "\"browser\""),
        "dom",
    );
    // `isServer` left free (the runner's stub for a free name: truthy).
    let dropped = with_edits(
        &case,
        &offer,
        &[("createSignal, isServer }", "createSignal }")],
    );
    assert!(runtime(&case, &dropped).is_some(), "dropped");
    // `createSignal` too, which `@solidjs/web` does not export.
    let both = rewritten(
        &case,
        &offer,
        "import { Dynamic, isServer } from \"@solidjs/web\";\nimport { createSignal } from \"solid-js\";",
        "import { Dynamic, isServer, createSignal } from \"@solidjs/web\";",
    );
    assert!(runtime(&case, &both).is_some(), "both");
    // The same edits under a contract that reads nothing as meant.
    let unmapped = Offer {
        rule: "solid/no-restated-default-options".to_owned(),
        fix: String::new(),
        ..offer.clone()
    };
    assert!(runtime(&case, &unmapped).is_some(), "unmapped");
    let (case, offer) = host_fix(&dir, &sources, "removed-api-equalfn.jsx");
    assert_eq!(offer.fix, "Rename 'equalFn' to 'isEqual'");
    assert!(runtime(&case, &offer).is_none(), "the rename itself");
    let other = rewritten(&case, &offer, "isEqual as equalFn", "untrack as equalFn");
    assert!(runtime(&case, &other).is_some(), "another function");
    let _ = std::fs::remove_dir_all(&dir);
}

/// #170: the reproductions whose locals TypeScript narrows where the fix's property read would
/// not be (a handler, an aliased condition, a type): `solid/no-destructure` (and
/// `solid/reactivity`, which never had the gap) offer no fix there. The old fixes are in the type
/// half's probe below; the gate runs whatever the rules offer on these files.
const NARROWED: &[&str] = &[
    "fixes/no-destructure-narrowed-in-closure.tsx",
    "fixes/no-destructure-aliased-condition.tsx",
    "fixes/no-destructure-typeof-in-type.tsx",
    "fixes/no-destructure-member-narrowed-in-closure.tsx",
    "fixes/reactivity-narrowed-in-closure.tsx",
    // The pre-PR review's: an assertion given a condition, an optional call, a destructured
    // discriminant or an `in` test; a test before a loop's own (a `do`'s body, a `for`'s
    // initializer); an assignment under the source, before or after the destructuring; a
    // destructured discriminant; a pragma TypeScript 7 reads and 6 does not.
    "fixes/no-destructure-assertion-condition.tsx",
    "fixes/no-destructure-loop-test.tsx",
    "fixes/no-destructure-assigned-source.tsx",
    "fixes/no-destructure-nocheck-digit.tsx",
    // The round 2 review's: a `for…of`/`for…in` head's write (TS2339, TS2551), a prop written
    // under `// @ts-nocheck`, and a write through an alias of a props member (both render
    // "after" where the original rendered "before").
    "fixes/no-destructure-for-head.tsx",
    "fixes/no-destructure-write-nocheck.tsx",
    "fixes/no-destructure-write-alias.tsx",
];

#[test]
fn a_narrowing_the_fix_would_lose_gets_no_fix() {
    for path in NARROWED {
        let source =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
                .expect("the reproduction");
        for rule in ["solid/no-destructure", "solid/reactivity"] {
            let offers = fixes::offers(&case(&source), &fixes::fix_tasks(), &fixes::one_rule(rule));
            assert!(
                offers.is_empty(),
                "{path}: {rule} {:?}",
                offers.iter().map(|offer| &offer.fix).collect::<Vec<_>>()
            );
        }
    }
}

/// #171 round 2 review: a binding the facts prove an array may be sparse (`rows.length = 2`):
/// `.map` skips the hole, `<For>` renders a row for it. `solid/prefer-for` reports it, and
/// offers `<For>` only over a dense array made where it is written.
#[test]
fn a_sparse_array_gets_no_for() {
    let path = "fixes/prefer-for-sparse-binding.tsx";
    let source =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
            .expect("the reproduction");
    let offers = fixes::offers(
        &case(&source),
        &fixes::fix_tasks(),
        &fixes::one_rule("solid/prefer-for"),
    );
    assert!(
        offers.is_empty(),
        "{path}: {:?}",
        offers.iter().map(|offer| &offer.fix).collect::<Vec<_>>()
    );
}

/// #170: the type half runs under `noUncheckedIndexedAccess`, with `strictNullChecks` and
/// without, so it sees what a lost narrowing does: the fix `solid/no-destructure` used to offer
/// on an index signature's member is rejected only under `noUncheckedIndexedAccess` (TS18048),
/// and a fix accepted with `strictNullChecks` but rejected without is rejected too.
#[test]
#[ignore = "runs the type half's Node script (`pnpm install`): CI's solid-equiv job"]
fn the_type_half_sees_a_lost_narrowing() {
    let source = "export function Indexed(props: { labels: Record<string, string> }) {\n  const { title } = props.labels;\n  if (!title) return null;\n  return <b onClick={() => console.log(title.length)}>{title}</b>;\n}\n";
    let old_fix = "export function Indexed(props: { labels: Record<string, string> }) {\n  if (!props.labels.title) return null;\n  return <b onClick={() => console.log(props.labels.title.length)}>{props.labels.title}</b>;\n}\n";
    let indexed = case(source);
    let answers = fixes::typecheck(&[(&indexed, vec![old_fix.to_owned()])]);
    assert!(
        matches!(&answers[0][0], fixes::Typed::Rejected(error) if error.starts_with("TS18048 ")),
        "{answers:?}"
    );
    // Accepted with `strictNullChecks`, rejected without it (an `undefined` discriminant
    // narrows nothing there): only the second configuration sees it, and says so.
    let original = "export const n = 1;\n";
    let fixed = "type A = { k: undefined; a: number } | { k: string; b: number };\nexport function f(x: A) {\n  return x.k === undefined ? x.a : x.b;\n}\n";
    let answers = fixes::typecheck(&[(&case(original), vec![fixed.to_owned()])]);
    assert!(
        matches!(&answers[0][0], fixes::Typed::Rejected(error) if error.ends_with("strictNullChecks off)")),
        "{answers:?}"
    );
}

/// #170 review: a `this is` predicate on a props object proven not a union narrows it, so
/// `components-return-once` offers no `<Show>` whose child reads what it narrowed (the
/// fragment, which keeps the conditional, stays), however many aliases the test reads first.
#[test]
fn a_predicate_on_union_free_props_gets_no_show() {
    let path = "fixes/components-return-once-predicate.tsx";
    let source =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
            .expect("the reproduction");
    let offers = fixes::offers(
        &case(&source),
        &fixes::fix_tasks(),
        &fixes::one_rule("solid/components-return-once"),
    );
    assert!(!offers.is_empty(), "the fragment's fix stays");
    for offer in &offers {
        assert!(!offer.fix.contains("<Show>"), "{}", offer.apply(&source));
    }
}

// The fixes a type grant offers (the T-gates, adviser rulings 2026-12-07 §4).

/// The reproductions whose `solid/components-return-once` `<Show>` fix only a type grant offers
/// (`CheckCx::never_blank_renders`): gated on type questions, so the binding's `check` (no type
/// layer) never offers it and `every_fix_keeps_its_contract` never reaches it.
const GRANTED: &[&str] = &[
    "components-return-once-granted-prop.tsx",
    "components-return-once-granted-signal.tsx",
    "components-return-once-granted-union.tsx",
];

/// T7: each granted `<Show>`, offered with every type question answering yes (what tsrs
/// answers there: `tools/types/solid_types_tsrs/tests/components_return_once.rs`), keeps the
/// rule's contract as every other fix does: it compiles wherever the original did and moves no
/// directive (the static half), renders as the original under Solid 2.0.4 (the runtime half),
/// and TypeScript 6.0.3 and 7.0.2, `strictNullChecks` on and off, accept it wherever they accept
/// the original (the type half).
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn type_granted_fixes_keep_their_contract() {
    use solid_check::types::Answer;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixes");
    let built_ins: Vec<String> = [
        "For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic",
        "Errored",
    ]
    .iter()
    .map(|name| (*name).to_owned())
    .collect();
    // The rule tests' DOM compile (`solid_check/tests/support`'s `dom_render`).
    let render = solid_semantic::host::RenderConfig {
        generate: solid_semantic::host::Known::Known(solid_semantic::host::OutputMode::Dom),
        server_directive: solid_semantic::host::Known::Known(Some("use server".to_owned())),
        server_installs_dom: solid_semantic::host::Known::Known(false),
        effect_wrapper: solid_semantic::host::Known::Known(true),
        ..solid_semantic::host::RenderConfig::UNKNOWN
    };
    let options = solid_semantic::AnalysisOptions {
        built_ins: &built_ins,
        host: solid_semantic::host::Host {
            render: &render,
            ..solid_semantic::host::Host::default()
        },
        ..solid_semantic::AnalysisOptions::default()
    };
    let rule = solid_check::rule("solid/components-return-once").unwrap();
    let mut pairs: Vec<fixes::Pair> = Vec::new();
    for file in GRANTED {
        let source = std::fs::read_to_string(dir.join(file)).unwrap();
        let allocator = oxc_allocator::Allocator::default();
        let module =
            solid_syntax::parse_source(&allocator, &source, solid_kernel::SourceType::tsx())
                .unwrap();
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let checked = solid_check::run_typed(
            &module,
            &facts,
            None,
            &options,
            &[solid_check::RuleSetting::new(
                rule,
                solid_kernel::Severity::Warning,
            )],
            &solid_check::Shared::default(),
        );
        // The fast facts: the fragment alone; granted: the `<Show>` first.
        let mut fast = checked.diagnostics.clone();
        solid_check::types::resolve_unknown(&mut fast, &checked.pending);
        assert_eq!(fast.len(), 1, "{file}: {fast:#?}");
        assert_eq!(fast[0].suggestions.len(), 1, "{file}");
        let granted: Vec<solid_kernel::Diagnostic> = checked
            .pending
            .iter()
            .flat_map(|case| case.resolve(|_| Answer::Yes).to_vec())
            .collect();
        assert_eq!(granted.len(), 1, "{file}: {granted:#?}");
        let show = &granted[0].suggestions[0];
        assert_eq!(show.message, "Render it with <Show>", "{file}");
        let offer = host_offer(&granted[0], show, 1);
        pairs.push(fixes::Pair {
            case: Case {
                key: format!("crates/solid_fuzz/fixes/{file}"),
                check_js: Some(false),
                input: Input {
                    path: dir.join(file),
                    filename: (*file).to_owned(),
                    source,
                    kind: InputKind::Jsx,
                },
            },
            offer,
        });
    }
    let tasks = fixes::fix_tasks();
    for pair in &pairs {
        let before = Before::new(&pair.case.input, &tasks);
        let verdict = fixes::check_offer(&pair.case, &pair.offer, &before);
        assert!(
            matches!(verdict, Verdict::Run),
            "{}: {verdict:?}\n{}",
            pair.case.key,
            pair.offer.apply(&pair.case.input.source)
        );
    }
    let (failures, stats) = fixes::run_pairs(&pairs, threads());
    for (pair, failure) in pairs.iter().zip(failures) {
        assert!(
            failure.is_none(),
            "{}: {}\n--- fixed\n{}",
            pair.case.key,
            failure
                .map(|failure| failure.describe())
                .unwrap_or_default(),
            pair.offer.apply(&pair.case.input.source)
        );
    }
    // The harness renders each exported component with no props: a granted prop is then
    // `undefined`, and both sides render nothing (`solid_equiv`'s `tests/type_grants.rs` runs
    // the granted shapes with values, before and after an update).
    assert_eq!(stats.pairs, pairs.len(), "{stats:?}");
    assert!(stats.rendered >= 1, "{stats:?}");
    for pair in &pairs {
        let answers =
            fixes::typecheck(&[(&pair.case, vec![pair.offer.apply(&pair.case.input.source)])]);
        assert_eq!(
            answers[0][0],
            fixes::Typed::Accepted,
            "{}: TypeScript rejects the fix\n{}",
            pair.case.key,
            pair.offer.apply(&pair.case.input.source)
        );
    }
}

/// #350: a fix that moves what the first render does from the element's creation into a
/// computation (no-destructure's member fix: a local's read into an effect; the
/// components-return-once fixes: the returned branch into `<Show>` or a fragment) changes which
/// DOM methods and built-ins the runtime calls, and in what order, with no prop changing. A
/// patch in the module sees it: each fix renders the same unpatched, the rule withholds it
/// under the patch (`CheckCx::builtins_intact`), and main's fix there fails the check on what
/// the patch logs. Each patch wraps the realm's own method and logs to the console of the run
/// that loaded it.
#[test]
#[ignore = "runs solid-equiv's Node workers: CI's solid-equiv job"]
fn a_patched_built_in_withholds_the_fixes_that_move_creation() {
    const SET: &str = "const say = console.log.bind(console);\nconst E = Element.prototype;\nconst set = E.__set || (E.__set = E.setAttribute);\nE.setAttribute = function (n, v) { say(\"set\", n, v); return set.call(this, n, v); };\n";
    const PUSH: &str = "const A = Array.prototype;\nconst push = A.__push || (A.__push = A.push);\nlet pushes = 0;\nA.push = function (...a) { pushes++; return push.apply(this, a); };\nsetTimeout(() => console.log(\"pushes\", pushes));\n";
    for (rule, fix, source, patch) in [
        // The issue's: `title` set when the element is built, then in an effect after `data-a`.
        (
            "solid/no-destructure",
            "Read each member where it is used",
            "function Mailbox(props) {\n  const { title } = props.inbox;\n  return <p data-a={props.label} title={title}>x</p>;\n}\nexport const App = () => <Mailbox inbox={{ title: \"t\" }} label=\"l\" />;\n",
            SET,
        ),
        // A text child inserted by an effect: more pushes onto the runtime's queues.
        (
            "solid/no-destructure",
            "Read each member where it is used",
            "function Mailbox(props) {\n  const { value } = props.inbox;\n  return <p data-a={props.label}>{value}<b /></p>;\n}\nexport const App = () => <Mailbox inbox={{ value: \"t\" }} label=\"l\" />;\n",
            PUSH,
        ),
        (
            "solid/components-return-once",
            "Render the branches with <Show>",
            "export function C(props) { if (props.x) return <i title={props.y}>a</i>; return <b title={props.y}>b</b>; }\n",
            PUSH,
        ),
        (
            "solid/components-return-once",
            "Return one fragment with the condition inside",
            "export function C(props) { if (props.x) return <i title={props.y}>a</i>; return <b title={props.y}>b</b>; }\n",
            PUSH,
        ),
    ] {
        let (control, offered) = offer(source, rule, fix);
        assert!(
            runtime(&control, &offered).is_none(),
            "{rule}: {:?}",
            runtime(&control, &offered)
        );
        let patched = format!("{patch}{source}");
        assert!(no_offer(&patched, rule, fix), "{rule}: {patched}");
        // Main's fix under the patch: the same edit, the patch above it.
        let case = case(&patched);
        let main = Offer {
            edits: vec![fixes::Edit {
                start: 0,
                end: patched.len(),
                replacement: format!("{patch}{}", offered.apply(source)),
            }],
            ..offered.clone()
        };
        behaviour_fails(&case, &main, "console");
    }
}
