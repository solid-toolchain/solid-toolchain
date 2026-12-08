//! The rules' type questions (ARCHITECTURE.md D12) with canned answers: no type layer runs here.
//! Each rule asks only where the facts cannot decide, asks at the identifier's token, and its
//! result with every answer unknown is its fast-facts result.

mod support;
use solid_check::types::{Answer, Ask};
use support::*;

const PREFER_FOR: &str = "solid/prefer-for";
const REACTIVITY: &str = "solid/reactivity";

#[test]
fn prefer_for_asks_at_the_map_token() {
    let source =
        "function List(props) { return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>; }";
    let (_, pending) = check_typed(PREFER_FOR, source, |_, _| Answer::Unknown);
    assert_eq!(pending.len(), 1);
    let question = pending[0].questions[0];
    assert_eq!(question.ask, Ask::ArrayMap);
    assert_eq!(
        &source[question.span.start as usize..question.span.end as usize],
        "map"
    );
}

#[test]
fn prefer_for_only_on_an_array() {
    let source = "export function List(props) { return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>; }";
    // Unknown: the fast-facts result, the same as without the type layer: nothing, since
    // `<For>` over a receiver not proven an array may render nothing (facts-gaps L2).
    let (unknown, _) = check_typed(PREFER_FOR, source, |_, _| Answer::Unknown);
    assert_eq!(unknown, check(PREFER_FOR, source));
    assert!(unknown.is_empty(), "{unknown:#?}");
    // An array: reported, without a fix (a declared type proves no dense array, #171).
    let (array, _) = check_typed(PREFER_FOR, source, |_, _| Answer::Yes);
    assert_eq!(array.len(), 1);
    assert!(array[0].suggestions.is_empty());
    // Not an array (a custom collection's `.map`): not reported.
    let (other, _) = check_typed(PREFER_FOR, source, |_, _| Answer::No);
    assert!(other.is_empty(), "{other:#?}");
}

#[test]
fn prefer_for_asks_nothing_where_the_facts_decide() {
    // Not re-evaluated, a constant literal, no JSX: nothing to ask.
    for source in [
        "const a = <ul>{[\"a\", \"b\"].map((x) => <li>{x}</li>)}</ul>;",
        "function L(props) { return <ul>{props.items.map((x) => x.name)}</ul>; }",
    ] {
        let (diagnostics, pending) = check_typed(PREFER_FOR, source, |_, _| Answer::Yes);
        assert!(diagnostics.is_empty() && pending.is_empty(), "{source}");
    }
}

/// #171: the report is wrong where the receiver is no array, so on a type-only proof
/// (`Ask::ArrayMap`) it needs `Ask::Checked` asked with it (no `@ts-nocheck`, no `noCheck`,
/// `checkJs` for JavaScript), and is never fixed. Under `// @ts-nocheck`, or a pragma
/// TypeScript versions read apart, nothing is asked: no report. A dense array the facts prove
/// is fixed anywhere.
#[test]
fn prefer_for_reports_only_in_a_checked_module() {
    let yes = |_: Ask, _: &str| Answer::Yes;
    let shown = |found: &[solid_kernel::Diagnostic]| -> Vec<usize> {
        found.iter().map(|found| found.suggestions.len()).collect()
    };
    let asked = |pending: &[solid_check::types::Pending]| -> Vec<Vec<Ask>> {
        pending
            .iter()
            .map(|case| case.questions.iter().map(|q| q.ask).collect())
            .collect()
    };
    let tsx = "export function List(props: { items: string[] }) { return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>; }\n";
    let (found, pending) = check_typed(PREFER_FOR, tsx, yes);
    assert_eq!(shown(&found), [0]);
    assert_eq!(
        asked(&pending),
        [[Ask::ArrayMap, Ask::Checked, Ask::Declared, Ask::Declared]]
    );
    // `Ask::Checked` not yes (`noCheck`, a project that does not hold it): nothing.
    for checked in [Answer::No, Answer::Unknown] {
        let answer = |ask: Ask, _: &str| {
            if ask == Ask::Checked {
                checked
            } else {
                Answer::Yes
            }
        };
        assert!(check_typed(PREFER_FOR, tsx, answer).0.is_empty());
    }
    // `// @ts-nocheck`, or a pragma TypeScript 6 and 7 read apart: nothing asked.
    for pragma in ["// @ts-nocheck", "//\u{a0}@ts-nocheck", "// @ts-nocheck2"] {
        let source = format!("{pragma}\n{tsx}");
        let (found, pending) = check_typed(PREFER_FOR, &source, yes);
        assert!(found.is_empty() && pending.is_empty(), "{source}");
    }
    // JavaScript with no pragma: reported where a project checks it, without a fix.
    let jsx = "import { For } from \"solid-js\";\n/** @param {{ items: string[] }} props */\nexport function List(props) { return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>; }\n";
    let (found, pending) = check_typed_as(PREFER_FOR, jsx, solid_kernel::SourceType::jsx(), yes);
    assert_eq!(shown(&found), [0]);
    assert_eq!(
        asked(&pending),
        [[Ask::ArrayMap, Ask::Checked, Ask::Declared, Ask::Declared]]
    );
    let unchecked = |ask: Ask, _: &str| {
        if ask == Ask::Checked {
            Answer::No
        } else {
            Answer::Yes
        }
    };
    let found = check_typed_as(PREFER_FOR, jsx, solid_kernel::SourceType::jsx(), unchecked).0;
    assert!(found.is_empty(), "{found:#?}");
    // A list the facts prove a dense array needs no type answer: fixed anywhere.
    let literal = "// @ts-nocheck\nexport const L = (props) => <ul>{[props.a, props.b].map((x) => <li>{typeof x === \"string\" && x}</li>)}</ul>;\n";
    // Under a host attesting no hydration: props are not proven the same in both builds
    // (#232 (c)).
    let spa = check_typed_under(
        PREFER_FOR,
        literal,
        solid_kernel::SourceType::tsx(),
        spa_render(),
        yes,
    );
    assert_eq!(shown(&spa.0), [1]);
    assert_eq!(shown(&check_typed(PREFER_FOR, literal, yes).0), [0]);
}

/// #171, round 2 and 3 reviews: a declared `string[]` proves no array that runs, nor a dense
/// one. A value may pass through a local function, a cast, `JSON.parse`, an ambient
/// declaration, an unchecked caller or a namespace import, and `.map` skips a hole `<For>`
/// renders (Solid 2.0.4): on a type-only proof, a report at most, never the fix, and only in a
/// module TypeScript checks canonically.
#[test]
fn prefer_for_type_only_proofs_report_without_a_fix() {
    let yes = |_: Ask, _: &str| Answer::Yes;
    for source in [
        "import { rows } from \"./producer.js\";\nexport function View() { return <ul>{rows().map((x) => <li>{x}</li>)}</ul>; }\n",
        "import { external } from \"./producer.js\";\nfunction rows() { return external(); }\nexport function View() { return <ul>{rows().map((x) => <li>{x}</li>)}</ul>; }\n",
        "declare function rows(): string[];\nexport function View() { return <ul>{rows().map((x) => <li>{x}</li>)}</ul>; }\n",
        "function rows(): string[] { return (globalThis as any).rows; }\nexport function View() { return <ul>{rows().map((x) => <li>{x}</li>)}</ul>; }\n",
        "export function View(props: { json: string }) { const rows: string[] = JSON.parse(props.json, (_, v) => v); return <ul>{rows.map((x) => <li>{x}</li>)}</ul>; }\n",
        "import * as Solid from \"solid-js\";\nimport { Ctx } from \"./ctx\";\nexport function View() { const ctx = Solid.useContext(Ctx); return <ul>{ctx.items.map((x) => <li>{x}</li>)}</ul>; }\n",
        "import * as Solid from \"solid-js\";\nexport const Ctx = Solid.createContext<string[]>([]);\nexport function View() { return <ul>{Solid.useContext(Ctx).map((x) => <li>{x}</li>)}</ul>; }\n",
        "import * as Solid from \"solid-js\";\nexport const Ctx = Solid.createContext<string[]>([]);\nexport function View() { const rows = Solid.useContext(Ctx); return <ul>{rows.map((x) => <li>{x}</li>)}</ul>; }\n",
        "export function View(props: { rows: string[] }) { return <ul>{props.rows.map((x) => <li>{x}</li>)}</ul>; }\n",
        "export function View(props: { render: (rows: string[]) => any }) { return props.render([]); }\nexport function Rows(rows: string[]) { return <ul>{rows.map((x) => <li>{x}</li>)}</ul>; }\n",
        // A checked, local producer of a sparse array: `.map` skips the hole, `<For>` renders it.
        "function rows(): string[] { const result: string[] = []; result.length = 1; return result; }\nexport function View() { return <ul>{rows().map((x) => <li>{x ?? \"hole\"}</li>)}</ul>; }\n",
        // An imported, checked producer: reported again (round 2 had lost it).
        "import { rows } from \"./rows\";\nexport function View() { return <ul>{rows().map((x) => <li>{x}</li>)}</ul>; }\n",
        "import { createSignal } from \"solid-js\";\nexport function View() { const [rows] = createSignal<string[]>([]); return <ul>{rows().map((x) => <li>{x}</li>)}</ul>; }\n",
    ] {
        let (found, _) = check_typed(PREFER_FOR, source, yes);
        assert_eq!(found.len(), 1, "{source}");
        assert!(found[0].suggestions.is_empty(), "{source}\n{found:#?}");
        // Under a canonical `// @ts-nocheck`: nothing, and nothing asked.
        let source = format!("// @ts-nocheck\n{source}");
        let (found, pending) = check_typed(PREFER_FOR, &source, yes);
        assert!(found.is_empty() && pending.is_empty(), "{source}");
    }
    // An array-typed assertion is a type's word too: reported without a fix where TypeScript
    // checks the module, nothing under `// @ts-nocheck`.
    let cast = "import { rows } from \"./producer.js\";\nexport function View() { return <ul>{(rows() as string[]).map((x) => <li>{x}</li>)}</ul>; }\n";
    let (found, _) = check_typed(PREFER_FOR, cast, yes);
    assert_eq!(found.len(), 1);
    assert!(found[0].suggestions.is_empty());
    let cast = format!("// @ts-nocheck\n{cast}");
    let (found, pending) = check_typed(PREFER_FOR, &cast, yes);
    assert!(found.is_empty() && pending.is_empty(), "{found:#?}");
}

const CUSTOM: &str = r#"import { useCounter } from "./counter";
export function Counter() {
  const count = useCounter();
  const value = count();
  return <p>{value}</p>;
}"#;

#[test]
fn reactivity_a_custom_accessor_read_once() {
    // The fast facts cannot know `count` is an accessor: silent without the type layer.
    assert!(check(REACTIVITY, CUSTOM).is_empty());
    let (unknown, pending) = check_typed(REACTIVITY, CUSTOM, |_, _| Answer::Unknown);
    assert!(unknown.is_empty());
    assert_eq!(pending.len(), 1);
    let question = pending[0].questions[0];
    assert_eq!(question.ask, Ask::Accessor);
    assert_eq!(
        &CUSTOM[question.span.start as usize..question.span.end as usize],
        "count"
    );
    // Proven an accessor: reported. No fix: a type proves nothing of what a call runs.
    let (found, _) = check_typed(REACTIVITY, CUSTOM, |_, token| {
        if token == "count" {
            Answer::Yes
        } else {
            Answer::No
        }
    });
    assert_eq!(spans(CUSTOM, &found), ["value"]);
    assert!(
        found[0].message.contains("the accessor's value"),
        "{}",
        found[0].message
    );
    assert!(found[0].suggestions.is_empty());
    // Not an accessor (`() => T` written out, a plain function): silent.
    let (none, _) = check_typed(REACTIVITY, CUSTOM, |_, _| Answer::No);
    assert!(none.is_empty());
}

#[test]
fn reactivity_a_member_accessor_and_a_derived_read() {
    let source = r#"export function Badge(props: { count: () => number }) {
  const n = props.count();
  const label = `${n} items`;
  const twice = props.count() * 2;
  return <p title={label}>{n}{twice}</p>;
}"#;
    let (found, pending) = check_typed(REACTIVITY, source, |ask, token| {
        assert_eq!(ask, Ask::Accessor);
        assert_eq!(token, "count");
        Answer::Yes
    });
    // `label` is computed from `n` (a local, not a read): not a capture of its own.
    assert_eq!(spans(source, &found), ["n", "twice"]);
    assert_eq!(pending.len(), 2);
    // Neither is inlined: an accessor by its type only, a computed value.
    assert!(found.iter().all(|found| found.suggestions.is_empty()));
}

#[test]
fn reactivity_asks_a_shared_list_of_candidates_once() {
    // One snapshot used three times, and two calls of one derived function: one case per list
    // of candidates, its questions asked once for every use that hangs on them (opus-pr6 F1).
    let source = r#"import { get, use } from "./hooks";
export function C() {
  const value = get();
  const full = () => `${use()}!`;
  const a = full();
  const b = full();
  return <p title={value}>{value}{a}{a}{b}<i>{value}</i></p>;
}"#;
    let (found, pending) = check_typed(REACTIVITY, source, |ask, _| {
        assert_eq!(ask, Ask::Accessor);
        Answer::Yes
    });
    assert_eq!(
        spans(source, &found),
        ["value", "value", "a", "a", "b", "value"]
    );
    assert_eq!(pending.len(), 2);
    let asked: Vec<(usize, usize)> = pending
        .iter()
        .map(|case| (case.questions.len(), case.yes.len()))
        .collect();
    assert_eq!(asked, [(1, 3), (1, 3)]);
    // Disproven: none of them.
    let (found, _) = check_typed(REACTIVITY, source, |_, _| Answer::No);
    assert!(found.is_empty());
}

#[test]
fn reactivity_known_signals_ask_nothing() {
    let source = r#"import { createSignal } from "solid-js";
export function C() {
  const [count, setCount] = createSignal(0);
  const value = count();
  return <p onClick={() => setCount(1)}>{value}</p>;
}"#;
    let (found, pending) = check_typed(REACTIVITY, source, |_, _| Answer::No);
    assert!(pending.is_empty());
    assert_eq!(spans(source, &found), ["value"]);
}

#[test]
fn reactivity_never_asks_about_unstable_or_called_with_arguments() {
    for source in [
        // `let`: reassigned; a parameter other than the props; arguments; optional call.
        "function C() { let f = get(); const v = f(); return <p>{v}</p>; }",
        "function C(props, other) { const v = other(); return <p>{v}</p>; }",
        "function C() { const f = get(); const v = f(1); return <p>{v}</p>; }",
        "function C() { const f = get(); const v = f?.(); return <p>{v}</p>; }",
        // A snapshot name.
        "function C() { const f = get(); const initialValue = f(); return <p>{initialValue}</p>; }",
    ] {
        let (found, pending) = check_typed(REACTIVITY, source, |_, _| Answer::Yes);
        assert!(
            found.is_empty() && pending.is_empty(),
            "{source}\n{found:#?}"
        );
    }
}

#[test]
fn prefer_for_asks_nothing_about_a_known_array() {
    // Receivers the facts prove arrays (`solid_semantic::origins`): reported, nothing asked,
    // whatever a type layer would answer.
    for (source, receiver) in [
        (
            // Not a literal of constants (whose items never change: not reported at all).
            "const ROWS = [one, 2]; function L(props) { return <ul>{ROWS.map((n) => <li>{props.a}{n}</li>)}</ul>; }",
            "ROWS",
        ),
        (
            "function L(props) { return <ul>{Array.from({ length: props.n }).map(() => <li />)}</ul>; }",
            "Array.from",
        ),
        (
            "function L(props) { return <ul>{[props.a, props.b].map((x) => <li>{typeof x === \"string\" && x}</li>)}</ul>; }",
            "a literal of reads",
        ),
        (
            "function L(props) { return <ul>{Object.entries(props.map).filter(Boolean).map(([k]) => <li>{k}</li>)}</ul>; }",
            "Object.entries(...).filter",
        ),
        (
            "function L(props) { const rows = [props.a] as const; return <ul>{rows.map((x) => <li>{x}</li>)}</ul>; }",
            "as const",
        ),
    ] {
        let (diagnostics, pending) = check_typed(PREFER_FOR, source, |_, _| Answer::No);
        assert!(pending.is_empty(), "{receiver}: {pending:#?}");
        assert_eq!(diagnostics.len(), 1, "{receiver}");
        assert_eq!(diagnostics, check(PREFER_FOR, source), "{receiver}");
    }
}

#[test]
fn prefer_for_asks_about_what_the_facts_do_not_know() {
    for source in [
        // An annotation that is no array type, a parameter, a call's result, a shadowed global.
        "const rows: Rows = [one]; function L(props) { return <ul>{rows.map((n) => <li>{props.a}{n}</li>)}</ul>; }",
        "function L(props) { return <ul>{props.items.filter(Boolean).map((x) => <li>{x}</li>)}</ul>; }",
        "function getRows(a) { return a; } function L(props) { return <ul>{getRows(props.a).map((x) => <li>{x}</li>)}</ul>; }",
        "function L(props) { const Array = props.arrays; return <ul>{Array.from(props.a).map((x) => <li>{x}</li>)}</ul>; }",
    ] {
        let (_, pending) = check_typed(PREFER_FOR, source, |_, _| Answer::Unknown);
        assert_eq!(pending.len(), 1, "{source}");
    }
}

#[test]
fn prefer_for_function_arguments_from_scopes() {
    // A `function` callback reading its own `arguments` gets no fix (`.map`'s third argument);
    // the word elsewhere (a string, a nested function's own) does not stop it.
    // Under a host attesting no hydration (props' lists, #232 (c)).
    let fixed = |source: &str| {
        let (diagnostics, _) = check_typed_under(
            PREFER_FOR,
            source,
            solid_kernel::SourceType::tsx(),
            spa_render(),
            |_, _| Answer::Yes,
        );
        assert_eq!(diagnostics.len(), 1, "{source}");
        !diagnostics[0].suggestions.is_empty()
    };
    assert!(!fixed(
        "function L(props) { return <ul>{[...props.items].map(function (x) { return <li>{arguments.length}</li>; })}</ul>; }"
    ));
    assert!(fixed(
        "export function L(props) { return <ul>{[...props.items].map(function (x) { return <li title=\"arguments\">{typeof x === \"string\" && x}</li>; })}</ul>; }"
    ));
    assert!(fixed(
        "export function L(props) { return <ul>{[...props.items].map(function (x) { return <li onClick={function () { return arguments; }}>{typeof x === \"string\" && x}</li>; })}</ul>; }"
    ));
}

#[test]
fn reactivity_asks_nothing_about_known_callees() {
    // Callees the facts know are no accessor: anything Solid exports, a function or a value of
    // its own type. Nothing asked, nothing reported (what a "no" gives).
    for source in [
        r#"import { createUniqueId } from "solid-js";
function F() { const id = createUniqueId(); return <p id={id}>{id}</p>; }"#,
        r#"import { createSignal } from "solid-js";
function F() { const [host] = createSignal<HTMLElement>(); return <p>{host}</p>; }"#,
        r#"import * as S from "solid-js";
function F() { const id = S.createUniqueId(); return <p>{id}</p>; }"#,
        "function F() { const field = (): { a: number } => ({ a: 1 }); const { a } = field(); return <p>{a}</p>; }",
        "function make() { return 1; } function F() { const n = make(); return <p>{n}</p>; }",
    ] {
        let (diagnostics, pending) = check_typed(REACTIVITY, source, |_, _| Answer::Yes);
        assert!(pending.is_empty(), "{source}: {pending:#?}");
        assert!(diagnostics.is_empty(), "{source}");
    }
}

#[test]
fn reactivity_records_imported_callees() {
    // An imported callee is asked about, with its import, for the project host's summaries.
    let direct = r#"import { useCount as count } from "./counter";
export function F() { const value = count(); return <p>{value}</p>; }"#;
    assert_eq!(
        imported_tokens(REACTIVITY, direct),
        vec![(
            "count".to_owned(),
            "./counter".to_owned(),
            "useCount".to_owned()
        )]
    );
    // `count` is a local holding a call's result: asked, with no import.
    assert!(imported_tokens(REACTIVITY, CUSTOM).is_empty());
    let namespace = r#"import * as hooks from "./hooks";
export function F() { const value = hooks.useValue(); return <p>{value}</p>; }"#;
    assert_eq!(
        imported_tokens(REACTIVITY, namespace),
        vec![(
            "useValue".to_owned(),
            "./hooks".to_owned(),
            "useValue".to_owned()
        )]
    );
    // A local callee carries none.
    let local =
        "export function F(props) { const get = props.get; const v = get(); return <p>{v}</p>; }";
    assert!(imported_tokens(REACTIVITY, local).is_empty());
}

#[test]
fn settling_known_answers_keeps_every_outcome() {
    use solid_check::types::{Pending, Question};
    use solid_kernel::{Diagnostic, Edit, Span, Suggestion};
    // Each outcome's diagnostic carries a fix, which some cases gate on questions of its own
    // (research T4: `Pending::gate`).
    let fix = Suggestion::new("fix", vec![Edit::new(Span::new(0, 1), "x")]);
    let other_fix = Suggestion::new("other", vec![Edit::new(Span::new(0, 1), "y")]);
    let diagnostic = |code| {
        let mut diagnostic = Diagnostic::error(code, Span::new(0, 1), code);
        diagnostic.suggestions = vec![fix.clone(), other_fix.clone()];
        vec![diagnostic]
    };
    // Several diagnostics hanging on the same questions (`CheckCx::ask_shared`).
    let shared = vec![
        Diagnostic::error("yes", Span::new(0, 1), "yes"),
        Diagnostic::error("yes", Span::new(2, 3), "yes, again").with_suggestion(Some(fix.clone())),
    ];
    let shapes: [&[Ask]; 5] = [
        &[],
        &[Ask::Accessor],
        &[Ask::Accessor, Ask::Accessor],
        &[Ask::Accessor, Ask::AcceptsFunction],
        &[Ask::ArrayMap, Ask::Accessor, Ask::AcceptsFunction],
    ];
    let answers = [Answer::Yes, Answer::No, Answer::Unknown];
    for shape in shapes {
        let questions: Vec<Question> = shape
            .iter()
            .enumerate()
            .map(|(index, ask)| Question::new(*ask, Span::new(index as u32, index as u32 + 1)))
            .collect();
        // A fix gate's own question, at the next index.
        let verify = Question::new(
            Ask::Verify(7),
            Span::new(questions.len() as u32, questions.len() as u32 + 1),
        );
        // No gate; a question of its own; one of the case's; both; and two gated fixes.
        let gates: Vec<Vec<(Suggestion, Vec<Question>)>> = vec![
            Vec::new(),
            vec![(fix.clone(), vec![verify])],
            questions
                .first()
                .map(|first| vec![(fix.clone(), vec![*first])])
                .unwrap_or_default(),
            questions
                .first()
                .map(|first| vec![(fix.clone(), vec![*first, verify])])
                .unwrap_or_default(),
            questions
                .last()
                .map(|last| {
                    vec![
                        (fix.clone(), vec![verify]),
                        (other_fix.clone(), vec![*last]),
                    ]
                })
                .unwrap_or_default(),
        ];
        for (yes, no, unknown) in [
            (diagnostic("yes"), Vec::new(), Vec::new()),
            (diagnostic("yes"), diagnostic("no"), diagnostic("unknown")),
            (Vec::new(), diagnostic("no"), diagnostic("unknown")),
            (shared.clone(), Vec::new(), Vec::new()),
            (diagnostic("all"), diagnostic("all"), diagnostic("all")),
        ] {
            for gated in &gates {
                let mut case =
                    Pending::new(questions.clone(), yes.clone(), no.clone(), unknown.clone());
                for (fix, questions) in gated {
                    case.gate(fix.clone(), questions.clone());
                }
                if case.questions.is_empty() {
                    continue;
                }
                let count = case.questions.len();
                // Every question known (one of three answers) or not (None), then every answer
                // to the rest.
                let options = 4usize.pow(count as u32);
                for pick in 0..options {
                    let known: Vec<Option<Answer>> = (0..count)
                        .map(|index| {
                            let digit = pick / 4usize.pow(index as u32) % 4;
                            answers.get(digit).copied()
                        })
                        .collect();
                    let index = |question: &Question| question.span.start as usize;
                    let settled = case.settle(|question| known[index(question)]);
                    for rest in 0..3usize.pow(count as u32) {
                        let other = |question: &Question| {
                            answers[rest / 3usize.pow(index(question) as u32) % 3]
                        };
                        let all =
                            |question: &Question| known[index(question)].unwrap_or(other(question));
                        let expected = case.resolve(all).to_vec();
                        let got = match &settled {
                            solid_check::types::Settled::Decided(found) => found.clone(),
                            solid_check::types::Settled::Open(left) => {
                                assert!(!left.questions.is_empty());
                                assert!(
                                    left.questions
                                        .iter()
                                        .all(|question| known[index(question)].is_none())
                                );
                                left.resolve(other).to_vec()
                            }
                        };
                        assert_eq!(got, expected, "{shape:?} {gated:?} known {known:?}");
                        // A gated fix shows only where each of its questions answers yes.
                        for (gated_fix, gate) in gated {
                            if gate.iter().any(|question| all(question) != Answer::Yes) {
                                assert!(
                                    expected
                                        .iter()
                                        .all(|found| !found.suggestions.contains(gated_fix)),
                                    "{shape:?} {gated:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
