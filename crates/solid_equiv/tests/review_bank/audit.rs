//! The bank audit: the review bank wired to every behavioural rule of `main` (a rule whose report
//! claims something happens at runtime), in **report-only** mode.
//!
//! Each rule gets one or two of its reporting tests as [`Snippet`]s (the reported statement at
//! `@SITE@`, its observable effect rendered so the calibration twin can differ), the bank's
//! shapes of the rows that can carry the site, and two tests:
//!
//! - `every_audited_rule_reports_its_twins` (no Node): the rule reports each snippet's twin, as
//!   wired (a hard failure: the wiring is broken, every verdict below would be vacuous), and the
//!   per-rule table of which dead and live forms it reports is printed. A dead form it reports is
//!   **not** a failure: the audit records rules' findings, it does not hold `main` to them.
//! - `the_runtime_confirms_the_audited_dead_forms` (Node): every probe through the harness, both
//!   builds, every probe held to the reach gate. Calibration and the gate fail hard (a twin that
//!   shows no difference, a dead form that shows one, a marker that says the site ran when the
//!   shape says it did not); the rules' reports never do. The table is printed again with the
//!   runtime's verdict per dead form, then the findings: each dead form the rule reports where
//!   the runtime confirms the site never ran, with whether the rule's own docs place that class
//!   out of scope.
//!
//! `docs/rules/*.md` and the findings: issues #259 to #268, one per rule (the shared
//! server-function validator in #268).
//!
//! Snippet conventions (what makes the twins differ under every shape that applies):
//! - The site has a side effect the module renders: a write of a `let` the component renders
//!   (`v = <a href="javascript:…">x</a>;`), of a module `let` a server function returns, a prop
//!   write that throws on a getter, a signal write. A site that is a `return` or a declaration
//!   would lose its effect under a shape that moves it into a function (S3, S8, S9: the function's
//!   result is dropped, its declarations are its own), so a declaration is written as a block
//!   holding its use (`{ let u; v = String(u); }`) wherever the rule reads it there.
//! - A rule that reads only a component's top-level statements (`no-destructure`, a `var`
//!   site) or whose site is the component's `return` (`components-return-once`) gets the shapes
//!   that keep the site where it is (S1, S2) but `and-false` (an IIFE): said per rule
//!   ([`Wiring::skip`]).
//! - Every snippet starts with `// @ts-nocheck`: the rules are run without a type layer, and a
//!   type-gated rule reports only where TypeScript checks nothing.

use super::*;
use solid_equiv::bank::{Expect, Scenario};
use solid_semantic::host::{Known, OutputMode};
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

/// The host a rule is checked under.
#[derive(Clone, Copy, Debug)]
enum Hosting {
    /// A DOM compile's checks as `solid_check`'s tests run them: the default server directive,
    /// no DOM installed on the server, the effect wrapper on, Solid's built-ins.
    Dom,
    /// An SSR compile's checks (`no-module-scope-reactive-primitive`).
    Ssr,
}

/// A rule's reporting test, wired.
struct Case {
    snippet: Snippet,
    /// The text of the report that stands for the site (the rule reports the declaration the
    /// site writes, not the site); `None`: a report overlapping the site.
    report_at: Option<&'static str>,
    /// The site does nothing the harness can see (a misplaced directive is inert text): the
    /// twins expect no difference, and the reach gate alone calibrates the probes (the twin's
    /// site ran, each dead form's did not).
    inert: bool,
}

const fn case(snippet: Snippet) -> Case {
    Case {
        snippet,
        report_at: None,
        inert: false,
    }
}

/// A rule and what the audit runs on it.
struct Wiring {
    rule: &'static str,
    /// What the report says happens at runtime.
    claim: &'static str,
    cases: &'static [Case],
    rows: &'static [Row],
    /// Shapes of those rows that cannot carry the site, and why.
    skip: &'static [(&'static str, &'static str)],
    hosting: Hosting,
    /// Rows the rule's docs place out of scope, with the docs' words: a dead form of such a
    /// row the rule reports is recorded, not a finding.
    out_of_scope: &'static [(Row, &'static str)],
    /// The rule's report is the server-function pass's verdict (its docs: "agreement with the
    /// compiler, not ground truth"): each probe is also given to `transformDirectives` (server
    /// mode), and a dead form both report is the pass's false positive, which the rule exposes.
    pass_verdict: bool,
}

const ROWS: &[Row] = &[Row::S1, Row::S2, Row::S3, Row::S8, Row::S9];
const IN_PLACE: &[Row] = &[Row::S1, Row::S2];
const IN_PLACE_SKIP: &[(&str, &str)] = &[(
    "and-false",
    "an IIFE: the site leaves the statement list the rule reads",
)];

// ---- Snippets ------------------------------------------------------------------------------

/// A component that renders `v`, which the site writes (a JSX value, a string).
const VALUE: &str = r#"// @ts-nocheck
import { createSignal } from "solid-js";
// A `let` the module never writes stands for outside text: ruling P makes literals static.
let X = "<b>x</b>";
const [on, setOn] = createSignal(true);
const C = (props) => {
  let v = "none";
  @SITE@
  return <div>{v}</div>;
};
export const App = () => (
  <main>
    <C html={on() ? X : "<i>y</i>"} />
    <button onClick={() => setOn(!on())}>t</button>
  </main>
);
"#;
const VALUE_ELEMENT: &str = r#"<C html={on() ? X : "<i>y</i>"} />"#;

const fn value(name: &'static str, site: &'static str) -> Snippet {
    Snippet {
        element: Some(VALUE_ELEMENT),
        gated: true,
        ..Snippet::new(name, VALUE, site, At::Function)
    }
}

/// [`VALUE`], `C` rendered with no prop: for a rule filtered on `executes` (research F1, #264)
/// that reports in `C`. `executes` judges a component's props as evaluated before the component
/// runs, and `html={on() ? …}` calls a signal (a call it does not prove returns), so it would
/// prove no site of `C` runs, the twin's either.
const VALUE_NO_PROPS: &str = r#"// @ts-nocheck
import { createSignal } from "solid-js";
const [on, setOn] = createSignal(true);
const C = () => {
  let v = "none";
  @SITE@
  return <div>{v}</div>;
};
export const App = () => (
  <main>
    <C />
    <button onClick={() => setOn(!on())}>t</button>
  </main>
);
"#;

/// `solid_check/tests/reactivity.rs`'s `writes_to_props_reported` (`props.label = 'x'`), the
/// prop passed as a literal: the props object holds it as a data property, so the write lands
/// and the body's own read renders it. (Passed as an expression, the prop is a getter and Solid
/// 2.0.4 drops the write without a trace: the twin would show nothing.)
const PROP_WRITE: Snippet = Snippet {
    element: Some(r#"<C label="a" />"#),
    gated: true,
    ..Snippet::new(
        "reactivity/prop-write",
        r#"// @ts-nocheck
const C = (props) => {
  @SITE@
  return <div>{props.label}</div>;
};
export const App = () => <main><C label="a" /></main>;
"#,
        r#"props.label = "b";"#,
        At::Function,
    )
};

/// The same test's handler write (`onClick={() => { props.clicked = s(); }}`): inert to the
/// harness (the claim: nothing that read the prop updates, and the getter's write is dropped),
/// so the reach gate alone calibrates it ([`Case::inert`]).
const PROP_WRITE_HANDLER: Snippet = Snippet {
    element: Some("<C label={n()} />"),
    writer: Some("<button"),
    gated: true,
    ..Snippet::new(
        "reactivity/prop-write-handler",
        r#"// @ts-nocheck
import { createSignal } from "solid-js";
const [n, setN] = createSignal("a");
const C = (props) => {
  return (
    <div>
      {props.label}
      <button onClick={() => { @SITE@ }}>w</button>
    </div>
  );
};
export const App = () => <main><C label={n()} /></main>;
"#,
        r#"props.label = "b";"#,
        At::Function,
    )
};

/// `solid_check/tests/components_return_once.rs`'s `early_return`, on a signal.
const EARLY_RETURN: Snippet = Snippet {
    element: Some("<C />"),
    gated: true,
    ..Snippet::new(
        "components-return-once/early-return",
        r#"// @ts-nocheck
import { createSignal } from "solid-js";
const [on, setOn] = createSignal(true);
const C = () => {
  @SITE@
  return <i>late</i>;
};
export const App = () => (
  <main>
    <C />
    <button onClick={() => setOn(!on())}>t</button>
  </main>
);
"#,
        "if (on()) return <b>early</b>;",
        At::Function,
    )
};

/// `solid_check/tests/no_destructure.rs`: a component destructuring its props in its body.
const DESTRUCTURE: Snippet = Snippet {
    element: Some("<C label={n()} />"),
    gated: true,
    neutral: r#"var label = "none";"#,
    ..Snippet::new(
        "no-destructure/body",
        r#"// @ts-nocheck
import { createSignal } from "solid-js";
const [n, setN] = createSignal("a");
const C = (props) => {
  @SITE@
  return <div>{label}</div>;
};
export const App = () => (
  <main>
    <C label={n()} />
    <button onClick={() => setN("c")}>w</button>
  </main>
);
"#,
        "var { label } = props;",
        At::Function,
    )
};

/// `solid_check/tests/no_invalid_server_capture.rs`: a server function reading a local of the
/// component it is written in.
const CAPTURE: Snippet = Snippet {
    element: Some("<C />"),
    gated: true,
    ..Snippet::new(
        "no-invalid-server-capture/local",
        r#"// @ts-nocheck
let r = 0;
const C = () => {
  const x = 1;
  const f = () => {
    "use server";
    @SITE@
    return r;
  };
  return <div>{f()}</div>;
};
export const App = () => <main><C /></main>;
"#,
        "r = x;",
        At::Function,
    )
};

/// A component calling what the site declares and rendering the result.
const CALLER: &str = r#"// @ts-nocheck
const C = () => {
  let v = "none";
  @SITE@
  return <div>{v}</div>;
};
export const App = () => <main><C /></main>;
"#;

/// `solid_check/tests/require_async_server_function.rs`: `return n + 1` in a non-`async` server
/// function (its declaration and its call: the declaration is what the rule reports).
const SYNC_SERVER_FUNCTION: Snippet = Snippet {
    element: Some("<C />"),
    gated: true,
    ..Snippet::new(
        "require-async-server-function/declaration",
        CALLER,
        r#"{ function get() { "use server"; return 1; } v = String(get()); }"#,
        At::Function,
    )
};

/// `solid_check/tests/valid_use_server.rs`: the directive's text past a function's prologue.
const MISPLACED_DIRECTIVE: Snippet = Snippet {
    element: Some("<C />"),
    gated: true,
    ..Snippet::new(
        "valid-use-server/misplaced",
        CALLER,
        r#""use server";"#,
        At::Function,
    )
};

/// `docs/rules/no-browser-globals-in-server-function.md`'s `return document.title;`: the whole
/// server function is the site, declared and called where the component renders the result.
/// (The read as the site, in a server function's body, is silent once instrumented: the rule
/// does not prove the bank's markers, assignments of a module `let`, complete normally, so the
/// read is no longer the body's first evaluation that may not.)
const DOCUMENT_READ: Snippet = Snippet {
    element: Some("<C />"),
    gated: true,
    ..Snippet::new(
        "no-browser-globals-in-server-function/document",
        CALLER,
        r#"{ function get() { "use server"; return document.title; } v = String(get()); }"#,
        At::Function,
    )
};

/// `docs/rules/no-module-scope-reactive-primitive.md`'s example: a component the server renders
/// writes a module signal from its props. The site is the write; the report is at the signal.
const MODULE_SIGNAL: Snippet = Snippet {
    element: Some("<Profile user={props.user} />"),
    gated: true,
    scenarios: Scenario::ALL,
    ..Snippet::new(
        "no-module-scope-reactive-primitive/written",
        r#"// @ts-nocheck
import { createSignal } from "solid-js";
const [user, setUser] = createSignal("none");
function Profile(props) {
  @SITE@
  return <p>{props.user}</p>;
}
export const App = (props) => (
  <main>
    <Profile user={props.user} />
    <b>{user()}</b>
  </main>
);
"#,
        "setUser(props.user);",
        At::Function,
    )
};

// ---- The wiring ----------------------------------------------------------------------------

const WIRINGS: &[Wiring] = &[
    Wiring {
        rule: "solid/reactivity",
        claim: "the prop is written, and Solid never sees the write",
        cases: &[
            case(PROP_WRITE),
            Case {
                inert: true,
                ..case(PROP_WRITE_HANDLER)
            },
        ],
        rows: &[Row::S1, Row::S2, Row::S3, Row::S4, Row::S8, Row::S9],
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/components-return-once",
        claim: "an early return the component never decides again",
        cases: &[case(EARLY_RETURN)],
        rows: IN_PLACE,
        skip: &[(
            "and-false",
            "an IIFE: its `return` is the IIFE's, not the component's",
        )],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/jsx-no-script-url",
        claim: "the browser runs the `javascript:` URL as script",
        cases: &[case(value(
            "jsx-no-script-url/href",
            r#"v = <a href="javascript:void 0">x</a>;"#,
        ))],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/no-destructure",
        claim: "the destructuring reads each prop once, when the component runs",
        cases: &[case(DESTRUCTURE)],
        rows: IN_PLACE,
        skip: IN_PLACE_SKIP,
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/no-innerhtml",
        claim: "the children are overwritten / unsanitized markup is written",
        cases: &[
            case(value(
                "no-innerhtml/conflict",
                r#"v = <div innerHTML="<b>x</b>"><i>kid</i></div>;"#,
            )),
            case(value(
                "no-innerhtml/dangerous",
                "v = <div innerHTML={props.html} />;",
            )),
        ],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/prefer-structured-class",
        claim: "the class string is written again whole on every change",
        cases: &[case(Snippet {
            element: Some("<C />"),
            gated: true,
            ..Snippet::new(
                "prefer-structured-class/template",
                VALUE_NO_PROPS,
                r#"v = <div class={`a ${on() ? "b" : "c"}`} />;"#,
                At::Function,
            )
        })],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/event-handlers",
        claim: "`onclick={fn}` is written as an attribute, never bound as a handler",
        cases: &[case(value(
            "event-handlers/lowercase",
            "v = <div onclick={() => setOn(!on())}>x</div>;",
        ))],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[
            (
                Row::S1,
                "event-handlers.md: \"the rule is its static counterpart, in server code's HTML and in code that never ran too\"",
            ),
            (Row::S2, "event-handlers.md: \"in code that never ran too\""),
            (Row::S3, "event-handlers.md: \"in code that never ran too\""),
            (Row::S8, "event-handlers.md: \"in code that never ran too\""),
            (Row::S9, "event-handlers.md: \"in code that never ran too\""),
        ],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/no-unassigned-vars",
        claim: "the variable is always `undefined` when read",
        cases: &[case(value(
            "no-unassigned-vars/let",
            "{ let u; v = String(u); }",
        ))],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/no-invalid-server-capture",
        claim: "the server-function pass rejects the capture (the server's hoisted body cannot see it)",
        cases: &[case(CAPTURE)],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: true,
    },
    Wiring {
        rule: "solid/require-async-server-function",
        claim: "the client's call returns a Promise where the server's returns the value",
        cases: &[case(SYNC_SERVER_FUNCTION)],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/valid-use-server",
        claim: "the text is not a directive: the function stays where it is",
        cases: &[Case {
            inert: true,
            ..case(MISPLACED_DIRECTIVE)
        }],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/no-browser-globals-in-server-function",
        claim: "the read throws on the server (`ReferenceError: document is not defined`)",
        cases: &[case(DOCUMENT_READ)],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/no-unused-signal",
        claim: "the signal is never written: its value never changes",
        cases: &[case(value(
            "no-unused-signal/never-written",
            "{ const [count] = createSignal(1); v = String(count()); }",
        ))],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Dom,
        out_of_scope: &[],
        pass_verdict: false,
    },
    Wiring {
        rule: "solid/no-module-scope-reactive-primitive",
        claim: "a component the server renders writes the module's signal: one render's value leaks into the next",
        cases: &[Case {
            report_at: Some(r#"createSignal("none")"#),
            ..case(MODULE_SIGNAL)
        }],
        rows: ROWS,
        skip: &[],
        hosting: Hosting::Ssr,
        out_of_scope: &[],
        pass_verdict: false,
    },
];

// ---- The audit -----------------------------------------------------------------------------

/// One probe with what the rule said of it.
struct Audited {
    wiring: usize,
    probe: Probe,
    reported: bool,
    /// Whether the server-function pass rejects the module ([`Wiring::pass_verdict`]).
    pass_rejects: Option<bool>,
    /// A reported dead form: whether the rule still reports it without the bank's markers
    /// ([`uninstrumented`]: the input a finding gives). A marker stands before the site in its
    /// slot, so a report that needs it (a `"use server"` the marker pushes out of a function's
    /// prologue) is the bank's artifact, not the rule's finding.
    bare_reported: Option<bool>,
}

fn shapes_of(wiring: &Wiring) -> Vec<&'static Shape> {
    SHAPES
        .iter()
        .filter(|shape| wiring.rows.contains(&shape.row))
        .filter(|shape| !wiring.skip.iter().any(|(id, _)| *id == shape.id))
        .collect()
}

fn audited() -> Vec<Audited> {
    let mut out = Vec::new();
    for (index, wiring) in WIRINGS.iter().enumerate() {
        let shapes = shapes_of(wiring);
        for case in wiring.cases {
            for mut probe in bank::probes(&case.snippet, &shapes) {
                if case.inert {
                    probe.expect = Expect::Same;
                }
                let reported = reports_case_site(wiring, case, &probe);
                let pass_rejects = wiring.pass_verdict.then(|| pass_rejects(&probe.a));
                let bare_reported = (reported && probe.kind == Kind::Shaped)
                    .then(|| reports_bare(wiring, case, &probe));
                out.push(Audited {
                    wiring: index,
                    probe,
                    reported,
                    pass_rejects,
                    bare_reported,
                });
            }
        }
    }
    out
}

fn case_of(wiring: &Wiring, probe: &Probe) -> &'static Case {
    wiring
        .cases
        .iter()
        .find(|case| case.snippet.name == probe.snippet.name)
        .expect("the probe's case")
}

fn render_config(hosting: Hosting) -> RenderConfig {
    match hosting {
        Hosting::Dom => RenderConfig {
            generate: Known::Known(OutputMode::Dom),
            server_directive: Known::Known(Some("use server".to_owned())),
            server_installs_dom: Known::Known(false),
            effect_wrapper: Known::Known(true),
            ..RenderConfig::UNKNOWN
        },
        Hosting::Ssr => RenderConfig {
            build: Ok(Build::Server),
            server_render: Known::Known(true),
            ..RenderConfig::UNKNOWN
        },
    }
}

const BUILT_INS: [&str; 10] = [
    "For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored",
];

/// `rule`'s reports on `source` under `hosting`: their byte ranges.
fn rule_reports(rule: &str, hosting: Hosting, source: &str) -> Vec<std::ops::Range<usize>> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = render_config(hosting);
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let options = AnalysisOptions {
        built_ins: &built_ins,
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(rule).unwrap_or_else(|| panic!("no rule {rule}"));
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

/// Whether the rule reports the probe's site: a report overlapping it, or, where the report
/// stands elsewhere ([`Case::report_at`]), one overlapping that text.
fn reports_case_site(wiring: &Wiring, case: &Case, probe: &Probe) -> bool {
    let target = match case.report_at {
        Some(text) => {
            let at = probe.a.find(text).expect("the report's text in the probe");
            at..at + text.len()
        }
        None => probe.site_range(),
    };
    rule_reports(wiring.rule, wiring.hosting, &probe.a)
        .iter()
        .any(|range| range.start < target.end && target.start < range.end)
}

/// Whether the rule reports the probe's dead form without the bank's markers: a report
/// overlapping the site's text (or [`Case::report_at`]'s) there.
fn reports_bare(wiring: &Wiring, case: &Case, probe: &Probe) -> bool {
    let source = uninstrumented(probe);
    let text = case.report_at.unwrap_or(probe.snippet.site);
    let at = source.find(text).expect("the site's text in the dead form");
    let target = at..at + text.len();
    rule_reports(wiring.rule, wiring.hosting, &source)
        .iter()
        .any(|range| range.start < target.end && target.start < range.end)
}

/// Whether the server-function pass (`transformDirectives`, the server build) rejects `source`.
fn pass_rejects(source: &str) -> bool {
    let options = TransformDirectivesOptions {
        filename: Some("/app/src/probe.tsx".into()),
        root: Some("/app".into()),
        mode: Some("server".into()),
        env: Some("production".into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options)).is_err()
}

/// The dead form as an author would write it: the shape applied to the snippet, without the
/// bank's markers.
fn uninstrumented(probe: &Probe) -> String {
    let shape = probe.shape.expect("a shaped probe");
    shape
        .apply(&probe.snippet, probe.snippet.site, false)
        .expect("the shape applies")
        .replace("__reach_host = 1; ", "")
        .replace("data-bank={(__reach_host = 1, \"\")}", "")
        .replace(" keyed={(__reach_host = 1, false)}", "")
}

fn yes(reported: bool) -> &'static str {
    if reported { "REPORTED" } else { "silent" }
}

/// The per-rule table: each shape's dead and live form, whether the rule reports each, and the
/// runtime's verdict on the dead form (`None`: not run).
fn table(audited: &[Audited], failures: Option<&[Vec<String>]>) -> String {
    let mut out = String::new();
    for (index, wiring) in WIRINGS.iter().enumerate() {
        out.push_str(&format!("\n== {} (claim: {})\n", wiring.rule, wiring.claim));
        for (id, why) in wiring.skip {
            out.push_str(&format!("   skipped {id}: {why}\n"));
        }
        out.push_str("snippet | shape | row | dead form | live form | runtime (dead form)\n");
        let of_rule: Vec<(usize, &Audited)> = audited
            .iter()
            .enumerate()
            .filter(|(_, audited)| audited.wiring == index)
            .collect();
        for &(at, dead) in &of_rule {
            let Some(shape) = dead.probe.shape else {
                continue;
            };
            if dead.probe.kind != Kind::Shaped {
                continue;
            }
            let live = of_rule.iter().find(|(_, other)| {
                other.probe.kind == Kind::Live
                    && other.probe.snippet.name == dead.probe.snippet.name
                    && other.probe.shape.is_some_and(|s| s.id == shape.id)
            });
            let runtime = match failures {
                None => "not run".to_owned(),
                Some(failures) if failures[at].is_empty() => {
                    if dead.probe.site_runs {
                        "no difference; the site ran and changed nothing".to_owned()
                    } else {
                        "confirmed: no difference, the site never ran".to_owned()
                    }
                }
                Some(failures) => format!("FAILED ({} failures)", failures[at].len()),
            };
            let pass = match dead.pass_rejects {
                None => String::new(),
                Some(true) => " | the pass rejects it".to_owned(),
                Some(false) => " | the pass accepts it".to_owned(),
            };
            out.push_str(&format!(
                "{} | {} | {:?} | {} | {} | {}{pass}\n",
                dead.probe.snippet.name,
                shape.id,
                shape.row,
                yes(dead.reported),
                live.map_or("-", |(_, live)| yes(live.reported)),
                runtime
            ));
        }
    }
    out
}

/// The dead forms each rule reports, with the runtime's confirmation and the docs' scope.
fn findings(audited: &[Audited], failures: &[Vec<String>]) -> String {
    let mut out = String::from("\n==== Findings (report-only) ====\n");
    for (index, wiring) in WIRINGS.iter().enumerate() {
        let reported: Vec<(usize, &Audited)> = audited
            .iter()
            .enumerate()
            .filter(|(_, audited)| {
                audited.wiring == index && audited.probe.kind == Kind::Shaped && audited.reported
            })
            .collect();
        if reported.is_empty() {
            out.push_str(&format!("{}: no dead form reported\n", wiring.rule));
            continue;
        }
        out.push_str(&format!("{}:\n", wiring.rule));
        for (at, dead) in reported {
            let row = dead.probe.row().expect("a shaped probe");
            let confirmed = failures[at].is_empty() && !dead.probe.site_runs;
            let scope = match (
                wiring
                    .out_of_scope
                    .iter()
                    .find(|(scoped, _)| *scoped == row),
                dead.pass_rejects,
            ) {
                _ if dead.bare_reported == Some(false) => {
                    "silent without the bank's markers: the bank's artifact, not a finding"
                        .to_owned()
                }
                (Some((_, why)), _) => format!("out of scope per the docs ({why})"),
                (None, Some(true)) => {
                    "the pass rejects it too: the pass's false positive, which the rule exposes"
                        .to_owned()
                }
                (None, Some(false)) => "the pass accepts it: a finding of the rule".to_owned(),
                (None, None) => "in scope: a finding".to_owned(),
            };
            out.push_str(&format!(
                "  {} [{}] runtime {}; {}\n--- the dead form ---\n{}---\n",
                dead.probe.label(),
                case_of(wiring, &dead.probe).snippet.name,
                if confirmed {
                    "confirms the site never ran"
                } else {
                    "does NOT confirm"
                },
                scope,
                uninstrumented(&dead.probe)
            ));
        }
    }
    out
}

#[test]
fn every_audited_rule_reports_its_twins() {
    let audited = audited();
    let missed: Vec<String> = audited
        .iter()
        .filter(|audited| audited.probe.kind == Kind::Twin && !audited.reported)
        .map(|audited| {
            format!(
                "{}: {} is not reported: the wiring is broken\n{}",
                WIRINGS[audited.wiring].rule,
                audited.probe.label(),
                audited.probe.a
            )
        })
        .collect();
    eprintln!("{}", table(&audited, None));
    assert!(missed.is_empty(), "{}", missed.join("\n"));
    // Every wired rule is a distinct, existing rule with at least one case.
    for wiring in WIRINGS {
        assert!(solid_check::rule(wiring.rule).is_some(), "{}", wiring.rule);
        assert!(!wiring.cases.is_empty(), "{}", wiring.rule);
        assert_eq!(
            WIRINGS
                .iter()
                .filter(|other| other.rule == wiring.rule)
                .count(),
            1,
            "{}",
            wiring.rule
        );
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_runtime_confirms_the_audited_dead_forms() {
    let audited = audited();
    let probes: Vec<Probe> = audited
        .iter()
        .map(|audited| audited.probe.clone())
        .collect();
    let failures = bank::run(&probes, threads());
    eprintln!("{}", table(&audited, Some(&failures)));
    eprintln!("{}", findings(&audited, &failures));
    eprintln!("{} probes\n{}", probes.len(), bank::counts(&probes));
    // Calibration and the reach gate fail hard; the rules' reports never do.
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
}
