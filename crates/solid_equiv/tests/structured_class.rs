//! `solid/prefer-structured-class` against Solid 2.0.4: every reported shape, and the
//! not-reported shapes the reviews of PR #33 found (gate-pr33, opus-pr33, rev-facts-pr33
//! through rev6, sol-facts-pr33 through sol3), each beside the structured form its report
//! claims renders the same classes (the same parts as a class array; a join's receiver, its
//! `.filter(Boolean)` kept).
//!
//! Each probe writes `class={EXPR}` on an element under a `<section>` whose `ref` keeps the
//! element (so the probe's own element has no `ref`: the rule reads that source as it is). The
//! signals `read`, `active` and `n` start from one of the states `true, false, 0, 1, "", "x",
//! null, undefined` (each probe from five of them), then a timer chain writes them through all
//! ten (`true, false, 0, 1, "", "x", null, undefined, true, false`), the store's `on` with them,
//! and logs the class after each write. Both forms run in the fresh client (DOM), the server
//! (SSR, read back through the HTML parser) and the hydrating client (hydratable SSR, then
//! `hydrate`, then the writes), and their class tokens (as HTML splits them, once each) are
//! compared at every state:
//!
//! - a **reported** probe must be reported, and its two forms must hold the same classes
//!   everywhere;
//! - a **silent** probe must not be reported; when it is marked `differs`, its two forms must
//!   differ somewhere (the witness that the silence is needed); otherwise the silence is a
//!   missed report (an `untrack`, closed data, a correlated pair) and nothing is held.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Document, Severity};
use solid_semantic::AnalysisOptions;

const RULE: &str = "solid/prefer-structured-class";

/// The states the signals go through.
const STATES: &str = r#"[true, false, 0, 1, "", "x", null, undefined, true, false]"#;

/// The initial states each probe starts from (indexes into [`STATES`]).
const INITIAL: [usize; 5] = [0, 1, 2, 5, 6];

/// A probe: its id, its declarations, its tag and extra attributes, the original value, the
/// structured form, and what is expected.
struct Probe {
    id: &'static str,
    declarations: &'static str,
    tag: &'static str,
    extra: &'static str,
    original: &'static str,
    structured: &'static str,
    expect: Expect,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expect {
    Reported,
    /// Silent, and the two forms differ somewhere.
    Differs,
    /// Silent (a missed report or a decline with no witness here).
    Silent,
}

const fn probe(
    id: &'static str,
    original: &'static str,
    structured: &'static str,
    expect: Expect,
) -> Probe {
    Probe {
        id,
        declarations: "",
        tag: "div",
        extra: "",
        original,
        structured,
        expect,
    }
}

const PROBES: &[Probe] = &[
    // ---- Reported: the plugin's shapes and the reviews' reported controls.
    probe(
        "plus",
        r#""btn " + (read() ? "active" : "")"#,
        r#"["btn ", read() ? "active" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "template",
        r#"`btn ${read() ? "active" : ""}`"#,
        r#"["btn ", read() ? "active" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "template-first",
        r#"`${read() ? "on" : "off"} btn`"#,
        r#"[read() ? "on" : "off", " btn"]"#,
        Expect::Reported,
    ),
    probe(
        "plus-both",
        r#""btn " + (read() ? "on" : "off")"#,
        r#"["btn ", read() ? "on" : "off"]"#,
        Expect::Reported,
    ),
    probe(
        "comparison",
        r#""btn " + (n() > 0 ? 'many' : '')"#,
        r#"["btn ", n() > 0 ? "many" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "filtered-join",
        r#"["base", read() && "on"].filter(Boolean).join(" ")"#,
        r#"["base", read() && "on"].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "filtered-number",
        r#"["base", n() && "on"].filter(Boolean).join(" ")"#,
        r#"["base", n() && "on"].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "join",
        r#"["base", read() ? "on" : ""].join(" ")"#,
        r#"["base", read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "branch-boundary",
        r#""comment" + (read() ? " collapsed" : "")"#,
        r#"["comment", read() ? " collapsed" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "memo",
        r#""btn " + (memo() ? "on" : "")"#,
        r#"["btn ", memo() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "store",
        r#""btn " + (store.on ? "on" : "")"#,
        r#"["btn ", store.on ? "on" : ""]"#,
        Expect::Reported,
    ),
    Probe {
        declarations: r#"const BASE = "btn"; const SEP = " ";"#,
        ..probe(
            "const-join",
            r#"[BASE, read() ? "on" : ""].join(SEP)"#,
            r#"[BASE, read() ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    probe(
        "tab",
        r#""a\t" + (read() ? "b" : "")"#,
        r#"["a\t", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "form-feed",
        r#""a\u000C" + (read() ? "b" : "")"#,
        r#"["a\u000C", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "newline-join",
        r#"["a", read() ? "b" : ""].join("\n")"#,
        r#"["a", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "number-prefix",
        r#"1 + (read() ? 2 : 3) + " btn""#,
        r#"[1 + (read() ? 2 : 3), " btn"]"#,
        Expect::Reported,
    ),
    probe(
        "two-parts",
        r#"`${read() ? "a" : "b"} ${active() ? "c" : "d"}`"#,
        r#"[read() ? "a" : "b", " ", active() ? "c" : "d"]"#,
        Expect::Reported,
    ),
    Probe {
        tag: "svg",
        ..probe(
            "svg",
            r#""btn " + (read() ? "on" : "")"#,
            r#"["btn ", read() ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    probe(
        "hole",
        r#"["base", , read() ? "on" : ""].join(" ")"#,
        r#"["base", , read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "null-item",
        r#"["base", null, read() ? "on" : ""].join(" ")"#,
        r#"["base", null, read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "undefined-item",
        r#"["base", undefined, read() ? "on" : ""].join(" ")"#,
        r#"["base", undefined, read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "undefined-branch",
        r#"["base", read() ? "on" : undefined].join(" ")"#,
        r#"["base", read() ? "on" : undefined]"#,
        Expect::Reported,
    ),
    probe(
        "null-filtered",
        r#"["base", read() ? "on" : null].filter(Boolean).join(" ")"#,
        r#"["base", read() ? "on" : null].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "empty-glue",
        r#""btn" + "" + (read() ? " on" : "")"#,
        r#"["btn", "", read() ? " on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "neighbour-space",
        r#"`a${read() ? " b " : " c "}${active() ? "x" : "y"}`"#,
        r#"["a", read() ? " b " : " c ", active() ? "x" : "y"]"#,
        Expect::Reported,
    ),
    probe(
        "numbers",
        r#""btn " + (read() ? 10 : 2)"#,
        r#"["btn ", read() ? 10 : 2]"#,
        Expect::Reported,
    ),
    probe(
        "zero-item",
        r#"["btn", read() ? 0 : 1].join(" ")"#,
        r#"["btn", read() ? 0 : 1]"#,
        Expect::Reported,
    ),
    Probe {
        declarations: "const o = { on: true } as const;",
        ..probe(
            "closed-and-signal",
            r#""base " + (read() && o.on ? "on" : "")"#,
            r#"["base ", read() && o.on ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    Probe {
        declarations: r#"const text = "ab";"#,
        ..probe(
            "string-call",
            r#""base " + (read() ? String(text) : "off")"#,
            r#"["base ", read() ? String(text) : "off"]"#,
            Expect::Reported,
        )
    },
    probe(
        "trim",
        r#"["base", read() ? " on ".trim() : "off"].join(" ")"#,
        r#"["base", read() ? " on ".trim() : "off"]"#,
        Expect::Reported,
    ),
    probe(
        "duplicate-token",
        r#""on " + (read() ? "on" : "")"#,
        r#"["on ", read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "multi-token",
        r#""a  b " + (read() ? " c  d" : "")"#,
        r#"["a  b ", read() ? " c  d" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "escaped",
        r#""a&b " + (read() ? "<x>" : "'q'")"#,
        r#"["a&b ", read() ? "<x>" : "'q'"]"#,
        Expect::Reported,
    ),
    probe(
        "numeric-keys",
        r#""10 2 " + (read() ? "1" : "")"#,
        r#"["10 2 ", read() ? "1" : ""]"#,
        Expect::Reported,
    ),
    // ---- Silent, the two forms differ: the declines.
    probe(
        "nbsp",
        r#""a " + (read() ? "b" : "")"#,
        r#"["a ", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-branch",
        r#""base " + (read() ? "a b" : "off")"#,
        r#"["base ", read() ? "a b" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-nested-quasi",
        r#""base " + `a ${read() ? "b" : "c"}`"#,
        r#"["base ", `a ${read() ? "b" : "c"}`]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-string-call",
        r#""base " + (read() ? String("a b") : "off")"#,
        r#"["base ", read() ? String("a b") : "off"]"#,
        Expect::Differs,
    ),
    Probe {
        declarations: r#"const text = "a b";"#,
        ..probe(
            "nbsp-string-alias",
            r#""base " + (read() ? String(text) : "off")"#,
            r#"["base ", read() ? String(text) : "off"]"#,
            Expect::Differs,
        )
    },
    probe(
        "vertical-tab",
        r#""a\u000b" + (read() ? "b" : "")"#,
        r#"["a\u000b", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "undefined-token",
        r#""btn " + (read() ? "undefined" : "")"#,
        r#"["btn ", read() ? "undefined" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "proto-token",
        r#""btn " + (read() ? "__proto__" : "")"#,
        r#"["btn ", read() ? "__proto__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "glued-undefined",
        r#"`un${read() ? "defined" : "known"} ${read() ? "on" : "off"}`"#,
        r#"["un" + (read() ? "defined" : "known"), read() ? "on" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "converted-logical",
        r#"`base ${read() && "on"}`"#,
        r#"["base ", read() && "on"]"#,
        Expect::Differs,
    ),
    probe(
        "false-item",
        r#"[false, "a", read() ? "b" : ""].join(" ")"#,
        r#"[false, "a", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "logical-item",
        r#"["a", read() && "b"].join(" ")"#,
        r#"["a", read() && "b"]"#,
        Expect::Differs,
    ),
    probe(
        "true-filtered",
        r#"["a", read() ? true : "b"].filter(Boolean).join(" ")"#,
        r#"["a", read() ? true : "b"].filter(Boolean)"#,
        Expect::Differs,
    ),
    probe(
        "null-converted",
        r#""btn " + (read() ? null : "x")"#,
        r#"["btn ", read() ? null : "x"]"#,
        Expect::Differs,
    ),
    probe(
        "nan",
        r#""btn " + (read() ? NaN : 1)"#,
        r#"["btn ", read() ? NaN : 1]"#,
        Expect::Differs,
    ),
    probe(
        "one-name",
        r#""btn-" + (read() ? "a" : "b")"#,
        r#"["btn-", read() ? "a" : "b"]"#,
        Expect::Differs,
    ),
    probe(
        "nested-array",
        r#"["base", [read() ? "x" : "y", "z"]].join(" ")"#,
        r#"["base", [read() ? "x" : "y", "z"]]"#,
        Expect::Differs,
    ),
    Probe {
        declarations: r#"function nested(): string[] { return ["a b", "also"]; }"#,
        ..probe(
            "array-call",
            r#"["base", read() ? nested() : "off"].join(" ")"#,
            r#"["base", read() ? nested() : "off"]"#,
            Expect::Differs,
        )
    },
    probe(
        "spread-undefined",
        r#"["base", ...["undefined"], read() ? "on" : ""].join(" ")"#,
        r#"["base", ...["undefined"], read() ? "on" : ""]"#,
        Expect::Differs,
    ),
    Probe {
        extra: r#"ref={(el: any) => { el.classList.add("external"); }}"#,
        ..probe(
            "ref",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Differs,
        )
    },
    Probe {
        declarations: r#"const setup = (el: any) => { el.classList.add("external"); };"#,
        extra: "ref={setup}",
        ..probe(
            "ref-named",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Differs,
        )
    },
    // ---- Silent, no witness: missed reports and declines whose forms agree here.
    probe(
        "untrack",
        r#"["base", untrack(read) ? "on" : ""].join(" ")"#,
        r#"["base", untrack(read) ? "on" : ""]"#,
        Expect::Silent,
    ),
    Probe {
        declarations: "const o = { on: true } as const;",
        ..probe(
            "closed-data",
            r#""base " + (o.on ? "on" : "")"#,
            r#"["base ", o.on ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    probe(
        "correlated",
        r#"[read() ? "on" : "", read() ? "" : "off"].join(" ")"#,
        r#"[read() ? "on" : "", read() ? "" : "off"]"#,
        Expect::Silent,
    ),
    probe(
        "unreachable-leaf",
        r#"["base", (read() && "on") && ""].filter(Boolean).join(" ")"#,
        r#"["base", (read() && "on") && ""].filter(Boolean)"#,
        Expect::Silent,
    ),
    probe(
        "single-class",
        r#"[" ", read() ? "on" : "off"].join(" ")"#,
        r#"[" ", read() ? "on" : "off"]"#,
        Expect::Silent,
    ),
    Probe {
        extra: r#"{...{ class: "override" }}"#,
        ..probe(
            "spread-after",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    probe(
        "carriage-return",
        r#""base " + (read() ? "a\rb" : "off")"#,
        r#"["base ", read() ? "a\rb" : "off"]"#,
        Expect::Silent,
    ),
];

/// The probe's module: the signals from initial state `initial`, the timer chain, and the
/// element writing `class={value}`.
fn source(probe: &Probe, value: &str, initial: usize) -> String {
    let tag = probe.tag;
    format!(
        r#"import {{ createSignal, createMemo, createStore, untrack }} from "solid-js";
import {{ log }} from "solid-equiv";
const __states: any[] = {STATES};
const [read, setRead] = createSignal<any>(__states[{initial}]);
const [active, setActive] = createSignal<any>(__states[{active}]);
const [n, setN] = createSignal<any>(__states[{number}]);
const memo = createMemo(() => read());
const [store, setStore] = createStore<any>({{ on: __states[{initial}] }});
{declarations}
let __el: any;
let __i = 0;
const __step = () => {{
  if (__el) log("cls " + JSON.stringify(__el.getAttribute("class")));
  if (__i < __states.length) {{
    const at = __i++;
    setRead(__states[at]);
    setActive(__states[(at + 3) % __states.length]);
    setN(__states[(at + 2) % __states.length]);
    setStore((s: any) => {{ s.on = __states[at]; }});
    setTimeout(__step);
  }}
}};
setTimeout(__step);
export const App = () => <section ref={{(el: any) => (__el = el.firstChild)}}><{tag} class={{{value}}} {extra} /></section>;
"#,
        active = (initial + 3) % 10,
        number = (initial + 2) % 10,
        declarations = probe.declarations,
        extra = probe.extra,
    )
}

/// Whether the rule reports on `source`.
fn reported(source: &str) -> bool {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    !diagnostics.is_empty()
}

/// The class tokens of `class` as HTML splits them, sorted, once each (`None`: no attribute).
fn classes(class: Option<&str>) -> Vec<String> {
    let mut tokens: Vec<String> = class
        .unwrap_or("")
        .split(['\t', '\n', '\u{c}', '\r', ' '])
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect();
    tokens.sort_unstable();
    tokens.dedup();
    tokens
}

/// The `class` attribute of the probe's element in a serialized tree (`<tag a="v" .p=v>`).
fn class_in(tree: &str, tag: &str) -> Option<Option<String>> {
    let start = tree.find(&format!("<{tag}"))? + tag.len() + 1;
    let bytes = tree.as_bytes();
    let mut at = start;
    while at < bytes.len() && bytes[at] == b' ' {
        at += 1;
        let eq = tree[at..].find('=')? + at;
        let name = tree[at..eq].to_owned();
        at = eq + 1;
        let value = if bytes[at] == b'"' {
            let begin = at;
            at += 1;
            while bytes[at] != b'"' {
                if bytes[at] == b'\\' {
                    at += 1;
                }
                at += 1;
            }
            at += 1;
            serde_json::from_str::<String>(&tree[begin..at]).ok()?
        } else {
            let begin = at;
            while at < bytes.len() && !matches!(bytes[at], b' ' | b'>') {
                at += 1;
            }
            tree[begin..at].to_owned()
        };
        if name.eq_ignore_ascii_case("class") {
            return Some(Some(value));
        }
    }
    Some(None)
}

/// What a run left: per mode (DOM, hydration, SSR), the classes at each observed state.
fn observed(logs: &serde_json::Value, tag: &str) -> [Option<Vec<Vec<String>>>; 3] {
    let lines = |run: &str| -> Option<Vec<String>> {
        let (_, lines) = logs
            .as_object()?
            .iter()
            .find(|(name, _)| name.starts_with(run))?;
        Some(
            lines
                .as_array()?
                .iter()
                .filter_map(|line| line.as_str().map(str::to_owned))
                .collect(),
        )
    };
    let client = |run: &str, settled: &str| -> Option<Vec<Vec<String>>> {
        let lines = lines(run)?;
        let mut states: Vec<Vec<String>> = lines
            .iter()
            .filter_map(|line| line.strip_prefix("order log cls "))
            .map(|state| {
                classes(
                    serde_json::from_str::<Option<String>>(state)
                        .expect("a JSON state")
                        .as_deref(),
                )
            })
            .collect();
        let tree = lines.iter().find_map(|line| line.strip_prefix(settled))?;
        states.push(classes(class_in(tree, tag)?.as_deref()));
        Some(states)
    };
    let server = || -> Option<Vec<Vec<String>>> {
        let lines = lines("server a:ssr #")?;
        let tree = lines.iter().find_map(|line| line.strip_prefix("html "))?;
        Some(vec![classes(class_in(tree, tag)?.as_deref())])
    };
    [
        client("client a:dom", "dom settled: "),
        client("hydrate a:domH", "dom hydrated: "),
        server(),
    ]
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_shapes_render_the_same_as_their_structured_form() {
    let ours = Backend::parse("ours").unwrap();
    // One case per probe, form and initial state.
    let mut sources = Vec::new();
    for probe in PROBES {
        for initial in INITIAL {
            sources.push(source(probe, probe.original, initial));
            sources.push(source(probe, probe.structured, initial));
        }
    }
    let cases: Vec<CaseInput> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            CaseInput::single(Input {
                path: format!("structured-class/{index}.tsx").into(),
                filename: format!("structured-class-{index}.tsx"),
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
    let mut failures = Vec::new();
    let (mut reported_probes, mut witnesses, mut compared) = (0usize, 0usize, 0usize);
    for (index, probe) in PROBES.iter().enumerate() {
        let lint = reported(&sources[index * INITIAL.len() * 2]);
        let expected = probe.expect == Expect::Reported;
        if lint != expected {
            failures.push(format!(
                "{}: reported {lint}, expected {:?}",
                probe.id, probe.expect
            ));
        }
        let mut differs = false;
        for (step, initial) in INITIAL.iter().enumerate() {
            let at = (index * INITIAL.len() + step) * 2;
            let (original, structured) = (&results[at], &results[at + 1]);
            for (form, result) in [("original", original), ("structured", structured)] {
                if result.crashed() {
                    failures.push(format!(
                        "{} ({form}, from {initial}): {:?}",
                        probe.id, result.crash
                    ));
                }
            }
            let (Some(left), Some(right)) = (&original.logs, &structured.logs) else {
                failures.push(format!("{} (from {initial}): no logs", probe.id));
                continue;
            };
            let left = observed(left, probe.tag);
            let right = observed(right, probe.tag);
            for (mode, (left, right)) in ["dom", "hydration", "ssr"]
                .iter()
                .zip(left.iter().zip(right.iter()))
            {
                let (Some(left), Some(right)) = (left, right) else {
                    failures.push(format!(
                        "{} {mode} (from {initial}): no tree ({left:?} / {right:?})",
                        probe.id
                    ));
                    continue;
                };
                if *mode != "ssr" && left.len() != STATES_LEN + 2 {
                    failures.push(format!(
                        "{} {mode} (from {initial}): {} states logged",
                        probe.id,
                        left.len()
                    ));
                }
                compared += left.len();
                if left != right {
                    differs = true;
                    if expected {
                        failures.push(format!(
                            "{} {mode} (from {initial}): `{}` left {left:?}, `{}` left {right:?}",
                            probe.id, probe.original, probe.structured
                        ));
                    }
                }
            }
        }
        match probe.expect {
            Expect::Reported => reported_probes += 1,
            Expect::Differs if !differs => failures.push(format!(
                "{}: silent as a decline, but `{}` and `{}` rendered the same everywhere",
                probe.id, probe.original, probe.structured
            )),
            Expect::Differs => witnesses += 1,
            Expect::Silent => {}
        }
    }
    eprintln!(
        "structured class: {reported_probes} reported shapes held the same classes, {witnesses} declines witnessed, {compared} states compared"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(reported_probes >= 30, "{reported_probes} reported probes");
}

/// The writes of the timer chain (the logs after each, and the first before any).
const STATES_LEN: usize = 10;
