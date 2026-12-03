//! `solid/style-prop` against Solid 2.0.4: every shape the rule reports and every shape it
//! leaves alone (its "not reported" list), rendered by this compiler in the fresh client (DOM),
//! the server (SSR) and the client hydrating the server's HTML. For each probe the test runs the
//! rule on the same source and holds its verdict (reported, with or without a fix, or silent) to
//! what the runs leave:
//!
//! - in the DOM and after hydration, what the element's style holds for some properties
//!   (`style.getPropertyValue`, read by a timer after the render settles), as jsdom's CSS parser
//!   reads it (a camelCase name is no property there, as in a browser: `setProperty("fontSize")`
//!   sets nothing, and the attribute's `fontSize:10px` is dropped);
//! - on the server, the text Solid writes into the `style` attribute (the name as written, no
//!   `px` added), read back through the HTML parser;
//! - for a string the rule fixes, the fixed source renders the same declarations in every run.
//!
//! What no runtime decides is not probed here: a universal renderer's elements (the harness has
//! no universal runtime) and an unknown output mode (the host's knowledge), what TypeScript
//! reports (`solid_check/tests/style_prop.rs` asks the type layer), getters (read like any key:
//! the probe shows the false negative). The fixes' equivalence on every input of the gate is the
//! fix check's (`solid_fuzz`, `Renames::Styles`).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::types::TypeScope;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// What the rule does on a probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Reported, with a fix (the first suggestion).
    Fixed,
    /// Reported, no fix.
    Reported,
    Silent,
}

/// A probe: the JSX of `App` (its first element carries `ref={__ref}`), the rule's verdict,
/// what the DOM and hydration leave (property, value; `""` for none), and what the server's
/// `style` attribute holds (each text a part of it; `None`: not looked at).
struct Probe {
    jsx: &'static str,
    verdict: Verdict,
    style: &'static [(&'static str, &'static str)],
    server: Option<&'static [&'static str]>,
    /// What the fixed source leaves of `style`'s properties, when the fix means to change it
    /// (a rename: the property now set); `None`: the same as written.
    fixed: Option<&'static [&'static str]>,
}

const fn probe(
    jsx: &'static str,
    verdict: Verdict,
    style: &'static [(&'static str, &'static str)],
    server: Option<&'static [&'static str]>,
) -> Probe {
    Probe {
        jsx,
        verdict,
        style,
        server,
        fixed: None,
    }
}

/// A probe whose fix renames a key: `fixed` is what the fixed source leaves.
const fn renamed(
    jsx: &'static str,
    style: &'static [(&'static str, &'static str)],
    server: &'static [&'static str],
    fixed: &'static [&'static str],
) -> Probe {
    Probe {
        jsx,
        verdict: Verdict::Fixed,
        style,
        server: Some(server),
        fixed: Some(fixed),
    }
}

use Verdict::{Fixed, Reported, Silent};

const PROBES: &[Probe] = &[
    // ---- Reported: camelCase keys, which set nothing ----------------------------------------
    renamed(
        r#"<p ref={__ref} style={{ fontSize: "10px" }} />"#,
        &[("font-size", ""), ("fontsize", "")],
        &["fontSize:10px"],
        &["10px", ""],
    ),
    renamed(
        r#"<p ref={__ref} style={{ fontSize: t() ? "10px" : "12px", color: "red" }} />"#,
        &[("font-size", ""), ("color", "red")],
        &["fontSize:", "color:red"],
        &["10px", "red"],
    ),
    renamed(
        r#"<p ref={__ref} style={{ WebkitTransform: "none" }} />"#,
        &[("-webkit-transform", ""), ("transform", "")],
        &["WebkitTransform:none"],
        &["none", ""],
    ),
    probe(
        r#"<p ref={__ref} style={{ unknownStyleProp: "1px", color: "red" }} />"#,
        Reported,
        &[("color", "red")],
        Some(&["unknownStyleProp:1px"]),
    ),
    probe(
        r#"<p ref={__ref} style={{ msTransform: "none" }} />"#,
        Reported,
        &[("-ms-transform", ""), ("transform", "")],
        Some(&["msTransform:none"]),
    ),
    renamed(
        r#"<svg ref={__ref} style={{ strokeWidth: 3 }} />"#,
        &[("stroke-width", "")],
        &["strokeWidth:3"],
        &["3"],
    ),
    probe(
        r#"<p ref={__ref} style={{ [K]: "10px" }} />"#,
        Reported,
        &[("font-size", "")],
        Some(&["fontSize:10px"]),
    ),
    // An earlier spread: the object is still written, key by key.
    renamed(
        r#"<p ref={__ref} {...rest} style={{ fontSize: "10px" }} />"#,
        &[("font-size", ""), ("color", "")],
        &["fontSize:10px"],
        &["10px", ""],
    ),
    probe(
        r#"<p ref={__ref} style={{ "fontSize ": "10px" }} />"#,
        Reported,
        &[("font-size", "")],
        None,
    ),
    // Renamed, each sets its property.
    probe(
        r#"<p ref={__ref} style={{ "font-size": "10px", "-webkit-transform": "none" }} />"#,
        Silent,
        &[("font-size", "10px")],
        Some(&["font-size:10px"]),
    ),
    // ---- Reported: strings (a style choice: they set their declarations) ---------------------
    probe(
        r#"<p ref={__ref} style="color: red; width : 1px;" />"#,
        Fixed,
        &[("color", "red"), ("width", "1px")],
        Some(&["color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style={`color: red;\n  margin: 1px\t2px`} />"#,
        Fixed,
        &[("color", "red"), ("margin", "1px 2px")],
        Some(&["color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style="COLOR:Red;--My-X: a b" />"#,
        Fixed,
        &[("color", "red"), ("--My-X", "a b")],
        Some(&["--My-X:a b"]),
    ),
    probe(
        r#"<p ref={__ref} style="content: x &amp; y; top: 1px" />"#,
        Fixed,
        &[("top", "1px")],
        Some(&["top:1px"]),
    ),
    // An empty custom property: the server writes it, no object can (`setProperty` with `""`
    // removes it). (jsdom misreads it, swallowing the next declaration into its value; a
    // browser reads `--x` empty and `color: red`: no client reading here.)
    probe(
        r#"<p ref={__ref} style="--x:; color: red" />"#,
        Reported,
        &[],
        Some(&["--x:;color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style="color: red !important" />"#,
        Reported,
        &[("color", "red")],
        Some(&["!important"]),
    ),
    probe(
        r#"<p ref={__ref} {...rest} style="color: red" />"#,
        Reported,
        &[("color", "red")],
        Some(&["color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style={`color: ${C}`} />"#,
        Reported,
        &[("color", "red")],
        Some(&["color:red"]),
    ),
    // ---- Not reported --------------------------------------------------------------------------
    // CSS ignores ASCII case.
    probe(
        r#"<p ref={__ref} style={{ COLOR: "red", Width: "1px" }} />"#,
        Silent,
        &[("color", "red"), ("width", "1px")],
        Some(&["COLOR:red", "Width:1px"]),
    ),
    // Custom properties are anyone's.
    probe(
        r#"<p ref={__ref} style={{ "--myVar": "1px" }} />"#,
        Silent,
        &[("--myVar", "1px")],
        Some(&["--myVar:1px"]),
    ),
    // No camelCase hump: written as is (a property the data may not know).
    probe(
        r#"<p ref={__ref} style={{ colour: "red", "column-rule-inset": "4px", "-moz-new-thing": "1" }} />"#,
        Silent,
        &[],
        Some(&["colour:red", "column-rule-inset:4px", "-moz-new-thing:1"]),
    ),
    // Numbers on lengths: written without a unit (a quirks-mode document takes them).
    probe(
        r#"<p ref={__ref} style={{ width: 10, opacity: 0.5 }} />"#,
        Silent,
        &[("opacity", "0.5")],
        Some(&["width:10", "opacity:0.5"]),
    ),
    // A component's `style` is its own prop, passed as written.
    probe(
        r#"<Box style={{ fontSize: "10px" }} />"#,
        Silent,
        &[("font-size", "")],
        Some(&["fontSize:10px"]),
    ),
    // A later spread replaces it: the key is never written.
    probe(
        r#"<p ref={__ref} style={{ fontSize: "10px" }} {...rest} />"#,
        Silent,
        &[("color", "red"), ("font-size", "")],
        Some(&["color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style="width: 1px" {...rest} />"#,
        Silent,
        &[("color", "red"), ("width", "")],
        Some(&["color:red"]),
    ),
    // Of two `style` attributes, the last is written.
    probe(
        r#"<p ref={__ref} style={{ fontSize: "10px" }} style={{ color: "red" }} />"#,
        Silent,
        &[("color", "red")],
        Some(&["color:red"]),
    ),
    // A getter, a string through a name or a condition: written, not reported (false negatives).
    probe(
        r#"<p ref={__ref} style={{ get fontSize() { return "10px"; } }} />"#,
        Silent,
        &[("font-size", "")],
        Some(&["fontSize:10px"]),
    ),
    probe(
        r#"<p ref={__ref} style={S} />"#,
        Silent,
        &[("color", "red")],
        Some(&["color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style={t() > 5 ? S : "color: blue"} />"#,
        Silent,
        &[("color", "blue")],
        Some(&["color: blue"]),
    ),
];

const PRELUDE: &str = r#"import { createSignal } from "solid-js";
import { log } from "solid-equiv";
const [t, setT] = createSignal(0);
const K = "fontSize";
const C = "red";
const S = "color: red";
const rest = { style: { color: "red" }, title: "r" };
const NAMES = __NAMES__;
let __el;
const __ref = (el) => (__el = el);
const Box = (props) => <i ref={__ref} style={props.style} />;
setTimeout(() => setT(1));
setTimeout(() => setTimeout(() => {
  if (__el) log("css " + JSON.stringify(NAMES.map((name) => __el.style.getPropertyValue(name))));
}));
"#;

fn source(probe: &Probe, jsx: &str) -> String {
    let names: Vec<String> = probe
        .style
        .iter()
        .map(|(name, _)| format!("{name:?}"))
        .collect();
    format!(
        "{}export const App = () => {jsx};\n",
        PRELUDE.replace("__NAMES__", &format!("[{}]", names.join(", ")))
    )
}

/// The rule on `source`, as a `.jsx` no TypeScript program checks, compiled for the DOM.
fn rule(source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/style-prop").unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

/// The lines of the run whose name starts with `run`.
fn lines<'l>(logs: &'l serde_json::Value, run: &str) -> Vec<&'l str> {
    logs.as_object()
        .and_then(|logs| logs.iter().find(|(name, _)| name.starts_with(run)))
        .and_then(|(_, lines)| lines.as_array())
        .map(|lines| lines.iter().filter_map(|line| line.as_str()).collect())
        .unwrap_or_default()
}

/// The values the probe's timer logged in a client run (`None`: none logged).
fn css(logs: &serde_json::Value, run: &str) -> Option<Vec<String>> {
    lines(logs, run)
        .into_iter()
        .find_map(|line| line.strip_prefix("order log css "))
        .map(|values| serde_json::from_str(values).expect("a JSON list"))
}

/// The `style` attribute of the server's HTML, as the parser reads it (`None`: none).
fn server_style(logs: &serde_json::Value) -> Option<Option<String>> {
    let tree = lines(logs, "server a:ssr #")
        .into_iter()
        .find_map(|line| line.strip_prefix("html "))?;
    // `style="…"` of the first element that has one (a JSON string).
    let Some(at) = tree.find(" style=\"") else {
        return Some(None);
    };
    let start = at + " style=".len();
    let bytes = tree.as_bytes();
    let mut end = start + 1;
    while bytes[end] != b'"' {
        if bytes[end] == b'\\' {
            end += 1;
        }
        end += 1;
    }
    Some(Some(
        serde_json::from_str(&tree[start..=end]).expect("a JSON string"),
    ))
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_rule_agrees_with_the_runtime() {
    let ours = Backend::parse("ours").unwrap();
    // Each probe, then each fixed probe (the rule's first suggestion applied).
    let mut sources: Vec<(usize, String)> = Vec::new();
    let mut failures = Vec::new();
    for (index, probe) in PROBES.iter().enumerate() {
        let source = source(probe, probe.jsx);
        let found = rule(&source);
        let verdict = match found.first() {
            None => Silent,
            Some(diagnostic) if diagnostic.suggestions.is_empty() => Reported,
            Some(_) => Fixed,
        };
        if verdict != probe.verdict {
            failures.push(format!(
                "{}: the rule's verdict is {verdict:?}, the probe says {:?}: {found:#?}",
                probe.jsx, probe.verdict
            ));
        }
        let fixed = found
            .first()
            .and_then(|found| found.suggestions.first())
            .map(|fix| fix.apply(&source));
        sources.push((index, source));
        sources.extend(fixed.map(|fixed| (index, fixed)));
    }
    let cases: Vec<CaseInput> = sources
        .iter()
        .enumerate()
        .map(|(at, (_, source))| {
            CaseInput::single(Input {
                path: format!("style-prop/{at}.jsx").into(),
                filename: format!("style-prop-{at}.jsx"),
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
    let mut checked = 0usize;
    for ((index, source), result) in sources.iter().zip(&results) {
        let probe = &PROBES[*index];
        let fixed = source != &self::source(probe, probe.jsx);
        let what = if fixed { "fixed" } else { "as written" };
        assert!(!result.crashed(), "{}: {:?}", probe.jsx, result.crash);
        let logs = result.logs.as_ref().expect("the logs");
        for run in ["client a:dom", "hydrate a:domH"] {
            let expected: Vec<&str> = match probe.fixed {
                Some(after) if fixed => after.to_vec(),
                _ => probe.style.iter().map(|(_, value)| *value).collect(),
            };
            match css(logs, run) {
                Some(values) if values == expected => checked += 1,
                values => failures.push(format!(
                    "{} ({what}), {run}: {:?} left {values:?}, the probe says {expected:?}",
                    probe.jsx,
                    probe
                        .style
                        .iter()
                        .map(|(name, _)| *name)
                        .collect::<Vec<_>>()
                )),
            }
        }
        // The server writes the text as written; a fix may respell it (its declarations are the
        // client's, above).
        if !fixed && let Some(parts) = probe.server {
            match server_style(logs) {
                Some(Some(style)) if parts.iter().all(|part| style.contains(part)) => checked += 1,
                style => failures.push(format!(
                    "{}: the server's style is {style:?}, the probe says it holds {parts:?}",
                    probe.jsx
                )),
            }
        }
    }
    eprintln!(
        "style-prop: {checked} observations held, {} runs",
        results.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
