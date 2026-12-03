//! The evaluation fact (`solid_semantic::evaluation`, FACTS2 E) and closed data
//! (`Calls::data`, FACTS2 D) against Solid 2.0.4: the counter harness the #33 reviews (rev5,
//! rev6) built by hand, checked in.
//!
//! Each probe is a module whose component writes `class={(__n++, EXPR)}` on a `<div>` (`__n` a
//! module `let`), rendered as `<Probe p={s()} />`. A timer chain (the harness fires timers when
//! it settles) applies ten states to every source in scope (`true, false, 0, 1, "", "x", null,
//! undefined, true, false`: the signal `s`, the store's `on` (and a new `label` each time),
//! and through `s` the memo `m` and the prop `p`), then writes an unrelated signal five times,
//! then logs `__n`. The fact is
//! asked of `EXPR` on the same module, as a rule asks it (`Host::SOLID`, no bundler premise),
//! and held to the count in the fresh client (DOM) and in the hydrating client:
//!
//! - `Reruns::No` ⇒ the count is 1 (one evaluation per mount, whatever was written);
//! - `Reruns::Yes(evidence)` ⇒ the count is more than 1 (a write of the evidence's source
//!   re-ran it), except for the memos the probes declare over nothing the chain writes
//!   ([`UNWRITTEN`]: `createMemo(() => untrack(s))` is a reactive source whose value never
//!   changes; reading it subscribes, and nothing ever notifies);
//! - `Reruns::Unknown` is not held to anything, but counted.
//!
//! The probes: the rev5/rev6 tables' shapes (const objects, `as const`, `satisfies`,
//! `Object.freeze`, methods, primitive writes, `untrack`, stores, props, joins, conversions),
//! then a generator: every leaf kind the fact decides, alone, in the class-string combinators
//! (`+`, a template, a conditional, `&&`, `.join`, `String`) and in pairs.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, JSXAttribute, JSXAttributeValue};
use oxc_ast_visit::{Visit, walk};
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::evaluation::{Evaluation, Inputs, Reruns};
use solid_semantic::{Imports, Origins, Values, build_scoping};

/// What every probe module declares before its own declarations.
const PRELUDE: &str = r#"import { createSignal, createMemo, createStore, untrack } from "solid-js";
import * as S from "solid-js";
import { log } from "solid-equiv";
const [s, setS] = createSignal<any>(true);
const [u, setU] = createSignal(0);
const m = createMemo(() => s());
const [st, setSt] = createStore<any>({ on: true, label: "l" });
let __n = 0;
const NAME = "n";
const NBSP = "a b";
let lv = "l";
const o = { on: true, label: "lab", inner: { k: "v" } };
const ac = { on: true, label: "ac" } as const;
type F = { on: boolean };
const sat = { on: true } satisfies F;
const fz = Object.freeze({ on: true, label: "fz" });
const fzc = Object.freeze({ on: true } as const);
const meth = { on: true, f() { return s(); } };
const w = { on: true };
export const flip = () => { w.on = !w.on; };
const del = { on: true };
export const drop = () => { delete del.on; };
const getter = { get on() { return s(); } };
const viaStore = { inner: st };
const f = () => s();
const k = () => "k";
"#;

/// The timer chain and the component (after the probe's own declarations).
fn tail(expression: &str) -> String {
    format!(
        r#"const __states: any[] = [true, false, 0, 1, "", "x", null, undefined, true, false];
let __i = 0;
const __step = () => {{
  if (__i < __states.length) {{
    const v = __states[__i++];
    setS(v);
    setSt((d: any) => {{ d.on = v; d.label = "l" + __i; }});
    setTimeout(__step);
  }} else if (__i < __states.length + 5) {{
    __i++;
    setU(__i);
    setTimeout(__step);
  }} else log("evaluations " + __n);
}};
setTimeout(__step);
function Probe(props: any) {{
  return <div class={{(__n++, {expression})}} />;
}}
export const App = () => <Probe p={{s()}} />;
"#
    )
}

fn module(declarations: &str, expression: &str) -> String {
    format!("{PRELUDE}{declarations}\n{}", tail(expression))
}

/// The rev5/rev6 probes (`rev5-facts-pr33.md`, `rev6-facts-pr33.md`), in this harness's terms:
/// (id, declarations, expression).
const SEEDS: &[(&str, &str, &str)] = &[
    ("O1 plain const", "", r#""base " + (o.on ? "on" : "")"#),
    (
        "O2 member mutated later",
        "",
        r#""base " + (w.on ? "on" : "")"#,
    ),
    ("O3 getter", "", r#""base " + (getter.on ? "on" : "")"#),
    (
        "O4 method beside on",
        "",
        r#""base " + (meth.on ? "on" : "")"#,
    ),
    ("O4b method call", "", r#""base " + (meth.f() ? "on" : "")"#),
    ("O5 nested", "", r#""base " + o.inner.k"#),
    (
        "O5b nested store",
        "",
        r#""base " + (viaStore.inner.on ? "on" : "")"#,
    ),
    ("O7c freeze literal", "", r#""base " + (fz.on ? "on" : "")"#),
    ("O9 let", "", r#""base " + lv"#),
    (
        "O12 member is a read",
        "const rd = { on: s() };",
        r#""base " + (rd.on ? "on" : "")"#,
    ),
    ("O13 conversion only", "", r#"`${o.label} x`"#),
    (
        "O13b conversion and signal",
        "",
        r#"`${o.label} ${s() ? "a" : ""}`"#,
    ),
    (
        "O14 closed join",
        "",
        r#"[o.label, o.on ? "on" : ""].join(" ")"#,
    ),
    (
        "O15 closed and signal",
        "",
        r#"[o.label, s() ? "on" : ""].join(" ")"#,
    ),
    ("O18 delete", "", r#""base " + (del.on ? "on" : "")"#),
    ("R7 const on", "", r#""base " + (o.on ? "on" : "")"#),
    ("R13 store member", "", r#""base " + (st.on ? "on" : "")"#),
    ("R14 getter object", "", r#"`${getter.on}`"#),
    ("TS1 as const", "", r#""base " + (ac.on ? "on" : "")"#),
    ("TS2 satisfies", "", r#""base " + (sat.on ? "on" : "")"#),
    (
        "TS5 freeze as const",
        "",
        r#""base " + (fzc.on ? "on" : "")"#,
    ),
    (
        "U1 untrack join",
        "",
        r#"[o.label, untrack(() => (s() ? "on" : ""))].join(" ")"#,
    ),
    (
        "U2 untrack plus",
        "",
        r#""base " + untrack(() => (s() ? "on" : ""))"#,
    ),
    (
        "U3 untrack alias",
        "const u2 = untrack;",
        r#""base " + u2(() => (s() ? "on" : ""))"#,
    ),
    (
        "U4 namespace untrack",
        "",
        r#""base " + S.untrack(() => (s() ? "on" : ""))"#,
    ),
    (
        "U7 tracked argument",
        "",
        r#""base " + untrack((s(), () => "x"))"#,
    ),
    (
        "U8 memo over untrack",
        "const um = createMemo(() => untrack(s));",
        r#""base " + (um() ? "on" : "")"#,
    ),
    ("U9 memo tracked", "", r#""base " + (m() ? "on" : "")"#),
    (
        "U10 IIFE untrack",
        "",
        r#""base " + (() => untrack(() => (s() ? "on" : "")))()"#,
    ),
    (
        "U11 untrack beside a read",
        "",
        r#"untrack(() => "a") + (s() ? "b" : "")"#,
    ),
    (
        "J1 basic join",
        "",
        r#"["base", s() ? "on" : ""].join(" ")"#,
    ),
    (
        "J5b filter Boolean",
        "",
        r#"["base", s() && "on"].filter(Boolean).join(" ")"#,
    ),
    ("J7 const join", "", r#"["base", NAME].join(" ")"#),
    (
        "J10 && without filter",
        "",
        r#"["base", s() && "on"].join(" ")"#,
    ),
    (
        "T1 String of const",
        "",
        r#"String(NBSP) + (s() ? " on" : "")"#,
    ),
    (
        "T2 trim of const",
        "",
        r#"NBSP.trim() + (s() ? " on" : "")"#,
    ),
    ("T3 String literal", "", r#"String("a b")"#),
    ("P1 props member", "", r#""base " + (props.p ? "on" : "")"#),
    (
        "P2 props in join",
        "",
        r#"["base", props.p ? "on" : ""].join(" ")"#,
    ),
    ("C1 local function", "", r#""base " + (f() ? "on" : "")"#),
    ("C2 conditional read", "", r#"lv && (s() ? "on" : "")"#),
    (
        "C3 decided branch",
        "const OFF = false;",
        r#"OFF && s() ? "on" : "off""#,
    ),
    (
        "C4 typeof global",
        "",
        r#"typeof window === "undefined" ? "server" : "client""#,
    ),
    (
        "C5 unrelated read only",
        "",
        r#""base " + (u() > 100 ? "x" : "")"#,
    ),
];

/// The memos whose own sources the chain never writes (see the module documentation).
const UNWRITTEN: &[&str] = &["um"];

/// Leaves for the generator: (name, expression).
const LEAVES: &[(&str, &str)] = &[
    ("literal", r#""a""#),
    ("const", "NAME"),
    ("const NBSP", "NBSP"),
    ("let", "lv"),
    ("closed", "o.label"),
    ("closed bool", "o.on"),
    ("as const", "ac.label"),
    ("satisfies", "sat.on"),
    ("frozen", "fz.label"),
    ("written closed", "w.on"),
    ("method beside", "meth.on"),
    ("signal", "s()"),
    ("memo", "m()"),
    ("store", "st.on"),
    ("store label", "st.label"),
    ("props", "props.p"),
    ("untrack", "untrack(() => s())"),
    ("untrack ref", "untrack(s)"),
    ("namespace untrack", "S.untrack(s)"),
    ("local call", "f()"),
    ("getter", "getter.on"),
    ("typeof", "typeof window"),
    ("template", "`t${NAME}`"),
    ("join", r#"[NAME, "x"].join(" ")"#),
    ("String", "String(NAME)"),
];

/// Combinators for the generator: `{}` is the leaf.
const COMBINATORS: &[&str] = &[
    "{}",
    r#""base " + {}"#,
    "`x ${{}} y`",
    r#"{} ? "a" : "b""#,
    r#"({}) && "on""#,
    r#"[{}, "c"].join(" ")"#,
    r#"[{}, "c"].filter(Boolean).join(" ")"#,
    "String({})",
    r#""k" + ({} ? " on" : "")"#,
];

/// Every probe: (id, module source).
fn probes() -> Vec<(String, String)> {
    let mut probes: Vec<(String, String)> = SEEDS
        .iter()
        .map(|(id, declarations, expression)| ((*id).to_owned(), module(declarations, expression)))
        .collect();
    for (leaf, value) in LEAVES {
        for (index, combinator) in COMBINATORS.iter().enumerate() {
            let expression = combinator.replace("{}", value);
            probes.push((format!("G {leaf} #{index}"), module("", &expression)));
        }
    }
    // Pairs: every leaf beside a decided one and beside a tracked one.
    for (left, value) in LEAVES {
        for (right, other) in [("closed", "o.label"), ("signal", "s()"), ("const", "NAME")] {
            let expression = format!(r#"{value} + " " + {other}"#);
            probes.push((format!("G {left} + {right}"), module("", &expression)));
        }
    }
    probes
}

/// The fact's answer for the probe's `EXPR` (the second operand of the class's sequence), and
/// the name of its evidence's binding.
fn answer(source: &str) -> (Reruns, Option<String>) {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let inputs = Inputs {
        scoping: &scoping,
        calls: &calls,
        values: &values,
        origins: &origins,
        imports: &imports,
    };
    struct Find<'s, 'f> {
        inputs: &'s Inputs<'f>,
        evaluation: Evaluation,
        found: Option<Reruns>,
    }
    impl<'a> Visit<'a> for Find<'_, '_> {
        fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
            if attribute.is_identifier("class")
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(expression) = container.expression.as_expression()
                && let Expression::SequenceExpression(sequence) = expression.get_inner_expression()
            {
                self.found = Some(self.evaluation.of(self.inputs, &sequence.expressions[1]));
            }
            walk::walk_jsx_attribute(self, attribute);
        }
    }
    let mut find = Find {
        inputs: &inputs,
        evaluation: Evaluation::new(),
        found: None,
    };
    find.visit_program(&module.program);
    let found = find.found.expect("the probe's class expression");
    let name = match found {
        Reruns::Yes(evidence) => Some(scoping.symbol_name(evidence.symbol).to_owned()),
        _ => None,
    };
    (found, name)
}

/// The count a scenario logged.
fn counted(logs: &serde_json::Value, scenario: &str) -> Option<u64> {
    let (_, lines) = logs
        .as_object()?
        .iter()
        .find(|(name, _)| name.starts_with(scenario))?;
    lines.as_array()?.iter().find_map(|line| {
        line.as_str()?
            .strip_prefix("order log evaluations ")?
            .parse()
            .ok()
    })
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn evaluation_agrees_with_the_runtime() {
    let ours = Backend::parse("ours").unwrap();
    let probes = probes();
    let cases: Vec<CaseInput> = probes
        .iter()
        .enumerate()
        .map(|(index, (_, source))| {
            CaseInput::single(Input {
                path: format!("evaluation/{index}.tsx").into(),
                filename: format!("evaluation-{index}.tsx"),
                source: source.clone(),
                kind: InputKind::Jsx,
            })
        })
        .collect();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 8,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let results = run(&cases, &config);
    let (mut yes, mut no, mut unknown) = (0usize, 0usize, 0usize);
    let mut failures = Vec::new();
    for ((id, source), result) in probes.iter().zip(&results) {
        assert!(!result.crashed(), "{id}: {:?}", result.crash);
        let (fact, evidence) = answer(source);
        let unwritten = evidence.is_some_and(|name| UNWRITTEN.contains(&name.as_str()));
        let logs = result.logs.as_ref().expect("the logs");
        for scenario in ["client a:dom", "hydrate a:domH"] {
            let Some(count) = counted(logs, scenario) else {
                failures.push(format!("{id} ({scenario}): no count logged"));
                continue;
            };
            let held = match fact {
                Reruns::Yes(_) if unwritten => count == 1,
                Reruns::Yes(_) => count > 1,
                Reruns::No(_) => count == 1,
                Reruns::Unknown(_) => true,
            };
            if !held {
                failures.push(format!(
                    "{id} ({scenario}): {fact:?} but {count} evaluations\n{}",
                    source
                        .lines()
                        .find(|line| line.contains("class={"))
                        .unwrap_or_default()
                ));
            }
        }
        match fact {
            Reruns::Yes(_) => yes += 1,
            Reruns::No(_) => no += 1,
            Reruns::Unknown(_) => unknown += 1,
        }
    }
    eprintln!(
        "evaluation: {} probes, {yes} Yes, {no} No, {unknown} Unknown",
        probes.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Not vacuous: both answers are decided on many probes.
    assert!(yes >= 60 && no >= 60, "{yes} Yes, {no} No");
}
