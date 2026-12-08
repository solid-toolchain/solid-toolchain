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
//! A probe the rule reports must leave the element in the state the boolean does not name in
//! every run that builds it; a probe marked [`Agree::Yes`] in the state it names. The rule
//! runs on each probe as unchecked JavaScript (`// @ts-nocheck`; TypeScript is the coverage
//! fact's, `solid_check`'s tests) and must report exactly the probes marked so.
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
    /// The rule reports it: the state is the other one, in every run.
    No,
    /// The state is the one meant, in every run (not reported).
    Yes,
    /// Not reported, not asserted (the rule leaves it: another tag, a value it does not know).
    Unasserted,
    /// Reported: Solid prints the boolean's text (the server's markup is in the other state),
    /// and user code elsewhere in the module writes the attribute at mount (a sibling's `ref`),
    /// which the client's readings show (#85 item 4: code at mount is not asked).
    WrittenAtMount,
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
    // Reported.
    probe("<div id=\"t\" draggable />", true, Agree::No, true),
    probe("<div id=\"t\" draggable={true} />", true, Agree::No, true),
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
    probe("<img id=\"t\" draggable={false} />", false, Agree::No, true),
    probe(
        "<img id=\"t\" src=\"a.png\" draggable={NO} />",
        false,
        Agree::No,
        true,
    ),
    // sol-pr22-r2 B2: CSS may decide the drag, not the attribute the report is about.
    probe(
        "<div id=\"t\" draggable style=\"-webkit-user-drag: element\" />",
        true,
        Agree::No,
        true,
    ),
    probe(
        "<img id=\"t\" draggable={false} style=\"-webkit-user-drag: none\" />",
        false,
        Agree::No,
        true,
    ),
    // #85 item 4: a `ref`, a spread or a custom element elsewhere in the module runs code at
    // mount, which the rule does not ask (the tree as the client builds it), and the raw server
    // HTML a spread or a custom element makes (`MARKUP_RAW`) is no reason: reported.
    probe(
        "<div><i ref={(el) => { el.title = \"seen\"; }} /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::No,
        false,
    ),
    probe(
        "<div><my-el /><img id=\"t\" draggable={false} /></div>",
        false,
        Agree::No,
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
        Agree::No,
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
        Agree::No,
        false,
    ),
    probe(
        "<div><script>{\"x\"}</script><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::No,
        false,
    ),
    // A `<Dynamic>` that renders the same tag with the keyword, beside the element: silent (a
    // component's markup among the children is not proven to leave the element as written).
    probe(
        "<div><Dynamic component=\"b\" draggable=\"true\" /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::Unasserted,
        false,
    ),
    probe(
        "<div><i ref={(el) => el.parentNode.querySelector(\"b\").setAttribute(\"draggable\", \"true\")} /><b id=\"t\" draggable>x</b></div>",
        true,
        Agree::WrittenAtMount,
        false,
    ),
    // Still silent: the element's own `ref` or spread may write the attribute; an ancestor's
    // `ref` or spread may write its content.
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
    probe(
        "<div {...(YES ? { title: \"s\" } : {})}><b id=\"t\" draggable>x</b></div>",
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
        Agree::No,
        false,
    ),
    probe(
        "<div><Dynamic component=\"section\" children={<img id=\"t\" draggable={false} />} /></div>",
        false,
        Agree::No,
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
    let options = AnalysisOptions {
        host: Host {
            render: &render,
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
        let reports = reported(&module(probe), Known::Known(false));
        let reported_probe = matches!(probe.agree, Agree::No | Agree::WrittenAtMount);
        if reports != reported_probe {
            failures.push(format!("{}: reported {reports}", probe.jsx));
        }
        let lines = readings[2 * index..2 * index + 2].concat();
        for line in &lines {
            match state(line) {
                Err(line) => failures.push(format!("{}: {line}", probe.jsx)),
                Ok(None) => {}
                Ok(Some(state)) => {
                    checked += 1;
                    let wrong = match probe.agree {
                        Agree::No => state == probe.meant,
                        Agree::Yes => state != probe.meant,
                        Agree::Unasserted => false,
                        // The server prints the boolean's text; the clients read what the
                        // `ref` wrote over it.
                        Agree::WrittenAtMount if line.contains(" server: ") => state == probe.meant,
                        Agree::WrittenAtMount => state != probe.meant,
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
    // branch may have printed with the keyword: the rule is silent where the project may
    // hydrate (the probes, and the review's reproducers).
    let reproducers = [
        "// @ts-nocheck\nexport const App = props => props.hydrating\n  ? <div id=\"t\" draggable>Drag target</div>\n  : <div id=\"t\" draggable=\"true\">Drag target</div>;\n".to_owned(),
        "// @ts-nocheck\nexport const App = props => props.hydrating\n  ? <img draggable={false} />\n  : <img draggable=\"false\" />;\n".to_owned(),
    ];
    for source in PROBES.iter().map(component).chain(reproducers) {
        for hydratable in [Known::Known(true), Known::Unknown] {
            if reported(&source, hydratable.clone()) {
                failures.push(format!(
                    "reported where it may hydrate ({hydratable:?}): {source}"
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
                Agree::No => state == probe.meant,
                Agree::Yes => state != probe.meant,
                Agree::Unasserted => false,
                // The server's markup holds the boolean's text; a client the `ref`'s write.
                Agree::WrittenAtMount if run.starts_with("server") => state == probe.meant,
                Agree::WrittenAtMount => state != probe.meant,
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
        if reported(&module(jsx), Known::Known(false)) != *reports {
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

// #376: the actual SSR-to-client boundary, including a read before the client App runs.
// "Claimed" uses Solid's completed WeakSet. Merely finding the original node still attached
// would also pass if hydration skipped the subtree entirely.
const HYDRATION_OBSERVER: &str = r#"
import { DEV, Errored, For, Hydration, Loading, Match, NoHydration, Show, Switch, createMemo, createSignal, lazy } from "solid-js";
import { Dynamic, isServer } from "@solidjs/web";
import { log } from "solid-equiv";

const observeClick = label => e => log("click " + JSON.stringify([
  label, e.currentTarget.dataset.probe, e.currentTarget.getAttribute("draggable")
]));
const targets = () => [...document.querySelectorAll("[data-probe]")];
const read = nodes => nodes.map(el => {
  const autocorrect = el.hasAttribute("contenteditable");
  const text = el.getAttribute(autocorrect ? "autocorrect" : "draggable");
  // jsdom implements draggable's IDL getter. For the standalone contenteditable div,
  // the used autocorrection state is On unless the keyword is "off" (jsdom has no IDL getter).
  return [el.dataset.probe, el.localName, text, autocorrect ? text !== "off" : el.draggable];
});
export const App = () => {
  log("build " + JSON.stringify([isServer, Boolean(DEV)]));
  if (!isServer) {
    const before = targets();
    const claimed = globalThis._$HY?.completed;
    const parent = document.querySelector("[data-probe-parent]");
    log("before " + JSON.stringify(read(before)));
    setTimeout(() => {
      const after = targets();
      log("after " + JSON.stringify(read(after)));
      if (parent) log("parent " + JSON.stringify(claimed?.has(parent) ?? false));
      log("identity " + JSON.stringify(after.map(el => [
        before.indexOf(el), claimed?.has(el) ?? false
      ])));
    });
  }
  return <Inner />;
};
"#;

const HYDRATION_SHAPES: &[(&str, &str)] = &[
    (
        "plain",
        r#"const Inner = () => <div data-probe="target" draggable />;"#,
    ),
    (
        "static-siblings",
        r#"const Inner = () => <main data-probe-parent><div draggable="true" /><div data-probe="target" draggable /></main>;"#,
    ),
    (
        "img-false",
        r#"const Inner = () => <img data-probe="target" draggable={false} />;"#,
    ),
    (
        "autocorrect-false",
        r#"const Inner = () => <div contenteditable data-probe="target" autocorrect={false} />;"#,
    ),
    (
        "same-ternary",
        r#"const Inner = () => <main>{true ? <div data-probe="target" draggable /> : <div draggable="true" />}</main>;"#,
    ),
    (
        "same-show",
        r#"const Inner = () => <Show when={true}><div data-probe="target" draggable /></Show>;"#,
    ),
    (
        "same-and",
        r#"const Inner = () => <main>{true && <div data-probe="target" draggable />}</main>;"#,
    ),
    (
        "same-node-different-text",
        r#"const Inner = () => <div data-probe="target" draggable={isServer ? "true" : true} />;"#,
    ),
    (
        "swapped-sibling",
        r#"const Inner = () => <main><i />{isServer ? <div data-probe="server" draggable="true" /> : <div data-probe="client" draggable onClick={observeClick("client")} />}</main>;"#,
    ),
    (
        "split-entry",
        r#"const Inner = () => <div data-probe="client" draggable />;"#,
    ),
    (
        "and-siblings",
        r#"const Inner = () => <main>{isServer && <div data-probe="server" draggable="true" />}{!isServer && <div data-probe="client" draggable />}</main>;"#,
    ),
    (
        "show-fallback",
        r#"const Inner = () => <Show when={!isServer} fallback={<div data-probe="server" draggable="true" />}><div data-probe="client" draggable /></Show>;"#,
    ),
    (
        "switch-match",
        r#"const Inner = () => <Switch><Match when={isServer}><div data-probe="server" draggable="true" /></Match><Match when={!isServer}><div data-probe="client" draggable /></Match></Switch>;"#,
    ),
    (
        "for-fixed",
        r#"const Inner = () => <For each={["first", "second"]}>{row => <div data-probe={row} draggable />}</For>;"#,
    ),
    (
        "for-keyed-reordered",
        r#"
const Inner = () => <For each={isServer ? [false, true] : [true, false]} keyed={true}>{row =>
  row ? <div data-probe="boolean" draggable onClick={observeClick("boolean")} /> : <div data-probe="keyword" draggable="true" onClick={observeClick("keyword")} />
}</For>;"#,
    ),
    (
        "for-index-reordered",
        r#"
const Inner = () => <For each={isServer ? [false, true] : [true, false]} keyed={false}>{row =>
  row() ? <div data-probe="boolean" draggable onClick={observeClick("boolean")} /> : <div data-probe="keyword" draggable="true" onClick={observeClick("keyword")} />
}</For>;"#,
    ),
    (
        "dynamic-component",
        r#"
const Keyword = () => <div data-probe="server" draggable="true" />;
const BooleanValue = () => <div data-probe="client" draggable />;
const Inner = () => <Dynamic component={isServer ? Keyword : BooleanValue} />;"#,
    ),
    (
        "loading-ready",
        r#"const Inner = () => <Loading fallback={<div draggable="true" />}><div data-probe="target" draggable /></Loading>;"#,
    ),
    (
        "loading-pending",
        r#"
const Content = () => {
  const data = createMemo(() => isServer ? new Promise(() => {}) : "ready");
  return <div data-probe="client" draggable>{data()}</div>;
};
const Inner = () => <Loading fallback={<div data-probe="server" draggable="true" />}><Content /></Loading>;"#,
    ),
    (
        "dev-branch",
        r#"
const Inner = () => isServer && DEV
  ? <div data-probe="server" draggable="true" />
  : <div data-probe="target" draggable />;"#,
    ),
    (
        "errored-fallback",
        r#"
const Content = () => {
  if (isServer) throw new Error("server branch");
  return <div data-probe="client" draggable />;
};
const Inner = () => <Errored fallback={error => {
  log("fallback " + JSON.stringify(error().message));
  return <div data-probe="server" draggable="true" />;
}}><Content /></Errored>;"#,
    ),
    (
        "no-hydration",
        r#"const Inner = () => <main><NoHydration><div data-probe="target" draggable /></NoHydration></main>;"#,
    ),
    (
        "island",
        r#"
const Island = () => <div data-probe="target" draggable />;
const Inner = () => isServer ? <NoHydration><Hydration id=""><Island /></Hydration></NoHydration> : <Island />;"#,
    ),
    (
        "island-scope-mismatch",
        r#"
const Island = () => <div data-probe="target" draggable />;
const Inner = () => isServer ? <NoHydration><Hydration id="island"><Island /></Hydration></NoHydration> : <Island />;"#,
    ),
    (
        "children-forwarded",
        r#"
const Forward = props => <main>{props.children}</main>;
const Inner = () => <Forward><div data-probe="target" draggable /></Forward>;"#,
    ),
    (
        "children-replaced",
        r#"
const Slot = props => <main>{isServer ? <div data-probe="server" draggable="true" /> : props.children}</main>;
const Inner = () => <Slot children={<div data-probe="client" draggable />} />;"#,
    ),
    (
        "spread",
        r#"
const Inner = () => {
  const [changed, change] = createSignal(false);
  return <div data-probe="target" draggable
    {...{ get draggable() { return isServer ? "true" : changed() ? "false" : true; } }}
    onClick={() => {
      change(true);
      setTimeout(() => log("updated " + JSON.stringify(read(targets()))));
    }} />;
};"#,
    ),
    (
        "ref",
        r#"
const Inner = () => <div data-probe="target" draggable ref={el => el.setAttribute("draggable", "true")} />;"#,
    ),
    (
        "prop-namespace",
        r#"
const Inner = () => <div data-probe="target" draggable prop:draggable={true} />;"#,
    ),
    (
        "lazy-no-manifest",
        r#"
const Component = lazy(() => Promise.resolve({ default: () => <div data-probe="client" draggable /> }));
const Inner = () => <Errored fallback={error => {
  log("fallback " + JSON.stringify(error().message));
  return <div data-probe="server" draggable="true" />;
}}><Loading fallback={<div data-probe="loading" draggable="true" />}><Component /></Loading></Errored>;"#,
    ),
];

type AttributeReading = (&'static str, &'static str, Option<&'static str>, bool);
type Click = (&'static str, &'static str, &'static str);
type Identity = (i32, bool);

const EMPTY: AttributeReading = ("target", "div", Some(""), false);
const TRUE: AttributeReading = ("target", "div", Some("true"), true);
const CLIENT: AttributeReading = ("client", "div", Some(""), false);
const SERVER: AttributeReading = ("server", "div", Some("true"), true);
const KEYWORD_ROW: AttributeReading = ("keyword", "div", Some("true"), true);
const BOOLEAN_ROW: AttributeReading = ("boolean", "div", Some(""), false);
const CLAIMED: &[Identity] = &[(0, true)];
const RETAINED: &[Identity] = &[(0, false)];
const REPLACED: &[Identity] = &[(-1, false)];
const TWO_CLAIMED: &[Identity] = &[(0, true), (1, true)];

struct HydrationExpectation {
    fresh: &'static [AttributeReading],
    server: &'static [AttributeReading],
    hydrated: &'static [AttributeReading],
    identity: &'static [Identity],
    clicks: &'static [Click],
    updated: &'static [AttributeReading],
    expected_silent: bool,
}

fn same(
    readings: &'static [AttributeReading],
    identity: &'static [Identity],
) -> HydrationExpectation {
    HydrationExpectation {
        fresh: readings,
        server: readings,
        hydrated: readings,
        identity,
        clicks: &[],
        updated: &[],
        expected_silent: false,
    }
}

fn expected_silent(
    fresh: &'static [AttributeReading],
    server: &'static [AttributeReading],
    hydrated: &'static [AttributeReading],
    identity: &'static [Identity],
) -> HydrationExpectation {
    HydrationExpectation {
        fresh,
        server,
        hydrated,
        identity,
        expected_silent: true,
        ..same(server, identity)
    }
}

fn hydration_expectation(name: &str, dev: bool) -> HydrationExpectation {
    match name {
        "plain" | "same-ternary" | "same-and" | "same-show" | "loading-ready"
        | "children-forwarded" | "island" => same(&[EMPTY], CLAIMED),
        // The static child travels with its claimed parent template and lacks a separate key.
        "static-siblings" => same(&[EMPTY], RETAINED),
        "img-false" => same(&[("target", "img", None, true)], CLAIMED),
        "autocorrect-false" => same(&[("target", "div", None, true)], CLAIMED),
        "for-fixed" => same(
            &[
                ("first", "div", Some(""), false),
                ("second", "div", Some(""), false),
            ],
            TWO_CLAIMED,
        ),
        // A production-only check would mistake this for a build-independent branch.
        "dev-branch" => expected_silent(
            &[EMPTY],
            if dev { &[SERVER] } else { &[EMPTY] },
            if dev { &[SERVER] } else { &[EMPTY] },
            CLAIMED,
        ),
        "swapped-sibling" => HydrationExpectation {
            clicks: &[("client", "server", "true")],
            ..expected_silent(&[CLIENT], &[SERVER], &[SERVER], CLAIMED)
        },
        "and-siblings" | "show-fallback" | "switch-match" | "dynamic-component"
        | "children-replaced" | "split-entry" => {
            expected_silent(&[CLIENT], &[SERVER], &[SERVER], CLAIMED)
        }
        "for-keyed-reordered" | "for-index-reordered" => HydrationExpectation {
            clicks: &[("boolean", "keyword", "true"), ("keyword", "boolean", "")],
            ..expected_silent(
                &[BOOLEAN_ROW, KEYWORD_ROW],
                &[KEYWORD_ROW, BOOLEAN_ROW],
                &[KEYWORD_ROW, BOOLEAN_ROW],
                TWO_CLAIMED,
            )
        },
        "same-node-different-text" => expected_silent(&[EMPTY], &[TRUE], &[TRUE], CLAIMED),
        "spread" => HydrationExpectation {
            updated: &[("target", "div", Some("false"), false)],
            ..expected_silent(&[EMPTY], &[TRUE], &[TRUE], CLAIMED)
        },
        "ref" | "prop-namespace" => expected_silent(&[TRUE], &[EMPTY], &[TRUE], CLAIMED),
        "loading-pending" | "errored-fallback" => {
            expected_silent(&[CLIENT], &[SERVER], &[SERVER], RETAINED)
        }
        "no-hydration" | "island-scope-mismatch" => {
            expected_silent(&[EMPTY], &[EMPTY], &[EMPTY], RETAINED)
        }
        "lazy-no-manifest" => expected_silent(&[CLIENT], &[SERVER], &[CLIENT], REPLACED),
        _ => panic!("no expectation for {name}"),
    }
}

type Logs = serde_json::Map<String, serde_json::Value>;

fn run_lines<'a>(logs: &'a Logs, run: &str) -> Result<Vec<&'a str>, String> {
    let (_, entries) = logs
        .iter()
        .find(|(name, _)| name.starts_with(run))
        .ok_or_else(|| format!("missing run {run}"))?;
    Ok(entries
        .as_array()
        .expect("run log")
        .iter()
        .map(|entry| entry.as_str().expect("log line"))
        .collect())
}

fn check_log(lines: &[&str], label: &str, expected: serde_json::Value) -> Result<(), String> {
    let prefix = format!("order log {label} ");
    let readings = lines
        .iter()
        .filter_map(|line| line.strip_prefix(&prefix))
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("{label}: {error}"))?;
    if serde_json::json!(readings) == expected {
        Ok(())
    } else {
        Err(format!("{label}: read {readings:?}, expected {expected}"))
    }
}

fn check_hydration_twin(logs: &Logs, name: &str, dev: bool) -> Result<(), String> {
    use serde_json::json;

    for entries in logs.values() {
        let lines = entries.as_array().expect("run log");
        if let Some(error) = lines
            .iter()
            .filter_map(serde_json::Value::as_str)
            .find(|line| line.starts_with("error "))
        {
            return Err(error.to_owned());
        }
    }
    let expected = hydration_expectation(name, dev);
    let ssr = run_lines(logs, "server a:ssrH #")?;
    let fresh = run_lines(logs, "client a:dom #")?;
    let hydrating = run_lines(logs, "hydrate a:domH (html given) #7")?;
    check_log(&ssr, "build", json!([[true, dev]]))?;
    let error = match name {
        "errored-fallback" => Some("server branch"),
        "lazy-no-manifest" => Some(
            "lazy() called but no asset manifest is set. Pass a manifest option to renderToStream/renderToString.",
        ),
        _ => None,
    };
    if let Some(error) = error {
        let message = if dev { error } else { "Internal Server Error" };
        check_log(&ssr, "fallback", json!([message]))?;
    }
    check_log(&fresh, "build", json!([[false, dev]]))?;
    check_log(&fresh, "before", json!([[]]))?;
    check_log(&fresh, "after", json!([expected.fresh]))?;
    check_log(&hydrating, "build", json!([[false, dev]]))?;
    check_log(&hydrating, "before", json!([expected.server]))?;
    check_log(&hydrating, "after", json!([expected.hydrated]))?;
    check_log(&hydrating, "identity", json!([expected.identity]))?;
    if name == "static-siblings" {
        check_log(&hydrating, "parent", json!([true]))?;
    }
    check_log(&hydrating, "click", json!(expected.clicks))?;
    let updates = if expected.updated.is_empty() {
        json!([])
    } else {
        json!([expected.updated])
    };
    check_log(&hydrating, "updated", updates)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn hydration_twins_attest_candidate_shapes() {
    use solid_equiv::{Build, run_in};

    let cases: Vec<_> = HYDRATION_SHAPES
        .iter()
        .map(|(name, body)| {
            let mut case = CaseInput::single(Input {
                path: format!("draggable-hydration/{name}.tsx").into(),
                filename: format!("{name}.tsx"),
                source: format!("// @ts-nocheck\n{HYDRATION_OBSERVER}\n{body}"),
                kind: InputKind::Jsx,
            });
            // Model a resolver selecting different entry sources. Use real SSR/hydration
            // for the resulting pair, without asking the runner to stub an unknown import.
            if *name == "split-entry" {
                let mut server = case.entry.clone();
                server.source = format!(
                    "{HYDRATION_OBSERVER}\nconst Inner = () => <div data-probe=\"server\" draggable=\"true\" />;"
                );
                case.variants = Some([[None, Some(server.clone())], [None, Some(server)]]);
            }
            case
        })
        .collect();

    for (case, (name, _)) in cases.iter().zip(HYDRATION_SHAPES) {
        if hydration_expectation(name, true).expected_silent {
            for hydratable in [Known::Known(true), Known::Unknown] {
                assert!(
                    !reported(&case.entry.source, hydratable),
                    "{name}: expected silence when hydration is possible"
                );
            }
        }
    }
    let mut failures = Vec::new();
    for (build, backend) in [
        (Build::Production, "ours+dev=false"),
        (Build::Development, "ours+dev=true"),
    ] {
        let ours = Backend::parse(backend).unwrap();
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
        let results = run_in(&cases, &config, build);
        assert_eq!(results.len(), HYDRATION_SHAPES.len());
        for (result, (name, _)) in results.iter().zip(HYDRATION_SHAPES) {
            assert!(result.equal(), "{name} {build:?}: {result:?}");
            let logs = result
                .logs
                .as_ref()
                .expect("logs")
                .as_object()
                .expect("runs");
            if let Err(error) =
                check_hydration_twin(logs, name, matches!(build, Build::Development))
            {
                failures.push(format!("{name} {build:?}: {error}"));
            }
        }

        // This shape has no runtime twin: Solid 2 rejects explicit attr: on native JSX.
        let attr = r#"export const App = () => <div draggable attr:draggable="true" />;"#;
        for mode in [
            Mode::Dom,
            Mode::DomHydratable,
            Mode::Ssr,
            Mode::SsrHydratable,
        ] {
            let outcome = ours.compile("attr-namespace", "attr-namespace.tsx", attr, mode);
            if !matches!(&outcome, Err(error) if error.contains("`attr:draggable` on <div> uses the `attr:` namespace, which was removed in Solid 2.0"))
            {
                failures.push(format!("attr-namespace {build:?} {mode:?}: {outcome:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// #376 adviser (reviews/opus-376-adviser.md): shapes the research table does not cover. Each
// row: name, source, then the hydrating client's readings before and after hydration, the
// identity of the probed nodes (index before hydration, claimed), and the clicks the runner's
// event step logs (handler label, the node's probe, its `draggable` text).
type AdviserRow = (
    &'static str,
    &'static str,
    &'static [AttributeReading],
    &'static [AttributeReading],
    &'static [Identity],
    &'static [Click],
);

const KEYWORD: AttributeReading = ("keyword", "div", Some("true"), true);

const ADVISER_SHAPES: &[AdviserRow] = &[
    // A static component with no conditional ancestor and no writer still claims another
    // component's keyword node: a preceding sibling's body consumes a hydration key on the
    // client only. Production logs nothing; development only warns. The server's
    // `draggable=""` node stays on the page, claimed by the client's `<b>`.
    (
        "key-shift",
        r#"
const Pre = () => { const extra = isServer ? null : <i />; void extra; return <b />; };
const Target = () => <div data-probe="target" draggable onClick={observeClick("target")} />;
const Keyword = () => <div data-probe="keyword" draggable="true" />;
const Inner = () => <main><Pre /><Target /><Keyword /></main>;"#,
        &[EMPTY, KEYWORD],
        &[EMPTY, KEYWORD],
        &[(0, true), (1, true)],
        &[("target", "keyword", "true")],
    ),
    // A `<NoHydration>` element has no key, so no client template claims it as its root, and it
    // stays where the client renders text...
    (
        "nohydration-text",
        r#"
const Inner = () => isServer
  ? <main><NoHydration><div data-probe="target" draggable /></NoHydration></main>
  : <main>{"text"}</main>;"#,
        &[EMPTY],
        &[EMPTY],
        &[(0, false)],
        &[],
    ),
    // ...but a client template that claims its keyed ancestor walks to it as a static child,
    // and that child's `prop:` writes the keyword.
    (
        "nohydration-walk",
        r#"
const Inner = () => isServer
  ? <main><NoHydration><div data-probe="target" draggable /></NoHydration></main>
  : <main><div data-probe="client" prop:draggable={true} /></main>;"#,
        &[EMPTY],
        &[TRUE],
        &[(0, false)],
        &[],
    ),
    // A client-only element misses its key: Solid 2.0.4 creates it detached and never shows it.
    (
        "client-only",
        r#"const Inner = () => <main>{isServer ? null : <div data-probe="client" draggable />}</main>;"#,
        &[],
        &[],
        &[],
        &[],
    ),
    // A server-only element stays, unclaimed, where the client renders text.
    (
        "server-only-text",
        r#"const Inner = () => <main>{isServer ? <div data-probe="target" draggable /> : "text"}</main>;"#,
        &[EMPTY],
        &[EMPTY],
        &[(0, false)],
        &[],
    ),
    // Anchoring the claim on the server's print instead does not help: the client's other
    // branch claims the server's `draggable=""` node and its `prop:` writes the keyword.
    (
        "server-site-client-prop",
        r#"
const Target = () => <div data-probe="target" draggable />;
const Inner = () => <main>{isServer ? <Target /> : <div data-probe="client" prop:draggable={true} />}</main>;"#,
        &[EMPTY],
        &[TRUE],
        &[(0, true)],
        &[],
    ),
];

fn adviser_case(name: &str, client: &str, server: Option<&str>) -> CaseInput {
    let mut case = CaseInput::single(Input {
        path: format!("draggable-adviser/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: format!("// @ts-nocheck\n{HYDRATION_OBSERVER}\n{client}"),
        kind: InputKind::Jsx,
    });
    if let Some(server) = server {
        let mut variant = case.entry.clone();
        variant.source = format!("// @ts-nocheck\n{HYDRATION_OBSERVER}\n{server}");
        case.variants = Some([[None, Some(variant.clone())], [None, Some(variant)]]);
    }
    case
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn adviser_twins() {
    use serde_json::json;
    use solid_equiv::{Build, run_in};

    let mut cases: Vec<_> = ADVISER_SHAPES
        .iter()
        .map(|(name, body, ..)| adviser_case(name, body, None))
        .collect();
    // Non-vacuity: the research's safe `plain` row, with a server that prints the keyword at the
    // same position, must fail the `plain` expectation.
    let plain = HYDRATION_SHAPES
        .iter()
        .find(|(name, _)| *name == "plain")
        .unwrap()
        .1;
    cases.push(adviser_case(
        "plain-server-keyword",
        plain,
        Some(r#"const Inner = () => <div data-probe="target" draggable="true" />;"#),
    ));
    for (shape, _) in ADVISER_SHAPES.iter().map(|row| (row.0, ())) {
        for hydratable in [Known::Known(true), Known::Unknown] {
            let source = &cases
                .iter()
                .find(|case| case.entry.filename == format!("{shape}.tsx"))
                .unwrap()
                .entry
                .source;
            assert!(
                !reported(source, hydratable),
                "{shape}: silent where hydration is possible"
            );
        }
    }
    let mut failures = Vec::new();
    for (build, backend) in [
        (Build::Production, "ours+dev=false"),
        (Build::Development, "ours+dev=true"),
    ] {
        let ours = Backend::parse(backend).unwrap();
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
        let results = run_in(&cases, &config, build);
        let dev = matches!(build, Build::Development);
        for (result, case) in results.iter().zip(&cases) {
            let logs = result
                .logs
                .as_ref()
                .expect("logs")
                .as_object()
                .expect("runs");
            let name = case.entry.filename.trim_end_matches(".tsx");
            if name == "plain-server-keyword" {
                if check_hydration_twin(logs, "plain", dev).is_ok() {
                    failures.push(format!(
                        "{name} {build:?}: the safe expectation passed a keyword server"
                    ));
                }
                continue;
            }
            let (_, _, before, after, identity, clicks) =
                ADVISER_SHAPES.iter().find(|row| row.0 == name).unwrap();
            let outcome = run_lines(logs, "hydrate a:domH (html given) #7").and_then(|lines| {
                check_log(&lines, "build", json!([[false, dev]]))?;
                check_log(&lines, "before", json!([before]))?;
                check_log(&lines, "after", json!([after]))?;
                check_log(&lines, "identity", json!([identity]))?;
                check_log(&lines, "click", json!(clicks))?;
                // Production warns of nothing; development warns of a tag mismatch, a key miss or an
                // unclaimed node.
                let warned = lines
                    .iter()
                    .any(|line| line.starts_with("console warn Hydration"));
                // The others claim the node silently in both builds.
                let expect_warning =
                    dev && matches!(name, "key-shift" | "client-only" | "server-only-text");
                if warned != expect_warning {
                    return Err(format!("warned {warned}, expected {expect_warning}"));
                }
                Ok(())
            });
            if let Err(error) = outcome {
                failures.push(format!("{name} {build:?}: {error}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
