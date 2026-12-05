//! `solid/jsx-no-script-url` against Solid 2.0.4: every shape the rule reports and the important
//! ones it leaves alone, compiled by this compiler and rendered in the fresh client (DOM), and
//! in the client hydrating the server's HTML (hydratable SSR), whose container holds the
//! server's markup as the HTML parser builds it before hydration starts. For each probe the test
//! runs the rule on the same source (a `.tsx` under `// @ts-nocheck`, so every spelling and
//! value form is the rule's to judge; no type layer) and holds its verdict to what the runs
//! leave: every attribute of every element, its namespace (the runtime's `namespaceURI`) and the
//! protocol Node's WHATWG `URL` parses its value to (`prop:` writes jsdom does not reflect, such
//! as `formAction`, are read from the expando a browser's setter turns into the attribute):
//!
//! - **reported**: a URL sink (the catalog, `solid_html::url::url_attribute`, which is the HTML
//!   and SVG specifications' data) holds a `javascript:` URL in at least one run: the fresh DOM
//!   after mount, the server's markup, or the hydrated DOM;
//! - **silent, safe**: no run holds one (an `isServer` branch neither build takes, a NUL the
//!   parser replaces, `&Tab;` left undecoded, a URL attribute of an element whose namespace
//!   makes it no URL, an element the parser does not make, a later writer replacing it);
//! - **silent, missed** (a documented false negative): a run holds one, and the probe says why.
//!
//! The reviews' reproducers (sol-pr19, rereview-opus-pr19, rereview-sol-pr19) that concern
//! native elements are among the probes; the component forwarding and imported constants are
//! out of the rule (its module documentation) and probed as missed reports.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::types::TypeScope;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_html::namespace::Namespace;
use solid_html::url::url_attribute;
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// What the runs must show for a probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    /// Reported (this many reports), and a run holds a `javascript:` URL in a URL sink.
    Reported(usize),
    /// Silent, and no run holds one.
    Safe,
    /// Silent, and a run holds one: a documented false negative.
    Missed,
}

use Expect::{Missed, Reported, Safe};

/// A probe: the module's definitions (they define `Inner`, the component the harness renders),
/// and what the rule and the runs must show.
struct Probe {
    source: &'static str,
    expect: Expect,
}

const fn probe(source: &'static str, expect: Expect) -> Probe {
    Probe { source, expect }
}

const PROBES: &[Probe] = &[
    // ---- Values -------------------------------------------------------------------------------
    probe(
        r#"const Inner = () => <a href="javascript:void(0)">x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <a href="JaVaScRiPt:void(0)">x</a>;"#,
        Reported(1),
    ),
    // C10a (#92): `@jsxImportSource @solidjs/web` names Solid's own runtime.
    probe(
        "/** @jsxImportSource @solidjs/web */\nconst Inner = () => <a href=\"javascript:void(0)\">x</a>;",
        Reported(1),
    ),
    // Leading spaces and C0 controls, tabs and newlines inside the scheme.
    probe(
        r#"const Inner = () => <a href={" \u0001\t java\tscr\nipt:void(0)"}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <a href={`  javascript\n:void(0)`}>x</a>;"#,
        Reported(1),
    ),
    // Entities the compiler decodes, and one it does not.
    probe(
        r#"const Inner = () => <a href="jav&#x09;ascript:void(0)">x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <a href="&#106;avascript&#58;void(0)">x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <a href="java&Tab;script:void(0)">x</a>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <a href="javascript&colon;void(0)">x</a>;"#,
        Safe,
    ),
    // A JSX string holds no escapes: `\t` is a backslash and a `t`.
    probe(
        r#"const Inner = () => <a href=" java\tscript:void(0)">x</a>;"#,
        Safe,
    ),
    // Near misses.
    probe(
        r#"const Inner = () => <a href="javascriptx:void(0)">x</a>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <a href={" javascript:void(0)"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <a href={"jаvascript:void(0)"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <a href="/javascript:void(0)">x</a>;"#,
        Safe,
    ),
    // U+0000: the template's and the server's markup parse it to U+FFFD; a property, or a value
    // written at run time, keeps it, and the URL parser strips it (N8, sol §4).
    probe(
        r#"const Inner = () => <a href={"\0javascript:void(0)"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <a prop:href={"\0javascript:void(0)"}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const Inner = () => <a href={`\0javascript:${code}`}>x</a>;"#,
        Reported(1),
    ),
    // Constants, known starts, conditionals.
    probe(
        r#"const S = "java"; const Inner = () => <a href={`${S}script:void(0)`}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const S = "java"; const Inner = () => <a href={S + "script:void(0)"}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const Inner = () => <a href={`javascript:${code}`}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const Inner = () => <a href={"javascript:" + code}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"let code = "void(0)"; const U = `javascript:${code}`; const Inner = () => <a href={U + "!"}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"let on = true; const Inner = () => <a href={on ? "javascript:void(0)" : "/"}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"let on = false; const Inner = () => <a href={on && "javascript:void(0)"}>x</a>;"#,
        Safe,
    ),
    // A string of known non-empty start is truthy: `&&` gives its right operand, `||` the
    // string itself (#80, opus-pr19-r2 3).
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const Inner = () => <a href={`javascript:${code}` && "/safe"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const Inner = () => <a href={("javascript:" + code) && "/safe"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const U = `javascript:${code}`; const Inner = () => <a href={U ? "/safe" : "javascript:void(0)"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const Inner = () => <a href={`javascript:${code}` || "/safe"}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const Inner = () => <a href={`javascript:${code}` ?? "/safe"}>x</a>;"#,
        Reported(1),
    ),
    // A `let` nothing writes: the compiler folds it into the template (the render facts' write).
    probe(
        r#"let code = "javascript:void(0)"; const Inner = () => <a href={code}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"let code = "java"; const Inner = () => <a href={code + "script:void(0)"}>x</a>;"#,
        Reported(1),
    ),
    // Written elsewhere: not known.
    probe(
        r#"let code = "javascript:void(0)"; const write = () => { code = "javascript:void(0)"; }; const Inner = () => <a href={code}>x</a>;"#,
        Missed,
    ),
    probe(
        r#"let code = "java"; const write = () => { code = "java"; }; const Inner = () => <a href={code + "script:void(0)"}>x</a>;"#,
        Missed,
    ),
    // The compiler folds the whole template into the markup, where U+0000 is U+FFFD.
    probe(
        r#"let code = "void(0)"; const Inner = () => <a href={`\0javascript:${code}`}>x</a>;"#,
        Safe,
    ),
    // ---- Sinks and namespaces -----------------------------------------------------------------
    probe(
        r#"const Inner = () => <form action="javascript:void(0)"><button formaction="javascript:void(0)">b</button></form>;"#,
        Reported(2),
    ),
    probe(
        r#"const Inner = () => <div><iframe src="javascript:void(0)" /></div>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <div><q cite="javascript:void(0)">q</q></div>;"#,
        Reported(1),
    ),
    // Inert where the element's own attributes say so, but the attribute holds the URL (the
    // message says only that: #80, opus-pr19-r2 7).
    probe(
        r#"const Inner = () => <div><iframe src="javascript:void(0)" srcdoc="<p>x</p>" /></div>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <div><button type="button" formaction="javascript:void(0)">b</button><input formaction="javascript:void(0)" /></div>;"#,
        Reported(2),
    ),
    probe(
        r#"const Inner = () => <a prop:href="javascript:void(0)">x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <button prop:formAction="javascript:void(0)">x</button>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <svg><a href="javascript:void(0)" /></svg>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <svg><use href="javascript:void(0)" /></svg>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <div><svg><a href="javascript:void(0)" /></svg></div>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <svg><iframe src="javascript:void(0)" /></svg>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><use href="javascript:void(0)" /></div>;"#,
        Safe,
    ),
    // SVG's `xlink:href` (a spelling TypeScript rejects; here unchecked): the XLink sink, in
    // the template, the server's markup and a value written at run time (#80).
    probe(
        r#"const Inner = () => <div><svg><a xlink:href="javascript:void(0)" /></svg></div>;"#,
        Reported(1),
    ),
    probe(
        r#"let code = "void(0)"; const write = () => { code = "void(0)"; }; const Inner = () => <div><svg><a xlink:href={`javascript:${code}`} /></svg></div>;"#,
        Reported(1),
    ),
    // Beside `href`, which a browser follows first: silent (the attribute still holds it).
    probe(
        r#"const Inner = () => <div><svg><a href="/" xlink:href="javascript:void(0)" /></svg></div>;"#,
        Missed,
    ),
    probe(
        r#"const Inner = () => <div><a xlink:href="javascript:void(0)">x</a></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <math><a href="javascript:void(0)" /></math>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><svg><foreignObject><a href="javascript:void(0)" /></foreignObject></svg></div>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <a title="javascript:void(0)">x</a>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div href="javascript:void(0)">x</div>;"#,
        Safe,
    ),
    // A spelling TypeScript rejects, where it does not check the file: it lands in the sink.
    probe(
        r#"const Inner = () => <a HREF="javascript:void(0)">x</a>;"#,
        Reported(1),
    ),
    // ---- Writers ------------------------------------------------------------------------------
    probe(
        r#"const Inner = () => <a href="/" href="javascript:void(0)">x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <a href="javascript:void(0)" href="/">x</a>;"#,
        Safe,
    ),
    probe(
        r#"let rest = { href: "/" }; const Inner = () => <a href="javascript:void(0)" {...rest}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"let rest = { title: "t" }; const Inner = () => <a href="javascript:void(0)" {...rest}>x</a>;"#,
        Missed,
    ),
    // N9: the server omits `prop:`, the DOM writes it after the template's attribute.
    probe(
        r#"const Inner = () => <a href="javascript:void(0)" prop:href="/">x</a>;"#,
        Missed,
    ),
    probe(
        r#"const Inner = () => <a prop:href="javascript:void(0)" href="/">x</a>;"#,
        Missed,
    ),
    // Under a root whose tag decides the server's markup: the server keeps `href` (#80).
    probe(
        r#"const Inner = () => <div><a href="javascript:void(0)" prop:href="/">x</a></div>;"#,
        Reported(1),
    ),
    // sol §3: a safe `href` written at run time beside the property: the fresh DOM and the
    // server's markup hold `/`, the hydrating client keeps the property's URL.
    probe(
        r#"const Inner = () => <a href={(() => "/")()} prop:href="javascript:void(0)">x</a>;"#,
        Missed,
    ),
    probe(
        r#"let seen; const Inner = () => <a ref={(el) => (seen = el)} href="javascript:void(0)">x</a>;"#,
        Reported(1),
    ),
    // ---- Builds (M) ---------------------------------------------------------------------------
    // sol-pr19 Medium: neither build renders it.
    probe(
        r#"import { isServer } from "@solidjs/web";
function Inner() {
  if (isServer) return <div>Server</div>;
  return isServer ? <a href="javascript:void(0)">discarded</a> : <div>Client</div>;
}"#,
        Safe,
    ),
    // rereview-opus N4.
    probe(
        r#"import { isServer } from "@solidjs/web";
function Inner() {
  if (isServer === true) return <div>Server</div>;
  return isServer ? <a href="javascript:void(0)">x</a> : <div>Client</div>;
}"#,
        Safe,
    ),
    probe(
        r#"import { isServer } from "@solidjs/web";
function Inner() {
  if (isServer) { if (1 > 0) { return <div>Server</div>; } }
  return isServer ? <a href="javascript:void(0)">x</a> : <div>Client</div>;
}"#,
        Safe,
    ),
    // rereview-sol §7: both branches return.
    probe(
        r#"import { isServer } from "@solidjs/web";
function Inner() {
  if (isServer) return <div>Server</div>;
  else return <div>Client</div>;
  return <a href="javascript:void(0)">discarded</a>;
}"#,
        Safe,
    ),
    // A live client-only branch, and a server-only one (its markup is what the hydrating client
    // adopts, before it renders the client's).
    probe(
        r#"import { isServer } from "@solidjs/web";
const Inner = () => <div>{isServer ? <b>s</b> : <a href="javascript:void(0)">c</a>}</div>;"#,
        Reported(1),
    ),
    probe(
        r#"import { isServer } from "@solidjs/web";
const Inner = () => <div>{isServer ? <a href="javascript:void(0)">s</a> : <b>c</b>}</div>;"#,
        Missed,
    ),
    // ---- Checklist probes (IMPLEMENTER-CHECKLIST B, C) --------------------------------------
    // B3: a built-in the program replaces: the constants' fold of `String(…)` is no proof (the
    // runtime holds `/`).
    probe(
        r#"globalThis.String = () => "/"; const Inner = () => <a href={String("javascript:void(0)")}>x</a>;"#,
        Safe,
    ),
    // B1, B2: user code behind a member or a conversion.
    probe(
        r#"const o = { get u() { return "javascript:void(0)"; } }; const Inner = () => <a href={o.u}>x</a>;"#,
        Missed,
    ),
    probe(
        r#"const o = { toString() { return "javascript:void(0)"; } }; const Inner = () => <a href={`${o}`}>x</a>;"#,
        Missed,
    ),
    probe(
        r#"const o = { toString() { return "/"; } }; const Inner = () => <a href={"javascript:" + o}>x</a>;"#,
        Reported(1),
    ),
    // B4: an optional chain may skip the read.
    probe(
        r#"let o = null; const touch = () => { o = null; }; const Inner = () => <a href={o?.u ?? "/"}>x</a>;"#,
        Safe,
    ),
    // B5: an assertion claims a literal type over another value.
    probe(
        r#"let code = "/"; const touch = () => { code = "/"; }; const Inner = () => <a href={code as "javascript:void(0)"}>x</a>;"#,
        Safe,
    ),
    // C2: `typeof window` decides the client build only; the server's is the environment's,
    // which may render (opus-pr19-r2 B2: an environment condition proves nothing never
    // renders). The client's branch here, which the harness's runs hold (its server defines
    // `window`, a DOM shim, so the server's branch would not show).
    probe(
        r#"const Inner = () => <div>{typeof window !== "undefined" ? <div><a href="javascript:void(0)" /></div> : <b />}</div>;"#,
        Reported(1),
    ),
    // C3: a `switch` whose case returns, a `try` whose block returns.
    probe(
        r#"function Inner() { switch (1) { case 1: return <b />; } return <a href="javascript:void(0)" />; }"#,
        Safe,
    ),
    probe(
        r#"function Inner() { try { return <b />; } finally { void 0; } return <a href="javascript:void(0)" />; }"#,
        Safe,
    ),
    probe(
        r#"function Inner() { try { return <b />; } finally { return <a href="javascript:void(0)" />; } }"#,
        Reported(1),
    ),
    // C4: a value marked static is written once, at run time, as it is.
    probe(
        r#"let code = "void(0)"; const touch = () => { code = "void(0)"; }; const Inner = () => <a href={/*@static*/ `javascript:${code}`}>x</a>;"#,
        Reported(1),
    ),
    // ---- Components (out of the rule) ---------------------------------------------------------
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    // sol-pr19 High: the props object written through an alias (the runtime has `/safe`).
    probe(
        r#"function Link(props) { const linkProps = props; linkProps.to = "/safe"; return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    // rereview-opus N1: `arguments`, a method's `this`.
    probe(
        r#"function Link(props) { arguments[0].to = "/safe"; return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { props.init(); return <a href={props.to}>link</a>; }
const Inner = () => <Link init={function () { this.to = "/safe"; }} to="javascript:void(0)" />;"#,
        Safe,
    ),
    // rereview-sol §5: comment-only children leave the `children` attribute.
    probe(
        r#"function ChildLink(props) { return <a href={props.children}>link</a>; }
const Inner = () => <ChildLink children="javascript:void(0)">{/* note */}</ChildLink>;"#,
        Missed,
    ),
];

/// What the probe module adds: the scan of every element's attributes, logged before the
/// component renders (in the hydrating run: the server's markup as the parser built it) and
/// after it mounted.
const HARNESS: &str = r#"
import { log } from "solid-equiv";
const __scan = (label) => {
  if (typeof document === "undefined") return;
  const found = [];
  for (const element of document.querySelectorAll("*")) {
    // `xlink:href` is the XLink sink only in the XLink namespace (the parser's foreign
    // attribute, `setAttributeNS`); `setAttribute("xlink:href")` makes another attribute.
    const values = [...element.attributes].map((attribute) => [
      attribute.name === "xlink:href" && attribute.namespaceURI !== "http://www.w3.org/1999/xlink" ? "xlink:href (no namespace)" : attribute.name,
      attribute.value,
    ]);
    // A browser's `formAction` setter writes the attribute; jsdom keeps an expando.
    if (Object.prototype.hasOwnProperty.call(element, "formAction")) values.push(["formaction", String(element.formAction)]);
    for (const [name, value] of values) {
      let protocol;
      try { protocol = new URL(value, "https://base.invalid/").protocol; } catch { protocol = "invalid"; }
      found.push([element.namespaceURI, element.localName, name, protocol]);
    }
  }
  log(label + " " + JSON.stringify(found));
};
export const App = () => {
  __scan("before");
  setTimeout(() => __scan("after"));
  return <Inner />;
};
"#;

fn source(probe: &Probe) -> String {
    format!("// @ts-nocheck\n{}\n{HARNESS}", probe.source)
}

/// The rule on `source`, a `.tsx` TypeScript does not check (its pragma), compiled for the DOM,
/// in a project that also renders on the server: the harness's hydrating run does.
fn rule(source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        server_render: Known::Known(true),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unknown,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/jsx-no-script-url").unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    )
}

fn input(name: &str, source: &str) -> Input {
    Input {
        path: format!("jsx-no-script-url/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    }
}

/// The scans a run logged under `label`: `(namespace, tag, attribute, protocol)`.
fn scans(
    logs: &serde_json::Value,
    run: &str,
    label: &str,
) -> Option<Vec<(String, String, String, String)>> {
    let (_, lines) = logs
        .as_object()?
        .iter()
        .find(|(name, _)| name.starts_with(run))?;
    let prefix = format!("order log {label} ");
    let line = lines
        .as_array()?
        .iter()
        .filter_map(|line| line.as_str())
        .filter_map(|line| line.strip_prefix(prefix.as_str()))
        .next_back()?;
    serde_json::from_str(line).ok()
}

/// Whether a scan holds a `javascript:` URL in a URL sink.
fn holds_script_url(scan: &[(String, String, String, String)]) -> bool {
    scan.iter().any(|(namespace, tag, name, protocol)| {
        let namespace = match namespace.as_str() {
            "http://www.w3.org/1999/xhtml" => Namespace::Html,
            "http://www.w3.org/2000/svg" => Namespace::Svg,
            _ => Namespace::MathMl,
        };
        protocol == "javascript:" && url_attribute(namespace, tag, name)
    })
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_rule_agrees_with_the_runtime() {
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
    let mut failures = Vec::new();
    let sources: Vec<String> = PROBES.iter().map(source).collect();
    for (probe, source) in PROBES.iter().zip(&sources) {
        let found = rule(source);
        let expected = match probe.expect {
            Reported(count) => count,
            Safe | Missed => 0,
        };
        if found.len() != expected {
            failures.push(format!(
                "{}: the rule reports {:?}, the probe says {expected}",
                probe.source,
                found.iter().map(|d| &d.message).collect::<Vec<_>>()
            ));
        }
        if found
            .iter()
            .any(|diagnostic| !diagnostic.suggestions.is_empty())
        {
            failures.push(format!("{}: a fix", probe.source));
        }
    }
    let cases: Vec<CaseInput> = sources
        .iter()
        .enumerate()
        .map(|(at, source)| CaseInput::single(input(&format!("probe-{at}"), source)))
        .collect();
    let mut checked = 0usize;
    for (probe, result) in PROBES.iter().zip(run(&cases, &config)) {
        assert!(!result.crashed(), "{}: {:?}", probe.source, result.crash);
        let Some(logs) = result.logs.as_ref() else {
            failures.push(format!("{}: no run", probe.source));
            continue;
        };
        let (Some(dom), Some(server), Some(hydrated)) = (
            scans(logs, "client a:dom", "after"),
            scans(logs, "hydrate a:domH", "before"),
            scans(logs, "hydrate a:domH", "after"),
        ) else {
            failures.push(format!("{}: no scan: {logs:#}", probe.source));
            continue;
        };
        let held = [&dom, &server, &hydrated].map(|scan| holds_script_url(scan));
        let any = held.iter().any(|held| *held);
        let agrees = match probe.expect {
            Reported(_) | Missed => any,
            Safe => !any,
        };
        if agrees {
            checked += 1;
        } else {
            failures.push(format!(
                "{}: a `javascript:` URL in the DOM, the server's markup, the hydrated DOM: {held:?}, the probe says {:?}\n  dom {dom:?}\n  server {server:?}\n  hydrated {hydrated:?}",
                probe.source, probe.expect
            ));
        }
    }
    eprintln!(
        "jsx-no-script-url: {checked} of {} probes held to the runtime",
        PROBES.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
