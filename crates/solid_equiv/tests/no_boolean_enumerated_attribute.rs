//! `solid/no-boolean-enumerated-attribute` against Solid 2.0.4: every shape the rule reports,
//! the ones where the states agree, and the reviews' reproducers (sol-pr22), run by this
//! compiler.
//!
//! Each probe writes its target element with `id="t"`, and the boolean the author meant
//! ([`Probe::meant`]). The element's draggable state is read in two ways:
//!
//! - **The builds, production and development** (`runner/modes.cjs`): the probe compiled for
//!   the DOM and run in jsdom against Solid's browser entries (`client`: `el.draggable`, the
//!   IDL attribute, and the content attribute), compiled hydratable and run there fresh (a
//!   hydratable client renders templates itself too), and compiled for SSR and run in Node
//!   (`renderToString`: the markup's attribute, read back as the HTML parser reads it; the
//!   state is HTML's `draggable` algorithm, which jsdom implements: `"true"`/`"false"`, else
//!   `auto`, draggable for an `img` and an `a` with an `href`).
//! - **Hydration, production** (the harness's own scenarios, `run`): the server's markup
//!   hydrated by the hydratable client, and the fresh client, for the probes whose target is
//!   the root.
//!
//! A probe marked [`Agree::No`] must leave the element in the state the boolean does not name in
//! every run that builds it; a probe marked [`Agree::Yes`] in the state it names. The rule
//! runs on each probe as unchecked JavaScript (`// @ts-nocheck`; TypeScript is the coverage
//! fact's, `solid_check`'s tests) and reports none of them: `draggable` is never reported
//! (owner, 2026-12-10), since whether a drag starts is the page's styles' and layout's. The
//! other attributes' probes ([`PRINTED`], `autocorrect`) are reported as marked.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, Mode, run, runner_dir};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, RenderConfig};

const RULE: &str = "solid/no-boolean-enumerated-attribute";

/// Whether the states agree with the boolean meant, where the element is built.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Agree {
    /// The state is the other one, in every run (the boolean's printed value is no keyword).
    No,
    /// The state is the one meant, in every run (not reported).
    Yes,
    /// Not reported, not asserted (the rule leaves it: another tag, a value it does not know).
    Unasserted,
    /// Not reported though the state is the other one in every run (asserted as [`Agree::No`]):
    /// a press may not start a drag on the element, so the wrong state is not shown to be
    /// observable (review-a B2: no text, so maybe no box; an image whose `src` may not load; a
    /// style or a construct that may keep a press from it in the module).
    Unobservable,
}

struct Probe {
    jsx: &'static str,
    meant: bool,
    agree: Agree,
    /// The target is the root (the harness's hydration scenario reads the root's attributes).
    root: bool,
}

const fn probe(jsx: &'static str, meant: bool, agree: Agree, root: bool) -> Probe {
    Probe {
        jsx,
        meant,
        agree,
        root,
    }
}

const PROBES: &[Probe] = &[
    // Reported (review-a B2: where a press starts a drag on the element: text for `true`, an
    // `<img>` whose `src` loads for `false`, and nothing in the module that may keep a press
    // from it). `Agree::Unobservable` below: the state is still the other one in every run, but
    // the rule is silent, the drag not shown to happen (no text, an image that may not load, a
    // `style`, an `innerHTML`, a `<Dynamic>`, a `setAttribute` in the module).
    probe("<div id=\"t\" draggable>Drag</div>", true, Agree::No, true),
    probe(
        "<div id=\"t\" draggable={true}>Drag</div>",
        true,
        Agree::No,
        true,
    ),
    probe(
        "<img id=\"t\" src=\"/a.png\" draggable={false} />",
        false,
        Agree::No,
        true,
    ),
    probe(
        "<img id=\"t\" src=\"data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7\" draggable={NO} />",
        false,
        Agree::No,
        true,
    ),
    probe(
        "<div id=\"t\" draggable />",
        true,
        Agree::Unobservable,
        true,
    ),
    probe(
        "<div id=\"t\" draggable={true} />",
        true,
        Agree::Unobservable,
        true,
    ),
    probe("<li id=\"t\" draggable={YES}>x</li>", true, Agree::No, true),
    probe(
        "<span id=\"t\" draggable={!0}>x</span>",
        true,
        Agree::No,
        true,
    ),
    // sol-pr22 P1: a comparison the constants fold.
    probe("<p id=\"t\" draggable={1 < 2}>x</p>", true, Agree::No, true),
    probe(
        "<ul><li id=\"t\" draggable>a</li></ul>",
        true,
        Agree::No,
        false,
    ),
    probe(
        "<img id=\"t\" draggable={false} />",
        false,
        Agree::Unobservable,
        true,
    ),
    probe(
        "<img id=\"t\" src=\"a.png\" draggable={NO} />",
        false,
        Agree::Unobservable,
        true,
    ),
    // sol-pr22-r2 B2: CSS may decide the drag, not the attribute the report is about.
    probe(
        "<div id=\"t\" draggable style=\"-webkit-user-drag: element\" />",
        true,
        Agree::Unobservable,
        true,
    ),
    // `draggable` is never reported (owner, 2026-12-10), whatever its style.
    probe(
        "<img id=\"t\" draggable={false} style=\"-webkit-user-drag: none\" />",
        false,
        Agree::Unasserted,
        true,
    ),
    // #85 item 4: a `ref`, a spread or a custom element elsewhere in the module runs code at
    // mount, which the rule does not ask (the tree as the client builds it), and the raw server
    // HTML a spread or a custom element makes (`MARKUP_RAW`) is no reason: reported (unless the
    // module names a construct that may keep a press from the element: `Unobservable`).
    probe(
        "<div><i ref={(el) => { el.title = \"seen\"; }} /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::No,
        false,
    ),
    probe(
        "<div><my-el /><img id=\"t\" draggable={false} /></div>",
        false,
        Agree::Unobservable,
        false,
    ),
    probe(
        "<div><b is=\"my-b\" /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::No,
        false,
    ),
    probe(
        "<div><i innerHTML={globalThis.h ?? \"<u>u</u>\"} /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::Unobservable,
        false,
    ),
    probe(
        "<div><i {...(YES ? { title: \"s\" } : {})} /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::No,
        false,
    ),
    // Raw server HTML elsewhere (`MARKUP_RAW`) may keep the element from being built (here an
    // `innerHTML` that opens a `<b>` the parser closes again), never give it another value.
    probe(
        "<div><i innerHTML={\"<b draggable=\\\"true\\\">\"} /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::Unobservable,
        false,
    ),
    probe(
        "<div><script>{\"x\"}</script><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::No,
        false,
    ),
    // A `<Dynamic>` that renders the same tag with the keyword, beside the element: the state
    // stays the printed one (Solid inserts a component's markup at its marker and reconciles only what it inserted,
    // `Render::inserts_keep_siblings`: the element stays as written). A plain tag's `<Dynamic>`
    // is read by the program scan (review lane-a F3): an empty sibling, which takes no press.
    probe(
        "<div><Dynamic component=\"b\" draggable=\"true\" /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::No,
        false,
    ),
    probe(
        "<div><i ref={(el) => el.parentNode.querySelector(\"b\").setAttribute(\"draggable\", \"true\")} /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    // Still silent: the element's own `ref` or spread may write the attribute; an ancestor's
    // `ref` that runs code, or spread that is not closed, may write its content.
    probe(
        "<div ref={(el) => { el.dataset.seen = \"1\"; }}><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<div><b id=\"t\" ref={(el) => el.setAttribute(\"draggable\", \"true\")} draggable>x</b></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    // A closed spread (keys the module spells, plain attributes: `spreads_closed`) writes
    // neither the attribute nor the content: reported.
    probe(
        "<div {...(YES ? { title: \"s\" } : {})}><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::No,
        false,
    ),
    probe(
        "<div {...(YES ? { innerHTML: \"<b>\" } : {})}><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    // Recall round: in an imported component's JSX children or props (`Dynamic`, which
    // renders them), a lowered `<Show>`'s body and a conditional's branch: the element's own
    // template, cloned as written wherever the component places it.
    probe(
        "<div><Dynamic component=\"section\"><b id=\"t\" draggable>x</b></Dynamic></div>",
        true,
        Agree::Unobservable,
        false,
    ),
    probe(
        "<div><Dynamic component=\"section\" children={<img id=\"t\" draggable={false} />} /></div>",
        false,
        Agree::Unobservable,
        false,
    ),
    probe(
        "<div><Show when={YES}><b id=\"t\" draggable>x</b></Show></div>",
        true,
        Agree::No,
        false,
    ),
    probe(
        "<div>{YES && <b id=\"t\" draggable>x</b>}</div>",
        true,
        Agree::No,
        false,
    ),
    probe(
        "<div><Dynamic component=\"section\"><b id=\"t\" draggable=\"true\">x</b></Dynamic></div>",
        true,
        Agree::Yes,
        false,
    ),
    // The states agree: not reported.
    probe(
        "<div id=\"t\" draggable={false} />",
        false,
        Agree::Yes,
        true,
    ),
    probe("<div id=\"t\" draggable={NO} />", false, Agree::Yes, true),
    probe("<img id=\"t\" draggable />", true, Agree::Yes, true),
    probe("<img id=\"t\" draggable={true} />", true, Agree::Yes, true),
    probe(
        "<div id=\"t\" draggable=\"true\" />",
        true,
        Agree::Yes,
        true,
    ),
    probe(
        "<img id=\"t\" draggable=\"false\" />",
        false,
        Agree::Yes,
        true,
    ),
    // sol-pr22 P2: an anchor's `href` in another case decides `auto` (draggable).
    probe(
        "<a HREF=\"/\" id=\"t\" draggable>Open</a>",
        true,
        Agree::Yes,
        true,
    ),
    probe(
        "<a href=\"/\" id=\"t\" draggable>Open</a>",
        true,
        Agree::Yes,
        true,
    ),
    // Left alone.
    probe(
        "<embed id=\"t\" draggable />",
        true,
        Agree::Unasserted,
        true,
    ),
    probe(
        "<button id=\"t\" draggable />",
        true,
        Agree::Unasserted,
        true,
    ),
    // sol-pr22 P1: a condition that is never true.
    probe(
        "<div id=\"t\" draggable={isServer && !isServer ? true : \"true\"} />",
        true,
        Agree::Yes,
        true,
    ),
    // sol-pr22 P2: an element the output never builds.
    probe(
        "<textarea value=\"ok\"><div id=\"t\" draggable /></textarea>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<select><option><b id=\"t\" draggable /></option></select>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<div innerHTML={\"<i></i>\"}><b id=\"t\" draggable /></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<noscript><b id=\"t\" draggable /></noscript>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<svg><g id=\"t\" draggable /></svg>",
        true,
        Agree::Unasserted,
        false,
    ), // The same in any case: the HTML parser lowercases tag names (#374 follow-up; a raw text
    // element's in any case is refused by the compilers' validation: `solid_check`'s tests).
    probe(
        "<div><sELECT><div id=\"t\" draggable /></sELECT></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<div><select><oPTION><div id=\"t\" draggable /></oPTION></select></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<div><nOSCRIPT><div id=\"t\" draggable /></nOSCRIPT></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<div><tEMPLATE><div id=\"t\" draggable /></tEMPLATE></div>",
        true,
        Agree::Unasserted,
        false,
    ),
];

const HEADER: &str = "// @ts-nocheck\nimport { Dynamic, isServer, renderToString } from \"@solidjs/web\";\nimport { Show } from \"solid-js\";\nconst YES = true;\nconst NO = false;\n";

/// The probe as the builds run it: `App`, then each build's reading (`m`).
fn module(probe: &Probe) -> String {
    format!(
        "{HEADER}declare function m(name: string): void;\nexport const App = () => {};\nif (isServer) m(\"html \" + renderToString(App));\nelse {{\n  const root: any = App();\n  const el = root.id === \"t\" ? root : root.querySelector(\"#t\");\n  m(el ? \"dom \" + JSON.stringify([el.getAttribute(\"draggable\"), el.draggable]) : \"dom absent\");\n}}\n",
        probe.jsx
    )
}

/// The probe as its author writes it, for the rule's verdict: `App` with only the imports its
/// JSX uses (the builds' header imports `Dynamic` and `isServer` for every probe, names the
/// root's program scan reads as a style construct and a per-build branch).
fn rule_source(jsx: &str) -> String {
    let mut web: Vec<&str> = Vec::new();
    if jsx.contains("Dynamic") {
        web.push("Dynamic");
    }
    if jsx.contains("isServer") {
        web.push("isServer");
    }
    let mut source = String::from("// @ts-nocheck\n");
    if !web.is_empty() {
        source += &format!("import {{ {} }} from \"@solidjs/web\";\n", web.join(", "));
    }
    if jsx.contains("<Show") {
        source += "import { Show } from \"solid-js\";\n";
    }
    source += &format!("const YES = true;\nconst NO = false;\nexport const App = () => {jsx};\n");
    source
}

/// The probe as the harness renders it (its `App`).
fn component(probe: &Probe) -> String {
    format!("{HEADER}export const App = () => {};\n", probe.jsx)
}

/// HTML's `draggable` (the IDL attribute) of a `tag` whose attribute is `value` (`None`:
/// absent); `href`: it has one.
fn draggable(tag: &str, value: Option<&str>, href: bool) -> bool {
    match value.map(str::to_ascii_lowercase).as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => tag.eq_ignore_ascii_case("img") || (tag.eq_ignore_ascii_case("a") && href),
    }
}

/// The start tag holding `id="t"` in `html` (a serialization), parsed as its tag, its
/// `draggable` value (`Some("")` bare) and whether it has an `href`.
fn target(html: &str) -> Option<(String, Option<String>, bool)> {
    let at = html.find("id=\"t\"")?;
    let start = html[..at].rfind('<')?;
    let end = at + html[at..].find('>')?;
    let text = &html[start + 1..end];
    let mut parts = text.split_whitespace();
    let tag = parts.next()?.to_owned();
    let mut value = None;
    let mut href = false;
    // The attributes here are simple: `name`, `name=""`, `name="v"` with no space in `v`.
    for part in text[tag.len()..].split_whitespace() {
        let part = part.trim_end_matches('/');
        let (name, text) = match part.split_once('=') {
            Some((name, text)) => (name, text.trim_matches('"')),
            None => (part, ""),
        };
        if name.eq_ignore_ascii_case("draggable") && value.is_none() {
            value = Some(text.to_owned());
        }
        href |= name.eq_ignore_ascii_case("href");
    }
    Some((tag, value, href))
}

/// Whether the rule reports `source` under a host whose `hydratable` is that.
fn reported(source: &str, hydratable: Known<bool>) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        hydratable,
        ..RenderConfig::UNKNOWN
    };
    // A root read whose program is this module alone and a page holding `<div id="root">`.
    let mut program = solid_semantic::program::ProgramScan::bare("/app");
    program.page_ids = vec!["root".into()];
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            program: Some(&program),
            module_path: Some("/app/src/probe.tsx"),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
        &solid_check::Shared::default(),
    );
    // Unchecked (`// @ts-nocheck`): nothing is asked; an unknown answer reports nothing.
    let pending = checked.pending.iter().filter(|case| {
        !case
            .resolve(|_| solid_check::types::Answer::Unknown)
            .is_empty()
    });
    !checked.diagnostics.is_empty() || pending.count() > 0
}

const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

/// Each probe's readings per environment: every mark of the client, hydratable and server
/// builds, and the errors.
fn builds() -> Vec<Vec<String>> {
    builds_of(PROBES.iter().map(module).collect(), "draggable")
}

/// [`builds`] of `sources`, keyed `{name}/{index}`.
fn builds_of(sources: Vec<String>, name: &str) -> Vec<Vec<String>> {
    let mut input = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        for (env, side) in ENVIRONMENTS {
            let backend = Backend::parse(side).unwrap();
            let key = format!("{name}/{index}");
            let compile = |mode: Mode| match backend.compile(&key, "probe.tsx", source, mode) {
                Ok(code) => code,
                Err(error) => format!("throw new Error({:?});", format!("compile: {error}")),
            };
            input.push(serde_json::json!({
                "key": key,
                "env": env,
                "client": compile(Mode::Dom),
                "hydrate": compile(Mode::DomHydratable),
                "server": compile(Mode::Ssr),
            }));
        }
    }
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("modes.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(&input).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    results
        .iter()
        .map(|result| {
            let mut lines = Vec::new();
            for field in ["client", "hydrate", "server", "errors"] {
                for mark in result[field].as_array().unwrap() {
                    lines.push(format!(
                        "{} {field}: {}",
                        result["env"].as_str().unwrap(),
                        mark.as_str().unwrap()
                    ));
                }
            }
            lines
        })
        .collect()
}

/// The state one reading leaves (`None`: the element is not built), or a failure.
fn state(line: &str) -> Result<Option<bool>, String> {
    let (_, reading) = line.split_once(": ").ok_or(line)?;
    if line.contains(" errors: ") {
        return Err(line.to_owned());
    }
    if let Some(html) = reading.strip_prefix("html ") {
        return Ok(target(html).map(|(tag, value, href)| draggable(&tag, value.as_deref(), href)));
    }
    if reading == "dom absent" {
        return Ok(None);
    }
    let json = reading.strip_prefix("dom ").ok_or(line)?;
    // `null`: no `draggable` IDL attribute (an SVG element), no state.
    let (_, idl): (Option<String>, Option<bool>) =
        serde_json::from_str(json).map_err(|_| line.to_owned())?;
    Ok(idl)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn draggable_states_agree_with_the_rule() {
    let readings = builds();
    let mut failures = Vec::new();
    let mut checked = 0usize;
    for (index, probe) in PROBES.iter().enumerate() {
        // `draggable` is never reported (owner, 2026-12-10): whether a drag starts is the
        // page's styles' and layout's. The states below are still Solid's.
        let reports = reported(&rule_source(probe.jsx), Known::Known(false));
        if reports {
            failures.push(format!("{}: reported", probe.jsx));
        }
        let reported_probe = probe.agree == Agree::No;
        let lines = readings[2 * index..2 * index + 2].concat();
        for line in &lines {
            match state(line) {
                Err(line) => failures.push(format!("{}: {line}", probe.jsx)),
                Ok(None) => {}
                Ok(Some(state)) => {
                    checked += 1;
                    let wrong = match probe.agree {
                        Agree::No | Agree::Unobservable => state == probe.meant,
                        Agree::Yes => state != probe.meant,
                        Agree::Unasserted => false,
                    };
                    if wrong {
                        failures.push(format!("{}: {line}", probe.jsx));
                    }
                }
            }
        }
        // A reported element is built in every build and environment.
        if reported_probe
            && lines
                .iter()
                .filter(|line| matches!(state(line), Ok(Some(_))))
                .count()
                != 6
        {
            failures.push(format!("{}: not built everywhere: {lines:?}", probe.jsx));
        }
    }
    eprintln!("draggable: {checked} readings checked");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn hydration_keeps_the_server_s_state() {
    let ours = Backend::parse("ours").unwrap();
    let probes: Vec<&Probe> = PROBES.iter().filter(|probe| probe.root).collect();
    let cases: Vec<CaseInput> = probes
        .iter()
        .enumerate()
        .map(|(index, probe)| {
            CaseInput::single(Input {
                path: format!("draggable/{index}.tsx").into(),
                filename: format!("draggable-{index}.tsx"),
                source: component(probe),
                kind: InputKind::Jsx,
            })
        })
        .collect();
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
    let results = run(&cases, &config);
    let mut failures = Vec::new();
    let mut checked = 0usize;
    // sol-pr22-r2 B1: a hydrating client adopts the element the server printed, which another
    // branch may have printed with the keyword: where the project may hydrate the rule is
    // silent on the review's reproducers (a condition between the function and the element).
    // Where the element's JSX runs whenever its function does in both builds (`Run::Runs`: a
    // root probe, the component's own JSX), the server prints this element, so the rule
    // reports what it reports with no hydration, and the hydrated readings below hold it; a
    // component between them (`Dynamic`, `Show`) keeps it silent. Hydration adds no report.
    let reproducers = [
        "// @ts-nocheck\nexport const App = props => props.hydrating\n  ? <div id=\"t\" draggable>Drag target</div>\n  : <div id=\"t\" draggable=\"true\">Drag target</div>;\n".to_owned(),
        "// @ts-nocheck\nexport const App = props => props.hydrating\n  ? <img draggable={false} />\n  : <img draggable=\"false\" />;\n".to_owned(),
    ];
    for source in &reproducers {
        for hydratable in [Known::Known(true), Known::Unknown] {
            if reported(source, hydratable.clone()) {
                failures.push(format!(
                    "reported where it may hydrate ({hydratable:?}): {source}"
                ));
            }
        }
    }
    for probe in PROBES {
        let source = rule_source(probe.jsx);
        let alone = reported(&source, Known::Known(false));
        for hydratable in [Known::Known(true), Known::Unknown] {
            let hydrating = reported(&source, hydratable.clone());
            if hydrating || alone {
                failures.push(format!(
                    "hydration ({hydratable:?}): reported {hydrating}, {alone} alone: {source}"
                ));
            }
        }
    }
    for (probe, result) in probes.iter().zip(&results) {
        assert!(!result.crashed(), "{}: {:?}", probe.jsx, result.crash);
        let logs = result.logs.as_ref().expect("the logs");
        for (run, entry) in [
            ("client a:dom", "dom settled: "),
            ("hydrate a:domH", "dom hydrated: "),
            ("server a:ssr #", "html "),
        ] {
            let tree = logs.as_object().and_then(|logs| {
                logs.iter()
                    .find(|(name, _)| name.starts_with(run))?
                    .1
                    .as_array()?
                    .iter()
                    .filter_map(|line| line.as_str())
                    .find_map(|line| line.strip_prefix(entry))
            });
            let Some(tree) = tree else {
                failures.push(format!("{}: no {run}", probe.jsx));
                continue;
            };
            let Some((tag, value, href)) = target(&tree.replace("\\\"", "\"")) else {
                failures.push(format!("{}: no target in {run}: {tree}", probe.jsx));
                continue;
            };
            let state = draggable(&tag, value.as_deref(), href);
            checked += 1;
            let wrong = match probe.agree {
                Agree::No | Agree::Unobservable => state == probe.meant,
                Agree::Yes => state != probe.meant,
                Agree::Unasserted => false,
            };
            if wrong {
                failures.push(format!("{} {run}: {tree}", probe.jsx));
            }
        }
    }
    eprintln!("draggable hydration: {checked} readings checked");
    assert!(failures.is_empty(), "{failures:#?}");
}

/// #85 item 1: `autocorrect={false}` (reported where no form owner decides it) against Solid
/// 2.0.4: every build removes the attribute (the client's content attribute, the server's
/// markup), whose used state is then On for an element that inherits nothing (HTML, "used
/// autocorrection state"; jsdom has no `autocorrect` IDL attribute to read it back), and `true`
/// prints `""`, its empty value default, On. The rule reports exactly the probes marked so.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn autocorrect_prints_what_the_rule_says() {
    // (JSX, the attribute's printed value, reported).
    let probes: [(&str, Option<&str>, bool); 6] = [
        (
            "<div id=\"t\" contenteditable autocorrect={false}>x</div>",
            None,
            true,
        ),
        (
            "<div><Dynamic component=\"section\"><p id=\"t\" autocorrect={NO}>x</p></Dynamic></div>",
            None,
            true,
        ),
        ("<div id=\"t\" autocorrect={true}>x</div>", Some(""), false),
        (
            "<div id=\"t\" autocorrect=\"off\">x</div>",
            Some("off"),
            false,
        ),
        (
            "<div><input id=\"t\" autocorrect={false} /></div>",
            None,
            false,
        ),
        (
            "<div><textarea id=\"t\" autocorrect={false} /></div>",
            None,
            false,
        ),
    ];
    let module = |jsx: &str| {
        format!(
            "{HEADER}declare function m(name: string): void;\nexport const App = () => {jsx};\nif (isServer) m(\"html \" + renderToString(App));\nelse {{\n  const root: any = App();\n  const el = root.id === \"t\" ? root : root.querySelector(\"#t\");\n  m(el ? \"dom \" + JSON.stringify([el.getAttribute(\"autocorrect\")]) : \"dom absent\");\n}}\n"
        )
    };
    let readings = builds_of(
        probes.iter().map(|(jsx, ..)| module(jsx)).collect(),
        "autocorrect",
    );
    let mut failures = Vec::new();
    for (index, (jsx, printed, reports)) in probes.iter().enumerate() {
        // The rule's verdict on the probe as written: the builds' module reads the element
        // back by a query, code that may reach any element (the program scan's `Outside` writers,
        // review 5 B4), which the probe's program does not hold.
        let written = format!("{HEADER}export const App = () => {jsx};\n");
        if reported(&written, Known::Known(false)) != *reports {
            failures.push(format!("{jsx}: reported {}", !reports));
        }
        let lines = readings[2 * index..2 * index + 2].concat();
        let mut seen = 0;
        for line in &lines {
            let Some((_, reading)) = line.split_once(": ") else {
                failures.push(format!("{jsx}: {line}"));
                continue;
            };
            if line.contains(" errors: ") {
                failures.push(format!("{jsx}: {line}"));
                continue;
            }
            let value: Option<String> = if let Some(html) = reading.strip_prefix("html ") {
                let Some(at) = html.find("id=\"t\"") else {
                    failures.push(format!("{jsx}: no target: {line}"));
                    continue;
                };
                let start = html[..at].rfind('<').unwrap();
                let end = at + html[at..].find('>').unwrap();
                html[start + 1..end]
                    .split_whitespace()
                    .skip(1)
                    .find_map(|part| {
                        let part = part.trim_end_matches('/');
                        match part.split_once('=') {
                            Some(("autocorrect", text)) => Some(text.trim_matches('"').to_owned()),
                            None if part == "autocorrect" => Some(String::new()),
                            _ => None,
                        }
                    })
            } else if let Some(json) = reading.strip_prefix("dom ") {
                let [value]: [Option<String>; 1] = serde_json::from_str(json).unwrap();
                value
            } else {
                failures.push(format!("{jsx}: {line}"));
                continue;
            };
            seen += 1;
            if value.as_deref() != *printed {
                failures.push(format!("{jsx}: {line}"));
            }
        }
        if seen != 6 {
            failures.push(format!("{jsx}: not built everywhere: {lines:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The attributes beyond `draggable` (lane A of the eslint-plugin-solid evaluation: the ARIA
/// states, `spellcheck` on a text field, a boolean of unknown value): what Solid 2.0.4 prints
/// for the boolean, read as the content attribute in the client build (`getAttribute`) and in
/// the server's markup, in production and development, and whether the rule reports it. The
/// state each printed value leaves is HTML's and WAI-ARIA's (the rule's documentation): here
/// the printed value itself, `None` for no attribute.
struct Printed {
    jsx: &'static str,
    name: &'static str,
    printed: Option<&'static str>,
    reported: bool,
}

const fn printed(
    jsx: &'static str,
    name: &'static str,
    printed: Option<&'static str>,
    reported: bool,
) -> Printed {
    Printed {
        jsx,
        name,
        printed,
        reported,
    }
}

const PRINTED: &[Printed] = &[
    printed(
        "<button id=\"t\" aria-expanded={false} />",
        "aria-expanded",
        None,
        true,
    ),
    printed(
        "<div id=\"t\" aria-hidden={true} />",
        "aria-hidden",
        Some(""),
        true,
    ),
    printed(
        "<button id=\"t\" aria-pressed={count() > 0} />",
        "aria-pressed",
        None,
        true,
    ),
    printed(
        "<button id=\"t\" aria-pressed={count() < 1} />",
        "aria-pressed",
        Some(""),
        true,
    ),
    printed(
        "<li id=\"t\" role=\"option\" aria-selected={count() === 1}>x</li>",
        "aria-selected",
        None,
        true,
    ),
    printed(
        "<div id=\"t\" draggable={!count()}>x</div>",
        "draggable",
        Some(""),
        false,
    ),
    printed(
        "<textarea id=\"t\" spellcheck={false} />",
        "spellcheck",
        None,
        true,
    ),
    printed(
        "<input id=\"t\" spellcheck={false} />",
        "spellcheck",
        None,
        true,
    ),
    printed(
        "<input id=\"t\" type=\"search\" spellcheck={false} />",
        "spellcheck",
        None,
        true,
    ),
    // Silent: a role that does not support the state, a keyword, an ancestor's `spellcheck`.
    printed(
        "<span id=\"t\" aria-expanded={false} />",
        "aria-expanded",
        None,
        false,
    ),
    printed(
        "<input id=\"t\" spellcheck=\"false\" />",
        "spellcheck",
        Some("false"),
        false,
    ),
    printed(
        "<div spellcheck=\"false\"><input id=\"t\" spellcheck={false} /></div>",
        "spellcheck",
        None,
        false,
    ),
    printed(
        "<div id=\"t\" aria-hidden={false} />",
        "aria-hidden",
        None,
        false,
    ),
];

const PRINTED_HEADER: &str = "// @ts-nocheck\nimport { isServer, renderToString } from \"@solidjs/web\";\nimport { createSignal } from \"solid-js\";\nconst [count] = createSignal(0);\n";

fn printed_module(probe: &Printed) -> String {
    format!(
        "{PRINTED_HEADER}declare function m(name: string): void;\nexport const App = () => {};\nif (isServer) m(\"html \" + renderToString(App));\nelse {{\n  const root: any = App();\n  const el = root.id === \"t\" ? root : root.querySelector(\"#t\");\n  m(el ? \"dom \" + JSON.stringify(el.getAttribute({:?})) : \"dom absent\");\n}}\n",
        probe.jsx, probe.name
    )
}

/// The `name` attribute of the start tag holding `id="t"` in `html`: `None` absent.
fn attribute_of(html: &str, name: &str) -> Option<Option<String>> {
    let at = html.find("id=\"t\"")?;
    let start = html[..at].rfind('<')?;
    let end = at + html[at..].find('>')?;
    let text = &html[start + 1..end];
    let tag = text.split_whitespace().next()?;
    let mut value = None;
    for part in text[tag.len()..].split_whitespace() {
        let part = part.trim_end_matches('/');
        let (key, text) = match part.split_once('=') {
            Some((key, text)) => (key, text.trim_matches('"')),
            None => (part, ""),
        };
        if key.eq_ignore_ascii_case(name) && value.is_none() {
            value = Some(text.to_owned());
        }
    }
    Some(value)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn aria_states_and_spellcheck_print_no_keyword() {
    let readings = builds_of(PRINTED.iter().map(printed_module).collect(), "printed");
    let mut failures = Vec::new();
    for (index, probe) in PRINTED.iter().enumerate() {
        // The rule's verdict on the probe as written (the builds' module reads the attribute
        // by name, a `draggable` the root's scan cannot settle).
        // Mounted by the module into the page's `#root`: every element around it is known
        // (review 4 B2).
        let source = format!(
            "// @ts-nocheck\nimport {{ createSignal }} from \"solid-js\";\nimport {{ render }} from \"@solidjs/web\";\nconst [count] = createSignal(0);\nconst App = () => {};\nrender(() => <App />, document.getElementById(\"root\"));\n",
            probe.jsx
        );
        let reports = reported(&source, Known::Known(false));
        if reports != probe.reported {
            failures.push(format!("{}: reported {reports}", probe.jsx));
        }
        let expected = probe.printed.map(str::to_owned);
        let lines = readings[2 * index..2 * index + 2].concat();
        let mut read = 0;
        for line in &lines {
            let Some((_, reading)) = line.split_once(": ") else {
                failures.push(line.clone());
                continue;
            };
            if line.contains(" errors: ") {
                failures.push(format!("{}: {line}", probe.jsx));
                continue;
            }
            let value = if let Some(html) = reading.strip_prefix("html ") {
                match attribute_of(html, probe.name) {
                    Some(value) => value,
                    None => {
                        failures.push(format!("{}: no target in {line}", probe.jsx));
                        continue;
                    }
                }
            } else if let Some(json) = reading.strip_prefix("dom ") {
                match serde_json::from_str::<Option<String>>(json) {
                    Ok(value) => value,
                    Err(_) => {
                        failures.push(format!("{}: {line}", probe.jsx));
                        continue;
                    }
                }
            } else {
                failures.push(format!("{}: {line}", probe.jsx));
                continue;
            };
            read += 1;
            if value != expected {
                failures.push(format!("{}: {line}, expected {expected:?}", probe.jsx));
            }
        }
        // Each environment's client, hydratable client and server.
        if read < 6 {
            failures.push(format!("{}: {read} readings: {lines:?}", probe.jsx));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Review (lane a): a spread whose values are all primitives may still run user code when the
/// spread is evaluated: a conditional's test (a call, a prop's getter), a comma's operands,
/// `void f()`, an assignment through a setter. That code may queue a write of the attribute,
/// which leaves the element in the state the boolean names: the spread is not closed
/// (`CheckCx::spreads_closed` needs proof that evaluating it runs no user code), and the rule
/// is silent. Each probe's writer queues `setAttribute("draggable", "true")` on the target;
/// the DOM builds, read one task later, show the meant state.
const LATE_WRITERS: &[&str] = &[
    "{...(later() ? { title: \"s\" } : {})}",
    "{...(later() && { title: \"s\" })}",
    "{...{ title: (later(), \"s\") }}",
    "{...{ title: void later() }}",
    "{...{ title: (sink.v = \"s\") }}",
    "{...(sink.flag ? { title: \"s\" } : {})}",
    "{...made()}",
];

/// A late writer's module: `later()` (and the `sink` object's setter and getter) queue the
/// write; the client builds read the target once the queued work has run.
fn late_module(spread: &str, footer: bool) -> String {
    let mut source = String::from(if footer { HEADER } else { "// @ts-nocheck\n" });
    // The writer's names are built (as a module the program scan does not read holds them: a
    // package's): the module's text names `draggable` and no DOM method, so the rule's picture
    // of the module is the one it has for a writer it cannot see.
    source += "let root;\nconst NAME = \"drag\" + \"gable\", FIND = \"query\" + \"Selector\", SET = \"set\" + \"Attribute\";\nfunction later() {\n  queueMicrotask(() => root?.[FIND]?.(\"#t\")?.[SET](NAME, \"true\"));\n  return true;\n}\nconst sink = { set v(x) { later(); }, get flag() { return later(); } };\nconst made = () => (later() ? { title: \"s\" } : {});\n";
    if !footer {
        source += "const YES = true;\n";
    }
    source +=
        &format!("export const App = () => <div {spread}><b id=\"t\" draggable>x</b></div>;\n");
    if footer {
        source += "declare function m(name: string): void;\nif (isServer) m(\"html \" + renderToString(App));\nelse {\n  root = App();\n  globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => {\n    const el = root.querySelector(\"#t\");\n    m(el ? \"dom \" + JSON.stringify([el.getAttribute(\"draggable\"), el.draggable]) : \"dom absent\");\n  });\n}\n";
    }
    source
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_spread_that_runs_user_code_is_not_closed() {
    let readings = builds_of(
        LATE_WRITERS
            .iter()
            .map(|spread| late_module(spread, true))
            .collect(),
        "late",
    );
    let mut failures = Vec::new();
    for (index, spread) in LATE_WRITERS.iter().enumerate() {
        if reported(&late_module(spread, false), Known::Known(false)) {
            failures.push(format!("{spread}: reported"));
        }
        // The DOM builds (fresh client and hydratable client, both environments) end in the
        // state `draggable` names: a report would be a false positive.
        let mut dom = 0;
        for line in readings[2 * index..2 * index + 2].concat() {
            if line.contains(" server: ") {
                continue;
            }
            match state(&line) {
                Ok(Some(true)) => dom += 1,
                other => failures.push(format!("{spread}: {line}: {other:?}")),
            }
        }
        if dom != 4 {
            failures.push(format!("{spread}: {dom} DOM readings"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
