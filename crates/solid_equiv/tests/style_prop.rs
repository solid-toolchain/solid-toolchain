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
//! A string's fix is also run as a pair, the source as written against the fixed one, with no
//! reading of `style` at all: the two must not differ anywhere, cross-hydration included.
//!
//! `the_fixes_hold_in_a_browser`: jsdom's CSS engine knows no alias (`grid-gap`, `word-wrap`),
//! no escape and few shorthands, so what the rename's proof rests on is checked in a real
//! engine. The server's markup of each probe and of its fixed source (the rule's fix, or a fix
//! the rule refuses applied by hand) is parsed by a Chromium given by `SOLID_EQUIV_BROWSER`
//! (headless, `--dump-dom`): the rule's fixes keep their contract there, and each refused fix
//! breaks it. Without the variable the test says so and checks nothing.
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
    // Beside keys that write nothing (a custom property, another camelCase key), with plain
    // literal values: the rename adds its declaration and nothing else.
    renamed(
        r#"<p ref={__ref} style={{ fontSize: t() ? "10px" : "12px", marginTop: "1px", "--x": "a" }} />"#,
        &[("font-size", ""), ("margin-top", ""), ("--x", "a")],
        &["fontSize:", "marginTop:1px", "--x:a"],
        &["10px", "", "a"],
    ),
    // Beside a key that writes a property: reported, no rename (the engine's aliases and
    // shorthands decide whether `color` and the destination share a declaration).
    probe(
        r#"<p ref={__ref} style={{ fontSize: t() ? "10px" : "12px", color: "red" }} />"#,
        Reported,
        &[("font-size", ""), ("color", "red")],
        Some(&["fontSize:", "color:red"]),
    ),
    // sol-pr25 1: the destination is already written, through CSS syntax (the markup's
    // `font-size :20px` is `font-size`), an alias, a shorthand, or a value's text. The rename
    // would replace a declaration that works.
    probe(
        r#"<p ref={__ref} style={{ "font-size ": "20px", fontSize: "10px" }} />"#,
        Reported,
        &[("font-size", "20px")],
        Some(&["font-size :20px", "fontSize:10px"]),
    ),
    probe(
        r#"<p ref={__ref} style={{ "font\\2d size": "20px", fontSize: "10px" }} />"#,
        Reported,
        &[],
        Some(&["font\\2d size:20px", "fontSize:10px"]),
    ),
    probe(
        r#"<p ref={__ref} style={{ gap: "10px", gridGap: "20px" }} />"#,
        Reported,
        &[("gap", "10px")],
        Some(&["gap:10px", "gridGap:20px"]),
    ),
    probe(
        r#"<p ref={__ref} style={{ "word-wrap": "break-word", overflowWrap: "normal" }} />"#,
        Reported,
        &[("word-wrap", "break-word")],
        Some(&["word-wrap:break-word", "overflowWrap:normal"]),
    ),
    probe(
        r#"<p ref={__ref} style={{ font: "20px serif", lineHeight: "2" }} />"#,
        Reported,
        &[("font-size", "20px"), ("line-height", "normal")],
        Some(&["font:20px serif", "lineHeight:2"]),
    ),
    probe(
        r#"<p ref={__ref} style={{ "--x": "1;font-size:30px", fontSize: "10px" }} />"#,
        Reported,
        &[("font-size", "30px")],
        Some(&["--x:1;font-size:30px", "fontSize:10px"]),
    ),
    // sol-pr25 2: a second definition of the key. The object keeps the last one's value (the
    // getter's `undefined`: nothing written); renaming the first would revive `10px`.
    probe(
        r#"<p ref={__ref} style={{ fontSize: "10px", get fontSize() { return undefined; } }} />"#,
        Reported,
        &[("font-size", "")],
        None,
    ),
    probe(
        r#"<p ref={__ref} style={{ fontSize: "10px", fontSize: "20px" }} />"#,
        Reported,
        &[("font-size", "")],
        Some(&["fontSize:20px"]),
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
    // sol-pr25 1: a key that is no plain identifier is read by the CSS parser (the markup) and
    // by `setProperty` apart: nothing is said. ` coLor ` works in the markup.
    probe(
        r#"<p ref={__ref} style={{ "fontSize ": "10px" }} />"#,
        Silent,
        &[("font-size", "")],
        None,
    ),
    probe(
        r#"<p ref={__ref} style={{ " coLor ": "red" }} />"#,
        Silent,
        &[("color", "red")],
        Some(&[" coLor :red"]),
    ),
    probe(
        r#"<p ref={__ref} style={{ "\\63oLor": "red" }} />"#,
        Silent,
        &[],
        Some(&["\\63oLor:red"]),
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
        r#"<p ref={__ref} style="color: red; width: 1px" />"#,
        Fixed,
        &[("color", "red"), ("width", "1px")],
        Some(&["color:red;width:1px"]),
    ),
    // sol-pr25 3: the object would print another text than the string (the server keeps the
    // trailing `;`, the space before `:`, the doubled `;`, the empty declaration, the name's
    // case): what reads the attribute's text would see it. Reported, no fix.
    probe(
        r#"<p ref={__ref} style="color: red; width : 1px;" />"#,
        Reported,
        &[("color", "red"), ("width", "1px")],
        Some(&["color:red;width :1px;"]),
    ),
    probe(
        r#"<p ref={__ref} style="color:red;" />"#,
        Reported,
        &[("color", "red")],
        Some(&["color:red;"]),
    ),
    // (jsdom misreads the empty declaration; a browser reads `color: red`.)
    probe(
        r#"<p ref={__ref} style="width:;color:red" />"#,
        Reported,
        &[],
        Some(&["width:;color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style=" color:red" />"#,
        Reported,
        &[("color", "red")],
        Some(&[" color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style="COLOR:Red;--My-X: a b" />"#,
        Reported,
        &[("color", "red"), ("--My-X", "a b")],
        Some(&["COLOR:Red;--My-X:a b"]),
    ),
    probe(
        r#"<p ref={__ref} style={`color: red;\n  margin: 1px\t2px`} />"#,
        Fixed,
        &[("color", "red"), ("margin", "1px 2px")],
        Some(&["color:red"]),
    ),
    probe(
        r#"<p ref={__ref} style="color:Red;--My-X: a b" />"#,
        Fixed,
        &[("color", "red"), ("--My-X", "a b")],
        Some(&["color:Red;--My-X:a b"]),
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
    // A string's fix, as a pair: nothing may differ, `style` read as written.
    let pairs: Vec<(String, String)> = PROBES
        .iter()
        .filter_map(|probe| {
            let source = source(probe, probe.jsx);
            let fix = rule(&source).first()?.suggestions.first()?.clone();
            (fix.message == "Write the style as an object").then(|| (fix.apply(&source), source))
        })
        .map(|(fixed, source)| (source, fixed))
        .collect();
    let cases: Vec<CaseInput> = pairs
        .iter()
        .enumerate()
        .map(|(at, (source, fixed))| pair(&format!("style-prop-pair-{at}"), source, fixed))
        .collect();
    for ((source, _), result) in pairs.iter().zip(run(&cases, &config)) {
        assert!(!result.crashed(), "{source}: {:?}", result.crash);
        if result.differences.is_empty() {
            checked += 1;
        } else {
            failures.push(format!(
                "{source}: the fixed source differs: {:#?}",
                result.differences
            ));
        }
    }
    assert!(!pairs.is_empty());
    eprintln!(
        "style-prop: {checked} observations held, {} runs, {} fixed pairs",
        results.len(),
        pairs.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `source` (side A) against `fixed` (side B), as one case.
fn pair(name: &str, source: &str, fixed: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("style-prop/{name}.jsx").into(),
        filename: format!("{name}.jsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(source));
    case.variants = Some([[None, None], [Some(input(fixed)), None]]);
    case
}

/// How a browser probe's fixed source is made.
#[derive(Clone, Copy)]
enum Fix {
    /// The rule's own fix (it must offer one): its contract holds in the browser.
    Rule,
    /// A fix the rule must not offer, applied by hand (`from`, `to`): the browser shows why.
    Refused(&'static str, &'static str),
}

/// The fix's contract, read in the browser.
#[derive(Clone, Copy)]
enum Contract {
    /// A string's object form: the same attribute text, block and computed `display` (under
    /// `[style$=";"] { display: none }`).
    Same,
    /// A key renamed (the key, the property): the original's block holds nothing the property
    /// writes, the fixed block without what it writes is the original's, and the fixed text is
    /// the original's with that one declaration's name changed (so its value is the one the
    /// object held under the old name).
    Adds(&'static str, &'static str),
}

const BROWSER_PROBES: &[(&str, Fix, Contract)] = &[
    (
        r#"<p style="color: red; width: 1px" />"#,
        Fix::Rule,
        Contract::Same,
    ),
    (
        r#"<p style="--x:a b;color:Red" />"#,
        Fix::Rule,
        Contract::Same,
    ),
    (
        r#"<p style={{ fontSize: "10px" }} />"#,
        Fix::Rule,
        Contract::Adds("fontSize", "font-size"),
    ),
    (
        r#"<p style={{ fontSize: "10px", marginTop: "1px", "--x": "a" }} />"#,
        Fix::Rule,
        Contract::Adds("fontSize", "font-size"),
    ),
    // A vendor alias and a shorthand as the destination: what they write is the engine's.
    (
        r#"<p style={{ WebkitTransform: "none" }} />"#,
        Fix::Rule,
        Contract::Adds("WebkitTransform", "-webkit-transform"),
    ),
    (
        r#"<p style={{ borderRadius: "2px" }} />"#,
        Fix::Rule,
        Contract::Adds("borderRadius", "border-radius"),
    ),
    // sol-pr25 3: `display: none` becomes `display: block`.
    (
        r#"<p style="color:red;" />"#,
        Fix::Refused(r#""color:red;""#, r#"{{"color":"red"}}"#),
        Contract::Same,
    ),
    // sol-pr25 1: white space, an escape, an alias, a shorthand.
    (
        r#"<p style={{ "font-size ": "20px", fontSize: "10px" }} />"#,
        Fix::Refused("fontSize", r#""font-size""#),
        Contract::Adds("fontSize", "font-size"),
    ),
    (
        r#"<p style={{ "font\\2d size": "20px", fontSize: "10px" }} />"#,
        Fix::Refused("fontSize", r#""font-size""#),
        Contract::Adds("fontSize", "font-size"),
    ),
    (
        r#"<p style={{ gap: "10px", gridGap: "20px" }} />"#,
        Fix::Refused("gridGap", r#""grid-gap""#),
        Contract::Adds("gridGap", "grid-gap"),
    ),
    (
        r#"<p style={{ "word-wrap": "break-word", overflowWrap: "normal" }} />"#,
        Fix::Refused("overflowWrap", r#""overflow-wrap""#),
        Contract::Adds("overflowWrap", "overflow-wrap"),
    ),
    (
        r#"<p style={{ transform: "none", WebkitTransform: "rotate(1deg)" }} />"#,
        Fix::Refused("WebkitTransform", r#""-webkit-transform""#),
        Contract::Adds("WebkitTransform", "-webkit-transform"),
    ),
    (
        r#"<p style={{ font: "20px serif", lineHeight: "2" }} />"#,
        Fix::Refused("lineHeight", r#""line-height""#),
        Contract::Adds("lineHeight", "line-height"),
    ),
    (
        r#"<p style={{ margin: "1px", marginTop: "2px" }} />"#,
        Fix::Refused("marginTop", r#""margin-top""#),
        Contract::Adds("marginTop", "margin-top"),
    ),
    (
        r#"<p style={{ "--x": "1;font-size:30px", fontSize: "10px" }} />"#,
        Fix::Refused("fontSize", r#""font-size""#),
        Contract::Adds("fontSize", "font-size"),
    ),
    // sol-pr25 2: the getter's `undefined` is the object's value.
    (
        r#"<p style={{ fontSize: "10px", get fontSize() { return undefined; } }} />"#,
        Fix::Refused("fontSize", r#""font-size""#),
        Contract::Adds("fontSize", "font-size"),
    ),
];

/// The page: each pair's two markups parsed, each element's `style` text, its block (name,
/// value, priority, in order), its computed `display`, and the names the destination writes
/// (the block of `to: inherit`), percent-encoded into `<pre id="out">`.
const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><style>[style$=";"] { display: none }</style><pre id="out"></pre><script>
const pairs = __PAIRS__;
const read = html => {
  const host = document.createElement("section");
  document.body.append(host);
  host.innerHTML = html;
  const el = host.querySelector("p");
  const block = [];
  for (let i = 0; i < el.style.length; i++) {
    const name = el.style[i];
    block.push(name + ":" + el.style.getPropertyValue(name) + "!" + el.style.getPropertyPriority(name));
  }
  const out = { text: el.getAttribute("style"), block, display: getComputedStyle(el).display };
  host.remove();
  return out;
};
const written = to => {
  const scratch = document.createElement("p");
  scratch.style.cssText = to + ":inherit";
  return [to, ...scratch.style];
};
document.getElementById("out").textContent = encodeURIComponent(JSON.stringify(
  pairs.map(([a, b, to]) => ({ a: read(a), b: read(b), written: to ? written(to) : [] }))
));
</script>"#;

/// `text` with its percent escapes decoded (`encodeURIComponent`'s).
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(&bytes[at + 1..at + 3]).expect("two hex digits");
            out.push(u8::from_str_radix(hex, 16).expect("hex"));
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).expect("UTF-8")
}

#[test]
#[ignore = "needs Node, `pnpm install` and a Chromium in SOLID_EQUIV_BROWSER"]
fn the_fixes_hold_in_a_browser() {
    let Ok(browser) = std::env::var("SOLID_EQUIV_BROWSER") else {
        eprintln!("style-prop: SOLID_EQUIV_BROWSER is not set: no browser check");
        return;
    };
    let prelude = "export const App = () => ";
    let mut pairs = Vec::new();
    for (jsx, fix, _) in BROWSER_PROBES {
        let source = format!("{prelude}{jsx};\n");
        let offered = rule(&source)
            .iter()
            .flat_map(|found| found.suggestions.clone())
            .next();
        let fixed = match (fix, offered) {
            (Fix::Rule, Some(fix)) => fix.apply(&source),
            (Fix::Refused(from, to), None) => {
                assert!(source.contains(from), "{jsx}");
                source.replacen(from, to, 1)
            }
            (Fix::Rule, None) => panic!("{jsx}: the rule offers no fix"),
            (Fix::Refused(..), Some(fix)) => panic!("{jsx}: the rule offers {fix:?}"),
        };
        pairs.push((source, fixed));
    }
    let ours = Backend::parse("ours").unwrap();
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
    let cases: Vec<CaseInput> = pairs
        .iter()
        .enumerate()
        .map(|(at, (source, fixed))| pair(&format!("style-prop-browser-{at}"), source, fixed))
        .collect();
    // Each side's server markup, as its bytes.
    let markup: Vec<serde_json::Value> = run(&cases, &config)
        .iter()
        .zip(BROWSER_PROBES)
        .map(|(result, (jsx, _, contract))| {
            assert!(!result.crashed(), "{jsx}: {:?}", result.crash);
            let logs = result.logs.as_ref().expect("the logs");
            let html = |run: &str| {
                lines(logs, run)
                    .into_iter()
                    .find_map(|line| line.strip_prefix("html-bytes "))
                    .unwrap_or_else(|| panic!("{jsx}: no markup in {run}"))
                    .to_owned()
            };
            let to = match contract {
                Contract::Same => None,
                Contract::Adds(_, to) => Some(*to),
            };
            serde_json::json!([html("server a:ssr #"), html("server b:ssr #"), to])
        })
        .collect();
    let page = std::env::temp_dir().join(format!("solid-style-prop-{}.html", std::process::id()));
    // `</` never ends the script early.
    let json = serde_json::to_string(&markup)
        .unwrap()
        .replace("</", "<\\/");
    std::fs::write(&page, PAGE.replace("__PAIRS__", &json)).unwrap();
    let output = std::process::Command::new(&browser)
        .args(["--headless", "--disable-gpu", "--no-sandbox", "--dump-dom"])
        .arg(format!("file://{}", page.display()))
        .output()
        .unwrap_or_else(|error| panic!("{browser}: {error}"));
    let _ = std::fs::remove_file(&page);
    let dom = String::from_utf8_lossy(&output.stdout);
    let out = dom
        .split_once("<pre id=\"out\">")
        .and_then(|(_, rest)| rest.split_once("</pre>"))
        .map(|(out, _)| percent_decoded(out))
        .unwrap_or_else(|| panic!("{browser}: no result in {dom}"));
    let read: Vec<serde_json::Value> = serde_json::from_str(&out).expect("a JSON list");
    assert_eq!(read.len(), BROWSER_PROBES.len());
    let mut failures = Vec::new();
    for (((jsx, fix, contract), read), (_, fixed)) in BROWSER_PROBES.iter().zip(&read).zip(&pairs) {
        let names = |side: &str| -> Vec<String> {
            read[side]["block"]
                .as_array()
                .expect("a block")
                .iter()
                .map(|entry| entry.as_str().expect("an entry").to_owned())
                .collect()
        };
        let holds = match contract {
            Contract::Same => read["a"] == read["b"],
            Contract::Adds(from, to) => {
                let text = |side: &str| read[side]["text"].as_str().unwrap_or_default().to_owned();
                let renamed = text("a").replacen(&format!("{from}:"), &format!("{to}:"), 1);
                let written: Vec<&str> = read["written"]
                    .as_array()
                    .expect("the names")
                    .iter()
                    .filter_map(|name| name.as_str())
                    .collect();
                let writes = |entry: &String| {
                    written
                        .iter()
                        .any(|name| entry.split_once(':').is_some_and(|(key, _)| key == *name))
                };
                let original = names("a");
                let rest: Vec<String> = names("b").into_iter().filter(|e| !writes(e)).collect();
                !original.iter().any(writes) && rest == original && renamed == text("b")
            }
        };
        let expected = matches!(fix, Fix::Rule);
        if holds != expected {
            failures.push(format!(
                "{jsx}: the contract {} in the browser for {fixed}: {read}",
                if holds { "holds" } else { "is broken" }
            ));
        }
    }
    eprintln!(
        "style-prop: {} browser pairs read by {browser}",
        BROWSER_PROBES.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
