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
//! - **reported, unreached** (#388): no run holds one, but the JSX writes the URL into a URL
//!   attribute (an `isServer` branch neither build takes, code after a throw, a component
//!   that drops its children): the claim is the source's;
//! - **silent, safe**: no run holds one (a NUL the parser replaces, `&Tab;` left undecoded, a
//!   URL attribute of an element whose namespace makes it no URL, an element the parser does
//!   not make, a later writer replacing it);
//! - **silent, missed** (a documented false negative): a run holds one, and the probe says why.
//!
//! The reviews' reproducers (sol-pr19, rereview-opus-pr19, rereview-sol-pr19) that concern
//! native elements are among the probes; a prop a component forwards unchanged is probed with
//! the shapes it must stay silent on (#80 item 1), imported constants as missed reports.
//!
//! In a module `eval` makes opaque, a literal URL written in place is held to the runtime as a
//! real ES module (`runner/esm.cjs`): [`an_opaque_module_still_holds_its_own_literal_url`].
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::types::{Answer, TypeScope};
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, Build, CaseInput, Config, Mode, run, run_in, runner_dir};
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
    /// Reported (this many reports), and no run holds one (#388): the JSX writes the URL, but
    /// the element never lands (code that never runs, a component that drops its children).
    /// The claim is the source's.
    Unreached(usize),
}

use Expect::{Missed, Reported, Safe, Unreached};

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
        Unreached(1),
    ),
    // rereview-opus N4.
    probe(
        r#"import { isServer } from "@solidjs/web";
function Inner() {
  if (isServer === true) return <div>Server</div>;
  return isServer ? <a href="javascript:void(0)">x</a> : <div>Client</div>;
}"#,
        Unreached(1),
    ),
    probe(
        r#"import { isServer } from "@solidjs/web";
function Inner() {
  if (isServer) { if (1 > 0) { return <div>Server</div>; } }
  return isServer ? <a href="javascript:void(0)">x</a> : <div>Client</div>;
}"#,
        Unreached(1),
    ),
    // rereview-sol §7: both branches return.
    probe(
        r#"import { isServer } from "@solidjs/web";
function Inner() {
  if (isServer) return <div>Server</div>;
  else return <div>Client</div>;
  return <a href="javascript:void(0)">discarded</a>;
}"#,
        Unreached(1),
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
        Reported(1),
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
        Unreached(1),
    ),
    probe(
        r#"function Inner() { try { return <b />; } finally { void 0; } return <a href="javascript:void(0)" />; }"#,
        Unreached(1),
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
    // ---- Components: a prop forwarded unchanged (#80 item 1) -----------------------------------
    // Reported at the render site's attribute: the parameter only read by members, every render
    // site a tag of this module, the site's value judged in place, the element reached.
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    probe(
        r#"const Link = (props) => <div><a href={(props.to)}>link</a></div>;
const Inner = () => <Link to={"javascript:void(0)"} />;"#,
        Reported(1),
    ),
    // A `const`: not written in the element (its declaration may carry TypeScript's error).
    probe(
        r#"const U = "javascript:void(0)"; function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to={U} />;"#,
        Missed,
    ),
    // A known start only: a site passes one known string, or is not judged (missed).
    probe(
        r#"let code = "void(0)"; const touch = () => { code = "void(1)"; }; function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to={`javascript:${code}`} />;"#,
        Missed,
    ),
    // Entities the transform decodes in a component's string.
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="&#106;avascript&#58;void(0)" />;"#,
        Reported(1),
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="java&Tab;script:void(0)" />;"#,
        Safe,
    ),
    // The same component with a safe value, and with an unknown one, at other sites: only the
    // proven site.
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <><Link to="/" /><Link to={globalThis.__u} /><Link to="javascript:void(0)" /></>;"#,
        Reported(1),
    ),
    // Read elsewhere as a JSX expression container's whole value only (a `<Show>` beside the
    // sink); a case variant of the sink in a file TypeScript does not check (an HTML element
    // lowercases names); two sinks.
    probe(
        r#"import { Show } from "solid-js";
function Link(props) { return <div title={props.title}><Show when={props.on}>{props.title}</Show><a href={props.to}>link</a></div>; }
const Inner = () => <Link on={false} title="t" to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    // True reports on other sinks: SVG's `<a href>`; a frame, an object, a lone `formaction`
    // (one report per site); a `ref` that rewrites `href` (it runs before the attribute's
    // effect, and the server's markup keeps the URL).
    probe(
        r#"function Link(props) { return <svg><a href={props.to}><text>t</text></a></svg>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    probe(
        r#"function F(props) { return <div><iframe src={props.to} /><object data={props.to} /><button formaction={props.to}>b</button></div>; }
const Inner = () => <F to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    probe(
        r#"function Link(props) { return <a ref={(el) => { el.setAttribute("href", "/"); }} href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    probe(
        r#"function Link(props) { return <a HREF={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    probe(
        r#"function Go(props) { return <div><a href={props.to}>link</a><form action={props.to} /></div>; }
const Inner = () => <Go to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    // A declaration hoisted past the `return` that renders it.
    probe(
        r#"const Inner = () => { return <Link to="javascript:void(0)" />; function Link(props) { return <a href={props.to}>link</a>; } };"#,
        Reported(1),
    ),
    // The same name declared twice: the later declaration runs.
    probe(
        r#"const Inner = () => { function Link(props) { return <a href={props.to}>link</a>; } function Link(props) { return <b>{props.to}</b>; } return <Link to="javascript:void(0)" />; };"#,
        Safe,
    ),
    // A key `Object.prototype` holds: the site's own property shadows it.
    probe(
        r#"function Link(props) { return <a href={props.toString}>link</a>; }
const Inner = () => <Link toString="javascript:void(0)" />;"#,
        Reported(1),
    ),
    // A form's `action` (its other attributes not read here: the held message).
    probe(
        r#"function Go(props) { return <form action={props.to}><button>go</button></form>; }
const Inner = () => <Go to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    // Rendered only by the server's build: its markup holds the URL, judged under a root whose
    // tag decides the namespace (a root `<a>`'s is the caller's: #80 item 3, missed).
    probe(
        r#"import { isServer } from "@solidjs/web";
function Link(props) { return <div><a href={props.to}>link</a></div>; }
const Inner = () => <div>{isServer ? <Link to="javascript:void(0)" /> : null}</div>;"#,
        Reported(1),
    ),
    probe(
        r#"import { isServer } from "@solidjs/web";
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <div>{isServer ? <Link to="javascript:void(0)" /> : null}</div>;"#,
        Reported(1),
    ),
    // The component renders the element only in the client build.
    probe(
        r#"import { isServer } from "@solidjs/web";
function Link(props) { return isServer ? <span>s</span> : <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    // The site in a branch neither build takes, the element in code that never runs.
    probe(
        r#"import { isServer } from "@solidjs/web";
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <div>{isServer && !isServer ? <Link to="javascript:void(0)" /> : null}</div>;"#,
        Unreached(1),
    ),
    probe(
        r#"function Link(props) { if (false) { return <a href={props.to}>link</a>; } return <span>s</span>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Unreached(1),
    ),
    // Read only in a handler, or through a sanitizer: no element writes it.
    probe(
        r#"function Link(props) { return <button onClick={() => { globalThis.__to = props.to; }}>b</button>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"const clean = (url) => (/^javascript:/i.test(url) ? "/blocked" : url);
function Link(props) { return <a href={clean(props.to)}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    // A later writer of the key at the site.
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" {...{ to: "/" }} />;"#,
        Safe,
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
    probe(
        r#"function Link(props) { Object.assign(props, { to: "/safe" }); return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    // rereview-sol §5: comment-only children leave the `children` attribute (`children` is not
    // judged: a kept child may write it).
    probe(
        r#"function ChildLink(props) { return <a href={props.children}>link</a>; }
const Inner = () => <ChildLink children="javascript:void(0)">{/* note */}</ChildLink>;"#,
        Missed,
    ),
    // Missed: a site this module does not show all of, a site whose keys are not all known, a
    // parameter used otherwise than by member reads, a value changed on the way.
    probe(
        r#"import { Dynamic } from "@solidjs/web";
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Dynamic component={Link} to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"export function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"const rest = { title: "t" }; function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link {...rest} to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link __proto__={{ title: "t" }} to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"import { merge } from "solid-js";
function Link(props) { const merged = merge({ to: "/" }, props); return <a href={merged.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props) { const { to, ...rest } = props; return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props) { return <a href={props.to + ""}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props) { return <a href={`${props.to}`}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    // Two levels: the outer site passes a member read, which the constants do not know.
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
function Outer(props) { return <Link to={props.to} />; }
const Inner = () => <Outer to="javascript:void(0)" />;"#,
        Missed,
    ),
    // Any use of the parameter other than a container's whole value, though it decides
    // nothing here: missed.
    probe(
        r#"function Link(props) { const t = props.title; if (props.on) { void props.to.length; } return <a title={t} href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props) { return <a href={props.to} onClick={() => props.to.length}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    // A component that decides whether the sink renders (review B2): on the prop itself, or on
    // another; through a condition, a throw caught, a closure, an element made and dropped, a
    // control-flow component, a component that drops its children, a loop.
    probe(
        r#"function Link(props) { if (/^javascript:/i.test(props.to)) return <span>blocked</span>; return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { return ok(props.to) ? <a href={props.to}>link</a> : <span>blocked</span>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.to !== "javascript:void(0)"}><a href={props.to}>link</a></Show>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.to.startsWith("https:")}><a href={props.to}>link</a></Show>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { return props.to.startsWith("javascript:") ? <span>blocked</span> : <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { return props.ok ? <a href={props.to}>link</a> : <span>no</span>; }
const Inner = () => <Link ok={false} to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.show}><a href={props.to}>link</a></Show>; }
const Inner = () => <><Link show={true} to="/" /><Link show={false} to="javascript:void(0)" /></>;"#,
        Unreached(1),
    ),
    probe(
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.show}>{() => <a href={props.to}>link</a>}</Show>; }
const Inner = () => <Link show={false} to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"import { Switch, Match } from "solid-js";
function Link(props) { return <Switch fallback={<span>no</span>}><Match when={props.show}><a href={props.to}>link</a></Match></Switch>; }
const Inner = () => <Link show={false} to="javascript:void(0)" />;"#,
        Unreached(1),
    ),
    probe(
        r#"function Link(props) { if (props.hide) return null; return <a href={props.to}>link</a>; }
const Inner = () => <><Link to="/" /><Link hide to="javascript:void(0)" /></>;"#,
        Safe,
    ),
    probe(
        r#"const assertSafe = (u) => { if (/^javascript:/i.test(u)) throw new Error("blocked"); };
function Link(props) { try { assertSafe(props.to); } catch { return <span>blocked</span>; } return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { const el = <a href={props.to}>link</a>; return ok(props.to) ? el : <span>blocked</span>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { const make = () => <a href={props.to}>link</a>; return ok(props.to) ? make() : <span>blocked</span>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { const make = () => <a href={props.to}>link</a>; return <span>s</span>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={false}><a href={props.to}>link</a></Show>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Unreached(1),
    ),
    probe(
        r#"function Hide(props) { return <span>h</span>; }
function Link(props) { return <Hide><a href={props.to}>link</a></Hide>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Unreached(1),
    ),
    probe(
        r#"import { For } from "solid-js";
function Link(props) { return <For each={props.items}>{() => <a href={props.to}>link</a>}</For>; }
const Inner = () => <Link items={[]} to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { for (const u of [props.to].filter((u) => u.startsWith("/"))) return <a href={u}>link</a>; return <span>none</span>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"const open = () => false;
function Link(props) { return <div>{open() && <a href={props.to}>link</a>}</div>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Unreached(1),
    ),
    // Round 2: a site that may never run (a false `<Show>`, a wrapper that drops its children,
    // an empty `<For>`, a data condition), and one that does (`<Loading>` with nothing pending:
    // missed); a value the site may not pass (a validator's conditional, regular expression or
    // strict equality; a logical whose test is data: missed); a `const` declared after the
    // component that reads it (initialized before it renders; missed: not written in the
    // element).
    probe(
        r#"import { Show } from "solid-js";
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Show when={false}><Link to="javascript:void(0)" /></Show>;"#,
        Unreached(1),
    ),
    probe(
        r#"function Hide() { return <span>hidden</span>; }
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Hide><Link to="javascript:void(0)" /></Hide>;"#,
        Unreached(1),
    ),
    probe(
        r#"import { For } from "solid-js";
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <For each={[]}>{() => <Link to="javascript:void(0)" />}</For>;"#,
        Unreached(1),
    ),
    probe(
        r#"const show = () => false;
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => (show() ? <Link to="javascript:void(0)" /> : <span>blocked</span>);"#,
        Unreached(1),
    ),
    probe(
        r#"import { Loading } from "solid-js";
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Loading fallback={<span>wait</span>}><Link to="javascript:void(0)" /></Loading>;"#,
        Reported(1),
    ),
    probe(
        r#"const u = "javascript:void(0)"; const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to={ok(u) ? u : "/blocked"} />;"#,
        Safe,
    ),
    probe(
        r#"const u = "javascript:void(0)"; const ok = (u) => u !== "javascript:void(0)";
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to={ok(u) ? u : "/blocked"} />;"#,
        Safe,
    ),
    probe(
        r#"const u = "javascript:void(0)"; let blocked = false; const block = () => { blocked = true; };
function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to={(blocked && "/blocked") || u} />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to={U} />;
const U = "javascript:void(0)";"#,
        Missed,
    ),
    // The reviews' other component shapes: a later spread on the sink, `&colon;` (no JSX
    // decoding), a shadowed component name, a write in a closure nobody calls, the same name
    // twice at the site (the later one wins); `prop:href` beside `href` and the `ref` key, both
    // held by the server's markup only (#80 item 5).
    probe(
        r#"const extra = { href: "/" }; function Link(props) { return <a href={props.to} {...extra}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript&colon;void(0)" />;"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => { const Link = (p) => <b>{p.to}</b>; return <Link to="javascript:void(0)" />; };"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { const reset = () => { props.to = "/"; }; return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" to="/" />;"#,
        Safe,
    ),
    probe(
        r#"function Link(props) { return <a href={props.to} prop:href="/">link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props) { return <a href={props.ref}>link</a>; }
const Inner = () => <Link ref="javascript:void(0)" />;"#,
        Missed,
    ),
    // Round 4's spot checks: a method on the prop (missed); a default parameter the site's
    // props replace; a `let` written before the render; a throwing sibling inside `Link` with
    // the site under `<Errored>`; a whitespace and case variant written in place.
    probe(
        r#"function Link(props) { return <a href={props.to.trim()}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Missed,
    ),
    probe(
        r#"function Link(props = { to: "/" }) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to="javascript:void(0)" />;"#,
        Reported(1),
    ),
    probe(
        r#"let U = "javascript:void(0)"; [U] = ["/"]; function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to={U} />;"#,
        Safe,
    ),
    probe(
        r#"import { Errored } from "solid-js";
function AssertSafe(props) { if (String(props.url).startsWith("javascript:")) throw new Error("x"); return null; }
function Link(props) { return <div><AssertSafe url={props.to} /><a href={props.to}>link</a></div>; }
const Inner = () => <Errored fallback={<span>e</span>}><Link to="javascript:void(0)" /></Errored>;"#,
        Unreached(1),
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <div>{true ? <Link to={" JavaScript:void(0)"} /> : null}</div>;"#,
        Reported(1),
    ),
    // S1 at the caller: a site on a dead path (`if (false)`, after an unconditional `return`).
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => { if (false) { return <Link to="javascript:void(0)" />; } return <span>s</span>; };"#,
        Unreached(1),
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => { return <span>s</span>; return <Link to="javascript:void(0)" />; };"#,
        Unreached(1),
    ),
    // Written in the element: a template of literals, `as const` erased; an entity-encoded
    // string attribute (the transform decodes it: the prop is `javascript:void(0)`).
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => <Link to={`${"javascript:"}void(0)`} />;"#,
        Reported(1),
    ),
];

/// Code that never runs (ruling M's forms, #261): each dead form beside a twin a token apart
/// that runs, held to the runtime by `the_rule_agrees_with_the_runtime` (production) and
/// `dead_forms_hold_in_development`. Since #388 both are reported: the dead form is
/// `Unreached` (no run holds its URL), the twin `Reported`.
const DEAD: &[Probe] = &[
    // D1, Solid's control flow with a literal condition: never read.
    probe(
        r#"import { Show } from "solid-js";
const Inner = () => <main><Show when={false}><div><a href="javascript:void(0)">x</a></div></Show></main>;"#,
        Unreached(1),
    ),
    probe(
        r#"import { Show } from "solid-js";
const Inner = () => <main><Show when={true}><div><a href="javascript:void(0)">x</a></div></Show></main>;"#,
        // #388: reported, and the URL lands (#230 had missed it as undecided).
        Reported(1),
    ),
    probe(
        r#"import { Show } from "solid-js";
const Inner = () => <main><Show when={false}>{() => <div><a href="javascript:void(0)">x</a></div>}</Show></main>;"#,
        Unreached(1),
    ),
    probe(
        r#"import { Show } from "solid-js";
const Inner = () => <main><Show when={false} fallback={<div><a href="javascript:void(0)">x</a></div>}>x</Show></main>;"#,
        // #388: reported, and the URL lands (#230 had missed it as undecided).
        Reported(1),
    ),
    probe(
        r#"import { For } from "solid-js";
const Inner = () => <main><For each={[]}>{() => <div><a href="javascript:void(0)">x</a></div>}</For></main>;"#,
        Unreached(1),
    ),
    probe(
        r#"import { For } from "solid-js";
const Inner = () => <main><For each={[1]}>{() => <div><a href="javascript:void(0)">x</a></div>}</For></main>;"#,
        // #388: reported, and the URL lands (#230 had missed it as undecided).
        Reported(1),
    ),
    // S2 and D2, after a certain throw (an IIFE, a member read of `null`, a call of a helper
    // that always throws).
    probe(
        r#"const Inner = () => { try { (() => { throw 0; })(); return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { (() => {})(); return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { null.x; return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { void null; return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { const f = () => { null.x; return <div><a href="javascript:void(0)">x</a></div>; }; try { return <main>{f()}</main>; } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { const f = () => { void null; return <div><a href="javascript:void(0)">x</a></div>; }; try { return <main>{f()}</main>; } catch {} return <main />; };"#,
        Reported(1),
    ),
    // D2, a member read of a binding in its temporal dead zone (the test's own pins:
    // `solid_check/tests/jsx_no_script_url.rs`, `a_dead_zone_a_finally_or_a_class_throw_is_reported`).
    probe(
        r#"const Inner = () => { try { u.x; let u = { x: 1 }; return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { let u = { x: 1 }; u.x; return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { typeof K.name; const K = null; return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { switch (1) { case 1: u.x; case 2: let u = {}; } return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { const g = () => u.x; let u = {}; g(); return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Reported(1),
    ),
    // A finalizer that returns, throws or may return overrides the block's `return`: the
    // element is built, never the component's result.
    probe(
        r#"const Inner = () => { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { return <main />; } };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally {} };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { throw 0; } } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { const v = <main><div><a href="javascript:void(0)">x</a></div></main>; try { return v; } finally { if (globalThis.document !== null) return <main />; } };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch { return <main />; } };"#,
        Reported(1),
    ),
    // A finalizer that always ends normally (a `break` of its own loop or label, a dead
    // `return`, a `throw` it catches) leaves the block's `return` the result (the test's own
    // pins: `solid_check/tests/jsx_no_script_url.rs`, `a_dead_zone_a_finally_or_a_class_throw_is_reported`);
    // a `catch` pattern that throws again does not.
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { for (const i of [1]) { break; } } } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { l: { break l; } } } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { if (false) return <main />; } } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { try { throw 0; } catch {} } } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { try { throw null; } catch ({ a }) { void a; } } } catch {} return <main />; };"#,
        Unreached(1),
    ),
    // A certain throw where a class is defined (a static initializer or block, a field's
    // computed key) ends the finalizer abruptly, and the code after the class never runs; an
    // instance field's initializer runs at construction. A loop whose body breaks among its own
    // statements ends (the test's own pins: `solid_check/tests/jsx_no_script_url.rs`,
    // `a_dead_zone_a_finally_or_a_class_throw_is_reported`).
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { class A { static x = null.y; } } } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { class A { [null.y] = 1; } } } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { class A { static a = 1; static { null.y; } } } } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { class A { x = null.y; } } } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { class A { static x = null.y; } return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { try { class A { static m() { null.y; } } return <main><div><a href="javascript:void(0)">x</a></div></main>; } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { for (;;) { void 0; break; } } } catch {} return <main />; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { try { try { return <main><div><a href="javascript:void(0)">x</a></div></main>; } finally { while (true) { for (const j of [1]) { continue; } break; } } } catch {} return <main />; };"#,
        Reported(1),
    ),
    // An insert of the same template that always throws (D2's call, read at a native
    // element's child): with no boundary above, the client's render effect throws out of the
    // template's code (with one, it routes the throw there and the boundary shows its
    // fallback), and the server's `ssr` call throws, so the template is in no output, before
    // or after the insert, at any depth of the template.
    probe(
        r#"const boom = () => { throw new Error("b"); };
const T = () => <main><a href="javascript:void(0)">x</a>{boom()}</main>;
const Inner = () => { try { return T(); } catch { return <b>e</b>; } };"#,
        Unreached(1),
    ),
    probe(
        r#"function boom(n) { throw new Error("b" + n); }
const T = () => <main>{boom(1)}<div><p><a href="javascript:void(0)">x</a></p></div></main>;
const Inner = () => { try { return T(); } catch { return <b>e</b>; } };"#,
        Unreached(1),
    ),
    probe(
        r#"const boom = () => { throw new Error("b"); };
const T = () => <main><div><a href="javascript:void(0)">x</a></div><p>{boom()}</p></main>;
const Inner = () => { try { return T(); } catch { return <b>e</b>; } };"#,
        Unreached(1),
    ),
    probe(
        r#"const fine = () => "y";
const T = () => <main><a href="javascript:void(0)">x</a>{fine()}</main>;
const Inner = () => { try { return T(); } catch { return <b>e</b>; } };"#,
        Reported(1),
    ),
    // A ref takes the element before the insert runs: under a boundary (where the insert does
    // not throw) its fallback may mount it. The rule declines a template with a ref; here it
    // is reported as the JSX that writes it (#388).
    probe(
        r#"import { Errored } from "solid-js";
let keep = null;
const boom = () => { throw new Error("b"); };
const T = () => <main><a ref={(el) => (keep = el)} href="javascript:void(0)">x</a>{boom()}</main>;
const Inner = () => <Errored fallback={() => keep}><T /></Errored>;"#,
        Reported(1),
    ),
    // The same under a boundary, with no ref: the fallback in place of the template.
    probe(
        r#"import { Errored } from "solid-js";
const boom = () => { throw new Error("b"); };
const T = () => <main><a href="javascript:void(0)">x</a>{boom()}</main>;
const Inner = () => <Errored fallback={<b>e</b>}><T /></Errored>;"#,
        Unreached(1),
    ),
    // A component child that never returns, under the client's eager `createComponent`.
    probe(
        r#"const Inner = () => { const B = () => { throw new Error("b"); }; const T = () => <main><a href="javascript:void(0)">x</a><B /></main>; try { return T(); } catch { return <b>e</b>; } };"#,
        Unreached(1),
    ),
    // #261 S9: an own `forEach` replacing the built-in; #254: a guard over a constant string.
    probe(
        r#"const Inner = () => { let v = "none"; const xs = [0]; xs.forEach = () => {}; xs.forEach(() => { v = <a href="javascript:void(0)">x</a>; }); return <main>{v}</main>; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { let v = "none"; [].forEach(() => { v = <a href="javascript:void(0)">x</a>; }); return <main>{v}</main>; };"#,
        Unreached(1),
    ),
    probe(
        r#"const U = "javascript:void(0)"; const Inner = () => U.startsWith("javascript:") ? <b>blocked</b> : <a href={U}>x</a>;"#,
        Unreached(1),
    ),
    // Under a boundary the client's insert does not throw: the template is returned, and code
    // that mounts it itself holds the URL (the premise: only Solid's render mounts what an
    // entry returns). Reported (#388).
    probe(
        r#"import { Errored } from "solid-js";
const boom = () => { throw new Error("b"); };
const T = () => <main><a href="javascript:void(0)">x</a>{boom()}</main>;
const U = () => { const el = T(); queueMicrotask(() => document.body.append(el)); return el; };
const Inner = () => <Errored fallback={<b>e</b>}><U /></Errored>;"#,
        Reported(1),
    ),
    // Hydration, an insert that throws in the client alone: the server's markup holds the
    // template with the server's value (safe here), and the client's throw comes before any
    // effect writes its own: the hydrated DOM keeps the server's. Under a boundary too, where
    // the client returns the template and the boundary's fallback replaces it.
    probe(
        r#"import { isServer } from "@solidjs/web";
const boom = () => { if (!isServer) throw new Error("b"); return ""; };
const T = () => <main><a href={isServer ? "/" : "javascript:void(0)"}>x</a>{boom()}</main>;
const Inner = () => { try { return T(); } catch { return <b>e</b>; } };"#,
        Unreached(1),
    ),
    probe(
        r#"import { isServer } from "@solidjs/web";
import { Errored } from "solid-js";
const boom = () => { if (!isServer) throw new Error("b"); return ""; };
export const T = () => <main><a href={isServer ? "/" : "javascript:void(0)"}>x</a>{boom()}</main>;
const Inner = () => <Errored fallback={<b>e</b>}><T /></Errored>;"#,
        Unreached(1),
    ),
    // S3 and D0, a function never called.
    probe(
        r#"const Inner = () => { const never = () => <div><a href="javascript:void(0)">x</a></div>; return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { const once = () => <div><a href="javascript:void(0)">x</a></div>; return <main>{once()}</main>; };"#,
        Reported(1),
    ),
    // D3, a slot a local component never reads.
    probe(
        r#"const W = (p) => <p />;
const Inner = () => <main><W><div><a href="javascript:void(0)">x</a></div></W></main>;"#,
        Unreached(1),
    ),
    probe(
        r#"const W = (p) => <p>{p.children}</p>;
const Inner = () => <main><W><div><a href="javascript:void(0)">x</a></div></W></main>;"#,
        // #388: reported, and the URL lands (#230 had missed it as undecided).
        Reported(1),
    ),
    // A forwarded site (#80 item 1) never run.
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => { const never = () => <Link to="javascript:void(0)" />; return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => { const once = () => <Link to="javascript:void(0)" />; return <main>{once()}</main>; };"#,
        Reported(1),
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => { try { null.x; return <main><Link to="javascript:void(0)" /></main>; } catch {} return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const Inner = () => { try { void null; return <main><Link to="javascript:void(0)" /></main>; } catch {} return <main />; };"#,
        Reported(1),
    ),
];

/// A sink that does not land (a component's children, a callback, a condition never decided,
/// a local component rendered only there): #230 left it silent; since #388 it is reported
/// (`Unreached`: no run holds its URL); each twin lands and is reported.
const UNRENDERED: &[Probe] = &[
    // Built and dropped (in no function's result), stored, a component rendered or a helper
    // called for nothing, a `let` written again: in no output, reported (#388). Held by a
    // `const` read in the result, or by a `let`'s one write before it: the URL lands.
    probe(
        r#"const Inner = () => { const x = <a href="javascript:void(0)">x</a>; return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => <main>{void <a href="javascript:void(0)">x</a>}{[<a href="javascript:void(0)">y</a>].length}</main>;"#,
        Unreached(2),
    ),
    probe(
        r#"const keep = [];
const Inner = () => { keep.push(<a href="javascript:void(0)">x</a>); return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const L = () => <a href="javascript:void(0)">x</a>;
const Inner = () => { const unused = <L />; L(); return <main />; };"#,
        Unreached(1),
    ),
    probe(
        r#"const el = <a href="javascript:void(0)">x</a>;
const Inner = () => <main />;"#,
        Unreached(1),
    ),
    probe(
        r#"const Inner = () => { const x = <a href="javascript:void(0)">x</a>; return <main>{x}</main>; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { let v = "none"; try { void null; v = <div><a href="javascript:void(0)">x</a></div>; } catch {} return <main>{v}</main>; };"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => { let v = <a href="javascript:void(0)">x</a>; v = "none"; return <main>{v}</main>; };"#,
        Unreached(1),
    ),
    // A wrapper that drops its children (its spread hides its reads from D3).
    probe(
        r#"const W = (p) => <p {...p} children={null} />;
const L = () => <a href="javascript:void(0)">x</a>;
const Inner = () => <main><W><L /></W></main>;"#,
        Unreached(1),
    ),
    probe(
        r#"const W = (p) => <p {...p} children={null} />;
const L = () => <a href="javascript:void(0)">x</a>;
const Inner = () => <main><W /><L /></main>;"#,
        Reported(1),
    ),
    // Solid's control flow around a local component two levels down.
    probe(
        r#"import { Show } from "solid-js";
const L = () => <a href="javascript:void(0)">x</a>;
const M = () => <div><L /></div>;
const Inner = () => <main><Show when={false}><M /></Show></main>;"#,
        Unreached(1),
    ),
    probe(
        r#"const L = () => <a href="javascript:void(0)">x</a>;
const M = () => <div><L /></div>;
const Inner = () => <main><M /></main>;"#,
        Reported(1),
    ),
    probe(
        r#"import { For } from "solid-js";
const L = () => <a href="javascript:void(0)">x</a>;
const Inner = () => <main><For each={[]}>{() => <L />}</For></main>;"#,
        Unreached(1),
    ),
    // A guard the rule cannot decide (it is false here), and an empty array's callback.
    probe(
        r#"const ok = (u) => !u.toLowerCase().startsWith("javascript:");
const U = "javascript:void(0)";
const Inner = () => <main>{ok(U) ? <a href={U}>x</a> : null}</main>;"#,
        Unreached(1),
    ),
    probe(
        r#"const U = "javascript:void(0)";
const Inner = () => <main><a href={U}>x</a></main>;"#,
        Reported(1),
    ),
    probe(
        r#"const L = () => <a href="javascript:void(0)">x</a>;
const Inner = () => <main>{[].map(() => <L />)}</main>;"#,
        Unreached(1),
    ),
    probe(
        r#"const L = () => <a href="javascript:void(0)">x</a>;
const Inner = () => <main>{L()}</main>;"#,
        Reported(1),
    ),
    // A forwarded site under a wrapper that drops it.
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const W = (p) => <p {...p} children={null} />;
const Inner = () => <main><W><Link to="javascript:void(0)" /></W></main>;"#,
        Unreached(1),
    ),
    probe(
        r#"function Link(props) { return <a href={props.to}>link</a>; }
const S = () => <Link to="javascript:void(0)" />;
const Inner = () => <main><S /></main>;"#,
        Reported(1),
    ),
];

/// Probes run as a `.tsx` TypeScript checks (no pragma), with a type layer that answers that
/// TypeScript reports nothing (#244): a value is judged as its own text says, through the local
/// `const`s it is read from, and nothing else. The dead paths (S1) must stay silent; a value
/// read through another declaration is a documented miss.
const CHECKED: &[Probe] = &[
    probe(
        r#"const U = "javascript:void(0)"; const Inner = () => <a href={U}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"function Inner() { const U: string = "javascript:void(0)"; return <a href={U}>x</a>; }"#,
        Reported(1),
    ),
    probe(
        r#"const U = `javascript:${"void(0)"}` as const; const Inner = () => <a href={U}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <a href={U}>x</a>; const U = "javascript:void(0)";"#,
        Reported(1),
    ),
    probe(
        r#"let on = true; const U = "javascript:void(0)"; const Inner = () => <a href={on ? U : "/"}>x</a>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <a href={"javascript:void(0)" as string}>x</a>;"#,
        Reported(1),
    ),
    // S1: a path no build takes.
    probe(
        r#"const U = "javascript:void(0)"; const Inner = () => (false ? <a href={U}>x</a> : <b />);"#,
        Unreached(1),
    ),
    probe(
        r#"const U = "javascript:void(0)"; const Inner = () => <b>{false && <a href={U}>x</a>}</b>;"#,
        Unreached(1),
    ),
    probe(
        r#"const U = "javascript:void(0)"; function Inner() { return <b />; return <a href={U}>x</a>; }"#,
        Unreached(1),
    ),
    probe(
        r#"const U = "javascript:void(0)"; function Dead() { return <a href={U}>x</a>; } const Inner = () => <b />;"#,
        Unreached(1),
    ),
    probe(
        r#"const U = "javascript:void(0)"; const Inner = () => <a href={false ? U : "/"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"const C = false; const U = "javascript:void(0)"; const Inner = () => <a href={C ? U : "/"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"const U = "javascript:void(0)"; const Inner = () => <a href={U && "/"}>x</a>;"#,
        Safe,
    ),
    probe(
        r#"const U = "/javascript:void(0)"; const Inner = () => <a href={U}>x</a>;"#,
        Safe,
    ),
    // Read through a declaration the rule does not follow (#244): missed.
    probe(
        r#"let U = "javascript:void(0)"; const Inner = () => <a href={U}>x</a>;"#,
        Missed,
    ),
    probe(
        r#"const V = "javascript:void(0)"; const U = V; const Inner = () => <a href={U}>x</a>;"#,
        Missed,
    ),
    probe(
        r#"const { U } = { U: "javascript:void(0)" }; const Inner = () => <a href={U}>x</a>;"#,
        Missed,
    ),
    probe(
        r#"const S = "java"; const Inner = () => <a href={`${S}script:void(0)`}>x</a>;"#,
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

/// [`source`] for a [`CHECKED`] probe: no pragma.
fn checked_source(probe: &Probe) -> String {
    format!("{}\n{HARNESS}", probe.source)
}

/// The rule on `source`, a `.tsx` TypeScript does not check (its pragma), compiled for the DOM,
/// in a project that also renders on the server: the harness's hydrating run does. With
/// `checked`, a `.tsx` TypeScript checks, every type question answered no: TypeScript reports
/// nothing, anywhere.
fn rule(source: &str, checked: bool) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        server_render: Known::Known(true),
        // A compile's own options: the marker and built-ins are attested (M4).
        static_marker: Known::Known(AnalysisOptions::default().static_marker.to_owned()),
        built_ins: Known::Known(AnalysisOptions::default().built_ins.to_vec()),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            programs: if checked {
                TypeScope::Checked
            } else {
                TypeScope::Unknown
            },
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/jsx-no-script-url").unwrap();
    let rules = [solid_check::RuleSetting::new(check, Severity::Error)];
    if !checked {
        return solid_check::run(&module, &facts, None, &options, &rules);
    }
    let typed = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &rules,
        &solid_check::Shared::default(),
    );
    let mut diagnostics = typed.diagnostics;
    for case in &typed.pending {
        diagnostics.extend(case.resolve(|_| Answer::No).iter().cloned());
    }
    diagnostics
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
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let mut failures = Vec::new();
    let probes: Vec<(&Probe, bool)> = PROBES
        .iter()
        .map(|probe| (probe, false))
        .chain(DEAD.iter().map(|probe| (probe, false)))
        .chain(UNRENDERED.iter().map(|probe| (probe, false)))
        .chain(CHECKED.iter().map(|probe| (probe, true)))
        .collect();
    let sources: Vec<String> = probes
        .iter()
        .map(|&(probe, checked)| {
            if checked {
                checked_source(probe)
            } else {
                source(probe)
            }
        })
        .collect();
    for (&(probe, checked), source) in probes.iter().zip(&sources) {
        let found = rule(source, checked);
        let expected = match probe.expect {
            Reported(count) | Unreached(count) => count,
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
    for (&(probe, _), result) in probes.iter().zip(run(&cases, &config)) {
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
            Safe | Unreached(_) => !any,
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
        probes.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// [`DEAD`] and [`UNRENDERED`] in the development build (`ours+dev=true`): Solid's development entries read no
/// child, call no callback and catch no throw the production ones do not, so each dead form
/// holds no `javascript:` URL there either, and each twin (and each documented miss) does.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dead_forms_hold_in_development() {
    let backend = Backend::parse("ours+dev=true").unwrap();
    let config = Config {
        a: &backend,
        b: &backend,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let probes: Vec<&Probe> = DEAD.iter().chain(UNRENDERED).collect();
    let sources: Vec<String> = probes.iter().map(|probe| source(probe)).collect();
    let cases: Vec<CaseInput> = sources
        .iter()
        .enumerate()
        .map(|(at, source)| CaseInput::single(input(&format!("dead-dev-{at}"), source)))
        .collect();
    let mut failures = Vec::new();
    for (probe, result) in probes
        .iter()
        .zip(run_in(&cases, &config, Build::Development))
    {
        assert!(!result.crashed(), "{}: {:?}", probe.source, result.crash);
        let held = result.logs.as_ref().and_then(|logs| {
            Some([
                scans(logs, "client a:dom", "after")?,
                scans(logs, "hydrate a:domH", "before")?,
                scans(logs, "hydrate a:domH", "after")?,
            ])
        });
        let Some(held) = held else {
            failures.push(format!("{}: no scan: {:?}", probe.source, result.logs));
            continue;
        };
        let held = held.map(|scan| holds_script_url(&scan));
        let any = held.iter().any(|held| *held);
        if any != matches!(probe.expect, Reported(_) | Missed) {
            failures.push(format!(
                "{}: a `javascript:` URL in the development DOM, server markup, hydrated DOM: {held:?}, the probe says {:?}",
                probe.source, probe.expect
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #374: an `option` or `optgroup` where no `select` may be open around it, and SVG's own
/// `plaintext` (and other tags of no breakout in foreign content). Each probe with what the
/// rule reports and, per run, whether it holds a `javascript:` URL in a URL sink: the fresh DOM
/// after mount, the server's markup as the parser builds it, the hydrated DOM. jsdom's parser
/// (parse5 7) has the older "in select" insertion mode, which drops an option's elements; the
/// customizable select's parser (Chromium) keeps them, so a `select` open around an option
/// leaves the parsers in disagreement: the rule judges neither (the server's markup always,
/// where a caller may write a root in a `select`).
const SELECT_FAMILY_AND_FOREIGN: &[(&str, usize, [bool; 3], bool)] = &[
    (
        r#"const Inner = () => <div><option><a href="javascript:void(0)">x</a></option></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <option><a href="javascript:void(0)">x</a></option>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <option><b><a href="javascript:void(0)">x</a></b></option>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <datalist><option><a href="javascript:void(0)">x</a></option></datalist>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><optgroup><option><a href="javascript:void(0)">x</a></option></optgroup></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <optgroup><a href="javascript:void(0)">x</a></optgroup>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><option><svg><a href="javascript:void(0)">x</a></svg></option></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <svg><foreignObject><option><a href="javascript:void(0)">x</a></option></foreignObject></svg>;"#,
        1,
        [true, true, true],
        true,
    ),
    // Its own template is parsed alone and inserted into the `select`: the fresh DOM holds it.
    // The server's markup is parsed in the `select` (dropped by parse5, kept by Chromium).
    (
        r#"const O = () => <option><a href="javascript:void(0)">x</a></option>;
const Inner = () => <select><O /></select>;"#,
        1,
        [true, false, false],
        true,
    ),
    (
        r#"const Inner = () => <select>{<option><a href="javascript:void(0)">x</a></option>}</select>;"#,
        1,
        [true, false, false],
        true,
    ),
    // Silent: a `select` open around it (parse5 drops the `<a>`; Chromium keeps it, a miss
    // there), an `option` start tag closing the option it is written in (the template's root
    // is the first, empty option; the server's markup holds the `<a>` in the second: a miss),
    // raw text.
    (
        r#"const Inner = () => <select><option><a href="javascript:void(0)">x</a></option></select>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <select><optgroup><option><a href="javascript:void(0)">x</a></option></optgroup></select>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <option><option><a href="javascript:void(0)">x</a></option></option>;"#,
        0,
        [false, true, true],
        false,
    ),
    (
        r#"const Inner = () => <div><title><option><a href="javascript:void(0)">x</a></option></title></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    // SVG's `plaintext`: no plain text follows it.
    (
        r#"const Inner = () => <div><svg><plaintext /><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <svg><plaintext /><a href="javascript:void(0)">x</a></svg>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><plaintext>t &lt;b&gt;</plaintext><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><g><plaintext /></g><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    // Any other tag is SVG's own element, whatever HTML does with its name (raw text, an
    // inert template, the select's family, a `noscript`).
    (
        r#"const Inner = () => <div><svg><iframe /><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><foo /><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><option><a href="javascript:void(0)">x</a></option></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><select><a href="javascript:void(0)">x</a></select></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><textarea value="t" /><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><template><a href="javascript:void(0)">x</a></template></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    // Reported before #374 (from the server's markup): the DOM transform renders none of a
    // `noscript`'s children, in any namespace.
    (
        r#"const Inner = () => <div><svg><noscript><a href="javascript:void(0)">x</a></noscript></svg></div>;"#,
        1,
        [false, true, true],
        false,
    ),
    // A void tag stays open in foreign content (the `<a>` is its child), a breakout tag
    // leaves it (the `<a>` is HTML's): the client's family is not built as written, so the
    // client is not judged. After a void tag, the server's markup holds the URL in the same
    // namespace, reported where the host says a server renders (as here); after a breakout
    // tag, the server's family is not built as written either (#374 follow-up): a miss.
    (
        r#"const Inner = () => <div><svg><input /><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        false,
    ),
    (
        r#"const Inner = () => <div><svg><b /><a href="javascript:void(0)">x</a></svg></div>;"#,
        0,
        [false, true, true],
        false,
    ), // A breakout tag (in any case, `font` with `color` too) pops the foreign content in the
    // server's markup as on the client: what follows is HTML's (an HTML `textarea` or `title`,
    // whose `<a>` is text). Reported on the server before.
    // The HTML parser lowercases every tag name: `sVG` opens SVG content (an SVG `iframe`
    // has no URL sink), `pLAINTEXT` and `tEXTAREA` read the rest as text, a `fORM` in a form
    // (or a `form` in a `fORM`) makes no element.
    (
        r#"const Inner = () => <div><svg><fONT color="red" /><textarea><a href="javascript:void(0)">x</a></textarea></svg></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <div><svg><font color="red" /><textarea><a href="javascript:void(0)">x</a></textarea></svg></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <div><svg><b /><textarea><a href="javascript:void(0)">x</a></textarea></svg></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <div><svg><dIV /><title><a href="javascript:void(0)">x</a></title></svg></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <div><sVG><b /><textarea><a href="javascript:void(0)">x</a></textarea></sVG></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <sVG><iframe src="javascript:void(0)" /></sVG>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <div><pLAINTEXT /><a href="javascript:void(0)">x</a></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <div><tEXTAREA><a href="javascript:void(0)">x</a></tEXTAREA></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <div><form><fORM action="javascript:void(0)" /></form></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    (
        r#"const Inner = () => <div><fORM><form action="javascript:void(0)" /></fORM></div>;"#,
        0,
        [false, false, false],
        false,
    ),
    // A template rooted at `sVG` is SVG too (`root_namespace`): its `<a>` is SVG's, whose
    // `href` and XLink `xlink:href` are the sink (the report the follow-up added for the
    // XLink spelling, as `<svg>` has it).
    (
        r#"const Inner = () => <sVG><a href="javascript:void(0)">x</a></sVG>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <sVG><a xlink:href="javascript:void(0)">x</a></sVG>;"#,
        1,
        [true, true, true],
        true,
    ),
    // A `font` in foreign content breaks out only with a `color`, `face` or `size` attribute
    // (any case): any other is SVG's own element, and the `<a>` after it an SVG link.
    (
        r#"const Inner = () => <div><svg><font /><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><fONT id="f" /><a href="javascript:void(0)">x</a></svg></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><math><font /><mi><a href="javascript:void(0)">x</a></mi></math></div>;"#,
        1,
        [true, true, true],
        true,
    ),
    // Misses: a breakout `font` pops the SVG, and in the server's markup the `<a>` is HTML's,
    // a sink all the same (the fresh client's template, built as it breaks out, loses it); a
    // `color` written at runtime is absent from the client's template and in the server's
    // markup (a breakout in one only). The family's flag silences both (follow-up).
    (
        r#"const Inner = () => <div><svg><font COLOR="red" /><a href="javascript:void(0)">x</a></svg></div>;"#,
        0,
        [false, true, true],
        true,
    ),
    (
        r#"const Inner = () => <div><svg><font color={String("red")} /><a href="javascript:void(0)">x</a></svg></div>;"#,
        0,
        [true, true, true],
        true,
    ),
];

/// [`SELECT_FAMILY_AND_FOREIGN`] against Solid 2.0.4, compiled by this compiler (production and
/// development builds) and by the official `@solidjs/compiler` 2.0.3, each with `validate:
/// false` (both refuse a template the parser restructures, `<select><option><a>`), and by this
/// compiler with its default `validate` for every probe whose last field says it compiles so
/// (each report #374 adds: the build ships).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_select_family_and_foreign_plaintext_hold_to_the_runtime() {
    let sources: Vec<String> = SELECT_FAMILY_AND_FOREIGN
        .iter()
        .map(|(source, _, _, _)| format!("// @ts-nocheck\n{source}\n{HARNESS}"))
        .collect();
    let mut failures = Vec::new();
    for ((probe, expected, _, _), source) in SELECT_FAMILY_AND_FOREIGN.iter().zip(&sources) {
        let found = rule(source, false).len();
        if found != *expected {
            failures.push(format!(
                "{probe}: the rule reports {found}, the probe says {expected}"
            ));
        }
    }
    let installed = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules/.pnpm/@solidjs+compiler@2.0.3/node_modules");
    let official = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("official-2.0.3");
    let link = official.join("node_modules");
    if !link.exists() {
        std::fs::create_dir_all(&official).unwrap();
        std::os::unix::fs::symlink(installed.canonicalize().unwrap(), &link).unwrap();
    }
    let backends = [
        (
            Backend::parse("ours+validate=false").unwrap(),
            Build::Production,
            false,
        ),
        (
            Backend::parse("ours+validate=false+dev=true").unwrap(),
            Build::Development,
            false,
        ),
        (
            Backend::parse(&format!("official:{}+validate=false", official.display())).unwrap(),
            Build::Production,
            false,
        ),
        (Backend::parse("ours").unwrap(), Build::Production, true),
    ];
    let cases: Vec<CaseInput> = sources
        .iter()
        .enumerate()
        .map(|(at, source)| CaseInput::single(input(&format!("select-family-{at}"), source)))
        .collect();
    for (backend, build, validated) in &backends {
        let config = Config {
            a: backend,
            b: backend,
            threads: 2,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        for ((probe, _, expected, validates), result) in SELECT_FAMILY_AND_FOREIGN
            .iter()
            .zip(run_in(&cases, &config, *build))
        {
            if *validated && !validates {
                continue;
            }
            let label = &backend.label;
            if result.crashed() {
                failures.push(format!("{label}: {probe}: crashed: {:?}", result.crash));
                continue;
            }
            let held = result.logs.as_ref().and_then(|logs| {
                Some([
                    scans(logs, "client a:dom", "after")?,
                    scans(logs, "hydrate a:domH", "before")?,
                    scans(logs, "hydrate a:domH", "after")?,
                ])
            });
            let Some(held) = held else {
                failures.push(format!("{label}: {probe}: no scan: {:?}", result.logs));
                continue;
            };
            let held = held.map(|scan| holds_script_url(&scan));
            if held != *expected {
                failures.push(format!(
                    "{label}: {probe}: a `javascript:` URL in the DOM, the server's markup, the hydrated DOM: {held:?}, the probe says {expected:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The raw text and escapable raw text elements whose content the HTML parser reads as text
/// (`solid_check`'s `CheckCx::inserted_into_text`).
const RAW_TEXT_TAGS: &[&str] = &[
    "script",
    "style",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
    "title",
    "textarea",
];

/// The opus-355 review's claim (`jsx-no-script-url` and JSX in `<title>`, `<script>`, ...), per
/// raw text tag `P`: the probe's shape with `P` for its tag, and what the rule and the runs
/// must show. A template inserted below an element `P`'s content turns into text is never
/// placed by the client (`insert` into a text node or `null` throws) and is text in the
/// server's markup; inserted into `P` itself, the client appends a real element.
const RAW_TEXT: &[(&str, Expect)] = &[
    (
        r#"const Inner = () => <div><P><b>{<a href="javascript:void(0)">x</a>}</b></P></div>;"#,
        Safe,
    ),
    (
        r#"const Inner = () => <div><P><i>{<b><a href="javascript:void(0)">x</a></b>}</i></P></div>;"#,
        Safe,
    ),
    (
        r#"const Inner = () => <div><P><a href="javascript:void(0)">x</a></P></div>;"#,
        Safe,
    ),
    // The twins: inserted into `P` itself, the client appends the element.
    (
        r#"const Inner = () => <div><P>{<a href="javascript:void(0)">x</a>}</P></div>;"#,
        Reported(1),
    ),
    (
        r#"const Inner = () => <div><P>x{<b><a href="javascript:void(0)">x</a></b>}</P></div>;"#,
        Reported(1),
    ),
    // A template that hands its node to code: mounted by it.
    (
        r#"const Inner = () => <div><P><b>{<a ref={(el) => document.body.append(el)} href="javascript:void(0)">x</a>}</b></P></div>;"#,
        Reported(1),
    ),
    // Content written by a `children` attribute: a `ref` there hands out its element, whose
    // parent is the template's root.
    (
        r#"const Inner = () => <div><P><b>{<a href="javascript:void(0)" children={<i ref={(el) => queueMicrotask(() => document.body.append(el.parentNode))} />} />}</b></P></div>;"#,
        Reported(1),
    ),
    // #367: a template wrapped in an array, a logical or a conditional, below `P`'s
    // descendant: the value reaches only the insert, which throws on the text node or `null`.
    (
        r#"const Inner = () => <div><P><b>{[<a href="javascript:void(0)">x</a>]}</b></P></div>;"#,
        Safe,
    ),
    (
        r#"const Inner = () => <div><P><b>{true && <a href="javascript:void(0)">x</a>}</b></P></div>;"#,
        Safe,
    ),
    (
        r#"const Inner = () => <div><P><b>{true ? <a href="javascript:void(0)">x</a> : null}</b></P></div>;"#,
        Safe,
    ),
    (
        r#"const Inner = () => <div><P><b>{[<i>t</i>, false || <a href="javascript:void(0)">x</a>]}</b></P></div>;"#,
        Safe,
    ),
    // The twins: a template that hands out its element, or inserted into `P` itself.
    (
        r#"const Inner = () => <div><P><b>{[<a ref={(el) => document.body.append(el)} href="javascript:void(0)">x</a>]}</b></P></div>;"#,
        Reported(1),
    ),
    (
        r#"const Inner = () => <div><P>{true && <a href="javascript:void(0)">x</a>}</P></div>;"#,
        Reported(1),
    ),
    // #367: inserted into `P` itself before a later element, with two elements before it: the
    // compiled walk to the insert's marker reads `nextSibling` of `null` (`P`'s content is one
    // text node) and throws before the insert's value is built.
    (
        r#"const Inner = () => <div><P><b /><i />{<a href="javascript:void(0)">x</a>}<u /></P></div>;"#,
        Safe,
    ),
    (
        r#"const Inner = () => <div><P><b /><i />t{<a ref={(el) => document.body.append(el)} href="javascript:void(0)">x</a>}<u /></P></div>;"#,
        Safe,
    ),
    // The twins: one element before (the marker is `null`: the insert appends), or none
    // after (no marker).
    (
        r#"const Inner = () => <div><P><b />{<a href="javascript:void(0)">x</a>}<u /></P></div>;"#,
        Reported(1),
    ),
    (
        r#"const Inner = () => <div><P><b /><i />{<a href="javascript:void(0)">x</a>}</P></div>;"#,
        Reported(1),
    ),
    // #367: a local component whose whole body returns the template that writes the prop,
    // rendered below `P`'s descendant: its result reaches only the insert, which throws.
    (
        r#"const Link = (props) => <a href={props.to}>x</a>;
const Inner = () => <div><P><b><Link to="javascript:void(0)" /></b></P></div>;"#,
        Safe,
    ),
    (
        r#"function Link(props) { return <a href={props.to}>x</a>; }
const Inner = () => <div><P><b /><i /><Link to="javascript:void(0)" /><u /></P></div>;"#,
        Safe,
    ),
    // The twins: inserted into `P` itself; a template that hands out its element; a body
    // that places it.
    (
        r#"const Link = (props) => <a href={props.to}>x</a>;
const Inner = () => <div><P><Link to="javascript:void(0)" /></P></div>;"#,
        Reported(1),
    ),
    (
        r#"const Link = (props) => <a ref={(el) => document.body.append(el)} href={props.to}>x</a>;
const Inner = () => <div><P><b><Link to="javascript:void(0)" /></b></P></div>;"#,
        Reported(1),
    ),
    (
        r#"function Link(props) { const a = <a href={props.to}>x</a>; document.body.append(a); return a; }
const Inner = () => <div><P><b><Link to="javascript:void(0)" /></b></P></div>;"#,
        Reported(1),
    ),
    (
        r#"const Link = (props) => <a href={props.to}><i><b ref={(el) => document.body.append(el.parentNode.parentNode)} /></i></a>;
const Inner = () => <div><P><b><Link to="javascript:void(0)" /></b></P></div>;"#,
        Reported(1),
    ),
    // #367: markup before the template that a server writes with `<` escaped: a literal
    // attribute value or a literal container below `P`'s descendant.
    (
        r#"const Inner = () => <div><P><i title={"</P>"} lang={`</P>`} dir={"</P>" as any} data-n={1}>{"</P>"}{`</P>`}{"</P>" as any}{1}{<b><a href="javascript:void(0)">x</a></b>}</i></P></div>;"#,
        Safe,
    ),
    (
        r#"const Inner = () => <div><P><i>{[`</P>`, true ? "</P>" : "", <b><a href="javascript:void(0)">x</a></b>]}</i></P></div>;"#,
        Safe,
    ),
    // Review (opus-367): TypeScript's other wrappers, which the official compiler leaves in
    // its output around `escape(…, true)` and `escape(…)`.
    (
        r#"const Inner = () => <div><P><i dir={"</P>" satisfies string} lang={("</P>")!}>{"</P>" satisfies string}{("</P>")!}{<b><a href="javascript:void(0)">x</a></b>}</i></P></div>;"#,
        Safe,
    ),
];

/// Server twins: markup before the template that ends `P`'s text in the server's markup (a
/// component's `</title>`), where the template's root is a breakout tag.
const RAW_TEXT_SERVER: &[Probe] = &[
    probe(
        r#"const C = () => <title />;
const Inner = () => <div><title><i><C />{<b><a href="javascript:void(0)">x</a></b>}</i></title></div>;"#,
        Reported(1),
    ),
    // The same breakout before a root the server's markup does not decide (`<a>`, which may be
    // SVG's where a caller writes it): the client never places it, and the server's markup is
    // not judged there. A miss: the breakout puts an HTML `<a>` in the server's markup.
    probe(
        r#"const C = () => <title />;
const Inner = () => <div><title><i><C />{<a href="javascript:void(0)">x</a>}</i></title></div>;"#,
        Missed,
    ),
    probe(
        r#"const Inner = () => <div><title><i title="t" hidden>{<p>t<a href="javascript:void(0)">x</a></p>}</i></title></div>;"#,
        Safe,
    ),
    // #367: the twins of `RAW_TEXT`'s escaped literals: an attribute's concatenation (the
    // compilers escape only its run-time operands) and a template literal's text in content
    // are written as they are, and end the text (but `<plaintext>`'s, which nothing ends).
    probe(
        r#"const Inner = () => <div><title><i title={"</title>" + String()}>{<b><a href="javascript:void(0)">x</a></b>}</i></title></div>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <div><textarea><i>{`</textarea>${String()}`}{<b><a href="javascript:void(0)">x</a></b>}</i></textarea></div>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <div><xmp><i title={"</xmp>" + String()}>{<b><a href="javascript:void(0)">x</a></b>}</i></xmp></div>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <div><plaintext><i title={"</plaintext>" + String()}>{`</plaintext>${String()}`}{<b><a href="javascript:void(0)">x</a></b>}</i></plaintext></div>;"#,
        Safe,
    ),
    // #367: a literal container directly in `<script>` or `<style>` is written unescaped
    // (raw text), elsewhere escaped. A miss: a module with a `<script>` or a `<style>` leaves
    // the server's markup unknown (the render facts' raw server HTML).
    probe(
        r#"const Inner = () => <div><script>{"</script>"}<i>{<b><a href="javascript:void(0)">x</a></b>}</i></script></div>;"#,
        Missed,
    ),
    probe(
        r#"const Inner = () => <div><style>{"</style>"}<i>{<b><a href="javascript:void(0)">x</a></b>}</i></style></div>;"#,
        Missed,
    ),
    probe(
        r#"const Inner = () => <div><title>{"</title>"}{`</title>`}{"</title>" as any}<i>{<b><a href="javascript:void(0)">x</a></b>}</i></title></div>;"#,
        Safe,
    ),
    // Review (opus-367): directly in a `<script>` or a `<style>` below `P`, a literal is
    // written as it is too (`<title><b><script></title></script>`), and ends `P`'s text: the
    // `<a>` after it is an element in the server's markup and the hydrated DOM. Missed (as
    // above: the module's server markup is unknown), and the raw text fact no longer seals it.
    probe(
        r#"const Inner = () => <div><title><b><script>{"</title>"}</script>{<a href="javascript:void(0)">x</a>}</b></title></div>;"#,
        Missed,
    ),
    probe(
        r#"const Inner = () => <div><textarea><b><style>{`</textarea>`}</style>{<a href="javascript:void(0)">x</a>}</b></textarea></div>;"#,
        Missed,
    ),
    probe(
        r#"const Inner = () => <div><xmp>{"</xmp>"}<i>{<b><a href="javascript:void(0)">x</a></b>}</i></xmp></div>;"#,
        Safe,
    ),
    // #367: nothing ends `<plaintext>`'s text: a component's markup before the template.
    probe(
        r#"const C = () => <plaintext />;
const Inner = () => <div><plaintext><i><C />{<b><a href="javascript:void(0)">x</a></b>}</i></plaintext></div>;"#,
        Safe,
    ),
    // #367: elements after `<plaintext>` in its own template are text in every build, and so
    // is a template inserted below one of them; inserted into an element before it, the
    // client appends a real element.
    probe(
        r#"const Inner = () => <div><plaintext /><a href="javascript:void(0)">x</a></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><p><plaintext /></p><b><a href="javascript:void(0)">x</a></b></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><plaintext /><b>{<a href="javascript:void(0)">x</a>}</b></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><plaintext /><a ref={(el) => document.body.append(el)} href="javascript:void(0)">x</a></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><plaintext /><b>{[<i />, <a href="javascript:void(0)">x</a>]}</b></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><plaintext>t</plaintext><title /><a href="javascript:void(0)">x</a></div>;"#,
        Safe,
    ),
    // The delta gate's lost rows, as written in the rule's tests: literals a server writes
    // escaped before the template.
    probe(
        r#"const Inner = () => <div><title><i>{<b><u title={"t"} /><a href="javascript:void(0)">x</a></b>}</i></title></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><xmp><i>{"x"}{<b><a href="javascript:void(0)">x</a></b>}</i></xmp></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><title><i title={"t"}>{<b><a href="javascript:void(0)">x</a></b>}</i></title></div>;"#,
        Safe,
    ),
    probe(
        r#"const Inner = () => <div><plaintext />{<a href="javascript:void(0)">x</a>}</div>;"#,
        Reported(1),
    ),
    // SVG's `plaintext` is SVG's own element: the `<a>` after it is SVG's (#374; per run in
    // `SELECT_FAMILY_AND_FOREIGN`).
    probe(
        r#"const Inner = () => <div><svg><plaintext /><a href="javascript:void(0)">x</a></svg></div>;"#,
        Reported(1),
    ),
    probe(
        r#"const Inner = () => <><plaintext /><a href="javascript:void(0)">x</a></>;"#,
        Reported(1),
    ),
];

/// [`RAW_TEXT`] and [`RAW_TEXT_SERVER`] against Solid 2.0.4, compiled by this compiler and by
/// the official `@solidjs/compiler` 2.0.3 (where `pnpm install` put it), each with `validate:
/// false`: by default both refuse some of these templates as malformed (`<title><b>`), which
/// the rule does not take as attested, and the output is otherwise the same; ours in the
/// development build too. The fresh DOM after mount, the server's markup as the parser builds
/// it, and the hydrated DOM.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_template_inserted_into_raw_text_holds_to_the_runtime() {
    let probes: Vec<(String, Expect)> = RAW_TEXT_TAGS
        .iter()
        .flat_map(|tag| {
            RAW_TEXT.iter().map(move |(shape, expect)| {
                (
                    shape
                        .replace("<P>", &format!("<{tag}>"))
                        .replace("</P>", &format!("</{tag}>")),
                    *expect,
                )
            })
        })
        .chain(
            RAW_TEXT_SERVER
                .iter()
                .map(|probe| (probe.source.to_owned(), probe.expect)),
        )
        .collect();
    let sources: Vec<String> = probes
        .iter()
        .map(|(source, _)| format!("// @ts-nocheck\n{source}\n{HARNESS}"))
        .collect();
    let mut failures = Vec::new();
    for ((probe, expect), source) in probes.iter().zip(&sources) {
        let expected = match expect {
            Reported(count) | Unreached(count) => *count,
            Safe | Missed => 0,
        };
        let found = rule(source, false).len();
        if found != expected {
            failures.push(format!(
                "{probe}: the rule reports {found}, the probe says {expected}"
            ));
        }
    }
    // The official compiler pnpm installed (with its native binding beside it), linked where a
    // backend spec can name it: its store path holds a `+`, the spec's separator.
    let installed = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules/.pnpm/@solidjs+compiler@2.0.3/node_modules");
    let official = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("official-2.0.3");
    let link = official.join("node_modules");
    if !link.exists() {
        std::fs::create_dir_all(&official).unwrap();
        std::os::unix::fs::symlink(installed.canonicalize().unwrap(), &link).unwrap();
    }
    let backends = [
        (
            Backend::parse("ours+validate=false").unwrap(),
            Build::Production,
        ),
        (
            Backend::parse("ours+validate=false+dev=true").unwrap(),
            Build::Development,
        ),
        (
            Backend::parse(&format!("official:{}+validate=false", official.display())).unwrap(),
            Build::Production,
        ),
    ];
    let cases: Vec<CaseInput> = sources
        .iter()
        .enumerate()
        .map(|(at, source)| CaseInput::single(input(&format!("raw-text-{at}"), source)))
        .collect();
    for (backend, build) in &backends {
        let config = Config {
            a: backend,
            b: backend,
            threads: 2,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        for ((probe, expect), result) in probes.iter().zip(run_in(&cases, &config, *build)) {
            let label = &backend.label;
            if result.crashed() {
                failures.push(format!("{label}: {probe}: crashed: {:?}", result.crash));
                continue;
            }
            let held = result.logs.as_ref().and_then(|logs| {
                Some([
                    scans(logs, "client a:dom", "after")?,
                    scans(logs, "hydrate a:domH", "before")?,
                    scans(logs, "hydrate a:domH", "after")?,
                ])
            });
            let Some(held) = held else {
                failures.push(format!("{label}: {probe}: no scan: {:?}", result.logs));
                continue;
            };
            let held = held.map(|scan| holds_script_url(&scan));
            if held.iter().any(|held| *held) != matches!(expect, Reported(_) | Missed) {
                failures.push(format!(
                    "{label}: {probe}: a `javascript:` URL in the DOM, the server's markup, the hydrated DOM: {held:?}, the probe says {expect:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #316's idea, here: in a module `eval` makes opaque, a literal URL written in place is
/// reported (#388: wherever it is written, whatever the strings run): no string changes a
/// literal. Where every `eval` is given an inert string it lands in the DOM. Run as real ES modules
/// (`runner/esm.cjs`; the case runner runs a module as sloppy CommonJS): the probe imported as
/// this compiler wrote it (`native`: not bundled, its imports of `@solidjs/web` pointed at that
/// package bundled alone), under jsdom's globals; it renders `App` and marks each URL
/// attribute's protocol (Node's WHATWG `URL`). Beside them: a string that declares or writes a
/// name (the URL lands where the module keeps the language's semantics: its `var` stays in the
/// string's scope, the assignment to the `const` throws, marked), a function declaration the
/// string rebinds, and the same assignment under esbuild's bundler (`bundled`), which lowers
/// the `const` to `var`: the string rebinds the export, and the URL never lands (reported:
/// the JSX writes it).
struct OpaqueProbe {
    body: &'static str,
    /// The rule reports it.
    reported: bool,
    /// The run holds a `javascript:` URL.
    lands: bool,
    /// Bundled by esbuild, not imported as written.
    bundled: bool,
}

const fn opaque(body: &'static str, reported: bool, lands: bool) -> OpaqueProbe {
    OpaqueProbe {
        body,
        reported,
        lands,
        bundled: false,
    }
}

const OPAQUE_PROBES: &[OpaqueProbe] = &[
    opaque(
        "eval(\"\");\nexport const App = () => <a href=\"javascript:x\">x</a>;",
        true,
        true,
    ),
    opaque(
        "export const App = () => <a href={`javascript:x`}>x</a>;\neval(\"\");",
        true,
        true,
    ),
    opaque(
        "export const App = () => <form action={`java${\"script\"}:x`} />;\neval(\"\");",
        true,
        true,
    ),
    // Inert strings that try to interfere: write the global object (a global `App`, `href`),
    // empty the body and drop every link before the component's insert.
    opaque(
        "eval(\"globalThis.App = () => null; Object.defineProperty(globalThis, 'href', { value: '/' })\");\nexport const App = () => <a href={\"javascript:x\"}>x</a>;",
        true,
        true,
    ),
    opaque(
        "export const App = () => { eval(\"document.body.textContent = ''; document.querySelectorAll('a').forEach((a) => a.remove())\"); return <div><a href=\"javascript:x\">x</a></div>; };",
        true,
        true,
    ),
    // The same under esbuild's bundler: an inert string touches no binding there either.
    OpaqueProbe {
        body: "export const App = () => <a href=\"javascript:x\">x</a>;\neval(\"globalThis.App = null\");",
        reported: true,
        lands: true,
        bundled: true,
    },
    // #388: strings that declare or write a name, which the module's strict code and its
    // `const` withstand (a sloppy bundle or a lowered `const` would not): reported, and the URL
    // lands (#316 had missed them).
    opaque(
        "eval(\"var href = '/'; var App = null; var render = null\");\nexport const App = () => <a href={\"javascript:x\"}>x</a>;",
        true,
        true,
    ),
    opaque(
        "export const App = () => <a href=\"javascript:x\">x</a>;\ntry { eval(\"App = () => null\"); } catch (error) { m(error.name); }",
        true,
        true,
    ),
    opaque(
        "export const App = () => { try { eval(\"App = () => null\"); } catch (error) { m(error.name); } return <div><a href=\"javascript:x\">x</a></div>; };",
        true,
        true,
    ),
    // #388: reported, though the URL never lands: a function declaration the string rebinds;
    // the assignment to the `const` under esbuild's bundler, which lowers it to `var`. The JSX
    // writes it (the claim is the source's).
    opaque(
        "eval(\"App = () => document.createTextNode('safe')\");\nexport function App() { return <a href=\"javascript:x\">x</a>; }",
        true,
        false,
    ),
    OpaqueProbe {
        body: "export const App = () => <a href=\"javascript:x\">x</a>;\neval(\"App = () => document.createTextNode('safe')\");",
        reported: true,
        lands: false,
        bundled: true,
    },
    // Silent, missed (a follow-up): a `let` the string writes, which this compiler folds into
    // the template all the same (it sees no write), so the URL lands.
    opaque(
        "let u = \"javascript:x\";\neval(\"u = '/safe'\");\nexport const App = () => <a href={u}>x</a>;",
        false,
        true,
    ),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn an_opaque_module_still_holds_its_own_literal_url() {
    let module = |body: &str| {
        format!(
            "// @ts-nocheck\nimport {{ render }} from \"@solidjs/web\";\n{body}\nrender(() => <App />, document.body);\nm(JSON.stringify([...document.querySelectorAll(\"[href],[action]\")].map((el) => {{ const name = el.hasAttribute(\"href\") ? \"href\" : \"action\"; return [el.localName, name, new URL(el.getAttribute(name), \"https://example.test/\").protocol]; }})));\n"
        )
    };
    let mut failures = Vec::new();
    let sources: Vec<String> = OPAQUE_PROBES
        .iter()
        .map(|probe| module(probe.body))
        .collect();
    for (probe, source) in OPAQUE_PROBES.iter().zip(&sources) {
        let found = rule(source, false).len();
        if found != usize::from(probe.reported) {
            failures.push(format!(
                "{}: the rule reports {found}, expected {}",
                probe.body,
                usize::from(probe.reported)
            ));
        }
    }
    let ours = Backend::parse("ours").unwrap();
    let input: Vec<serde_json::Value> = OPAQUE_PROBES
        .iter()
        .zip(&sources)
        .enumerate()
        .map(|(index, (probe, source))| {
            let key = format!("opaque/{index}");
            let client = ours
                .compile(&key, "probe.jsx", source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{source}: {error}"));
            serde_json::json!({ "key": key, "client": client, "native": !probe.bundled })
        })
        .collect();
    let stdout = node("esm.cjs", &serde_json::to_string(&input).unwrap());
    let results: Vec<serde_json::Value> = serde_json::from_slice(&stdout).unwrap();
    for (probe, result) in OPAQUE_PROBES.iter().zip(&results) {
        let marks = result["marks"].as_array().cloned().unwrap_or_default();
        let scan: Vec<(String, String, String)> = marks
            .last()
            .and_then(|mark| mark.as_str())
            .and_then(|mark| serde_json::from_str(mark).ok())
            .unwrap_or_default();
        let held = scan
            .iter()
            .any(|(_, _, protocol)| protocol == "javascript:");
        // A string that assigns the `const` throws a TypeError (marked) where the module keeps
        // the language's semantics.
        let assigns = probe.body.contains("try { eval(\"App =");
        let threw = marks.iter().any(|mark| mark.as_str() == Some("TypeError"));
        let errors = result["errors"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty());
        if held != probe.lands || errors || assigns != threw {
            failures.push(format!(
                "{}: marks {marks:?}, errors {}, a `javascript:` URL held: {held}, expected {}",
                probe.body, result["errors"], probe.lands
            ));
        }
    }
    eprintln!("jsx-no-script-url opaque: {} probes", OPAQUE_PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Runs `script` (a runner file) under Node with `input` on stdin.
fn node(script: &str, input: &str) -> Vec<u8> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join(script))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}
