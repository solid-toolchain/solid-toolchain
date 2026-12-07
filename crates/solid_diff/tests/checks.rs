//! The lint rules (`solidjs_compiler::check`, ARCHITECTURE.md D6) over every JSX and script input: the
//! in-repo ones (probes, Babel fixtures, pass fixtures, Solid's own tests and examples) and the
//! fetched corpus when present.
//!
//! - **Golden.** Every diagnostic on an in-repo input is listed in `checks.golden` (`path:line:
//!   column rule`), each one reviewed as genuine: a new one is either a real finding to add or a
//!   false positive to fix (`SOLID_DIFF_UPDATE_CHECKS=1` rewrites the file).
//! - **Fixes.** Every suggestion, on every input, applied: the result compiles (DOM) when the
//!   input did, and the rule reports one diagnostic fewer.
//! - **Transform.** A compile with every rule on prints exactly what a compile without them
//!   prints, and reports the same rule diagnostics as `check` (the whole harness also runs with
//!   `solid-diff --checks`).
//!
//! `SOLID_DIFF_CHECKS_REPORT=<file>` writes every diagnostic (the corpus's too) to a file, with
//! its span, message and every suggestion's message and edits: the report the delta gate
//! (`crates/solid_diff/scripts/delta-gate.sh`) writes on a base and a head and compares.
//! `SOLID_DIFF_CHECKS_INPUTS=<dir>[:<dir>...]` adds the JSX and script files (`.tsx`/`.jsx`,
//! `.ts`/`.js`/`.mts`/`.mjs`/`.cts`/`.cjs`, no `.d.ts`) under each directory
//! to the report (keyed `<dir's name>/<path>`): reported only, never in the golden nor fixed.
//! `SOLID_DIFF_CHECKS_ONLY_INPUTS=1` reports those alone (the in-repo inputs and the corpus left
//! out, and with them the golden and the fixes' checks).
//! `SOLID_DIFF_CHECKS_CLIENT_REPORT=<file>` also checks every reported input but the corpus's
//! (with `SOLID_DIFF_CHECKS_CLIENT_CORPUS=1`, the corpus's too) under a client-build project host
//! (`client_host_diagnostics`) and writes that report there: the delta gate's `client-host` pass.
//! Both reports write an input the check refuses as one `(unchecked)` line.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use solid_diff::{Input, InputKind};
use solidjs_compiler::{
    CheckOptions, CheckRule, CompileOptions, Diagnostic, Severity, check, check_rules, compile,
};

/// Every JSX input and every script (`.ts`/`.js`/`.mts`/`.mjs`/`.cts`/`.cjs`, no declaration
/// file): server functions, stores and hooks live in plain modules (#334).
fn inputs() -> Vec<Input> {
    solid_diff::inputs::discover_checked()
        .into_iter()
        .filter(|input| input.kind != InputKind::Tsrx)
        .collect()
}

/// A compile of `input` as the Vite plugin makes one: its coverage asked of the workspace's
/// configs (the repository's, standing alone; `checksJs`), so a JavaScript file no checking
/// config can hold is known unchecked.
fn compile_options(input: &Input) -> CompileOptions {
    static ROOTS: std::sync::Once = std::sync::Once::new();
    ROOTS.call_once(|| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let root = std::fs::canonicalize(root).expect("the repository");
        // The fetched corpus is a cache (`corpus.mjs fetch` tags it; one fetched before that
        // is tagged here): the coverage's search of the repository's configs skips it, a link
        // to it included, so its configs' `checkJs` is not the repository's.
        let corpus = root.join("packages/compiler/corpus/.cache");
        let tag = corpus.join("CACHEDIR.TAG");
        if corpus.is_dir() && !tag.exists() {
            std::fs::write(
                &tag,
                "Signature: 8a477f597d28d172789f06886806bc55\n\
                 # The compiler corpus's fetched sources (packages/compiler/scripts/corpus.mjs fetch).\n",
            )
            .expect("tag the corpus cache");
        }
        // Pinned to the repository (#98): a checkout nested in another one (a worktree under
        // the main checkout, a pnpm workspace) would leave the search incomplete, as `tsc` reads
        // the enclosing directory's configs too, and every JavaScript input of unknown coverage.
        // The golden is the repository's own answer, wherever it is checked out.
        solidjs_compiler::set_standalone_config_roots(vec![root.to_string_lossy().into_owned()]);
    });
    let path = std::fs::canonicalize(&input.path).unwrap_or_else(|_| input.path.clone());
    CompileOptions {
        filename: Some(input.filename.clone()),
        check_js: solidjs_compiler::checks_js(path.to_string_lossy().into_owned()),
        ..CompileOptions::default()
    }
}

fn is_rule(diagnostic: &Diagnostic) -> bool {
    check_rules().iter().any(|rule| rule.id == diagnostic.code)
}

fn rule_diagnostics(source: &str, options: &CompileOptions) -> Option<Vec<Diagnostic>> {
    let options = CheckOptions {
        compile: options.clone(),
        rules: None,
    };
    check(source, &options)
        .ok()
        .map(|diagnostics| diagnostics.into_iter().filter(is_rule).collect())
}

/// The rules' diagnostics on `source` under a client-build project host (the delta gate's
/// `client-host` pass, `SOLID_DIFF_CHECKS_CLIENT_REPORT`): the compile `options` describe (a DOM
/// compile, `options.render` under it), checked as a project host checks a module of a Vite
/// project's client build with no DOM shim installed. The host states the client build, answers
/// its resolver's question about the module's Solid specifiers (none redirected: Solid 2.0.4,
/// `Host::ask_redirects`, as `solid_equiv`'s store harness asks it), attests Vite
/// (`RenderConfig::vite_env`, #208's attestation) and that nothing installs a DOM on the server
/// (`RenderConfig::server_installs_dom`), and says from the input's `key` whether a test
/// runner's module it is (`solid_semantic::host::test_module`, as `solid_project`'s store
/// does). It answers no import (`Host::ask_import`), no load (`Host::answers_loaded`: the build
/// is known) and no type question: what a compile's `check` cannot ask either. `None` where the
/// check refuses the module, as [`rule_diagnostics`].
fn client_host_diagnostics(
    key: &str,
    source: &str,
    options: &CompileOptions,
) -> Option<Vec<Diagnostic>> {
    use solid_compile::host::{Build, Known, RenderConfig, TypeScope};
    use solid_semantic::calls::Redirected;
    use solid_semantic::host::AskRedirects;
    fn wrapper<'a>(wrapper: &'a solidjs_compiler::Wrapper, default: &'a str) -> Option<&'a str> {
        match wrapper {
            solidjs_compiler::Wrapper::Default => Some(default),
            solidjs_compiler::Wrapper::Disabled => None,
            solidjs_compiler::Wrapper::Name(name) if name.is_empty() => None,
            solidjs_compiler::Wrapper::Name(name) => Some(name.as_str()),
        }
    }
    assert!(
        matches!(options.generate, solidjs_compiler::Generate::Dom),
        "the client-host pass checks a DOM compile"
    );
    let filename = options.filename.as_deref();
    let attested = RenderConfig {
        build: Ok(Build::Client),
        vite_env: Known::Known(true),
        server_installs_dom: Known::Known(false),
        ..options.render.clone()
    };
    let transform = solid_compile::TransformOptions {
        host: solid_compile::host::Host {
            programs: TypeScope::from_option(options.check_js),
            render: &attested,
            test_module: solid_semantic::host::test_module(key),
            ..solid_compile::host::Host::default()
        },
        server_directive: options.server_directive.as_deref(),
        filename,
        require_import_source: options.require_import_source.as_deref(),
        tsrx: filename.is_some_and(|name| name.ends_with(".tsrx")),
        source_map: false,
        static_marker: &options.static_marker,
        built_ins: &options.built_ins,
        lower_show: options.lower_show,
        generate: solid_compile::Generate::Dom(solid_compile::DomOptions {
            module_name: &options.module_name,
            hydratable: options.hydratable,
            context_to_custom_elements: options.context_to_custom_elements,
            omit_quotes: options.omit_quotes,
            omit_attribute_spacing: options.omit_attribute_spacing,
            inline_styles: options.inline_styles,
            omit_nested_closing_tags: options.omit_nested_closing_tags,
            omit_last_closing_tag: options.omit_last_closing_tag,
            validate: options.validate,
            wrap_conditionals: options.wrap_conditionals,
            effect_wrapper: wrapper(&options.effect_wrapper, "effect"),
            dev: options.dev,
            delegate_events: options.delegate_events,
            delegated_events: &options.delegated_events,
            memo_wrapper: wrapper(&options.memo_wrapper, "memo"),
            binding_names: false,
            location_base: None,
            component_names: false,
        }),
        passes: solid_compile::Passes::default(),
    };
    let render = transform.render_config();
    let redirects = || Redirected::NONE;
    let transform = solid_compile::TransformOptions {
        host: solid_compile::host::Host {
            render: &render,
            ask_redirects: Some(AskRedirects(&redirects)),
            ..transform.host
        },
        ..transform
    };
    let rules = solid_compile::check::recommended();
    solid_compile::check(
        source,
        &solid_compile::CheckOptions::new(&transform, &rules),
    )
    .ok()
    .map(|diagnostics| {
        diagnostics
            .iter()
            .map(Diagnostic::from)
            .filter(is_rule)
            .collect()
    })
}

/// The report's line for an input the check refuses (a parse or analysis error): a pseudo-rule
/// `(unchecked)` at 1:1, so an input that one side checks and the other refuses is a row of its
/// own in the delta gate, not only the reports it gains or loses.
fn report_unchecked(report: &mut String, key: &str) {
    let _ = writeln!(
        report,
        "{key}:1:1 (unchecked)\n  the check refused the input\n  > \n  span 1:1-1:1"
    );
}

fn line_column(source: &str, offset: u32) -> (usize, usize) {
    let before = &source[..offset as usize];
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |index| index + 1) + 1;
    (line, column)
}

/// One diagnostic of the report (`SOLID_DIFF_CHECKS_REPORT`): `<key>:<line>:<column> <rule>`,
/// then indented: the message (a line break written `\n`), the span's first line, the span, and
/// each suggestion's message and edits (`<line>:<column>-<line>:<column> "<replacement>"`). The
/// delta gate's format: a line it does not know (an older report's) is read as absent on both
/// sides.
fn report_entry(report: &mut String, key: &str, source: &str, diagnostic: &Diagnostic) {
    let (line, column) = line_column(source, diagnostic.start);
    let (end_line, end_column) = line_column(source, diagnostic.end);
    let _ = writeln!(
        report,
        "{key}:{line}:{column} {}\n  {}\n  > {}\n  span {line}:{column}-{end_line}:{end_column}",
        diagnostic.code,
        diagnostic.message.replace('\n', "\\n"),
        source[diagnostic.start as usize..diagnostic.end as usize]
            .lines()
            .next()
            .unwrap_or("")
    );
    for suggestion in &diagnostic.suggestions {
        let _ = writeln!(report, "  fix {}", suggestion.message.replace('\n', "\\n"));
        for edit in &suggestion.edits {
            let (line, column) = line_column(source, edit.start);
            let (end_line, end_column) = line_column(source, edit.end);
            let _ = writeln!(
                report,
                "    edit {line}:{column}-{end_line}:{end_column} {:?}",
                edit.replacement
            );
        }
    }
}

/// The JSX and script files (no declaration file) under each directory of
/// `SOLID_DIFF_CHECKS_INPUTS`, sorted, each
/// with its key (`<dir's name>/<path under it>`).
fn extra_inputs() -> Vec<(String, Input)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|extension| {
                extension == "tsx"
                    || extension == "jsx"
                    || solid_diff::inputs::SCRIPT_EXTENSIONS
                        .iter()
                        .any(|script| extension == *script)
            }) && !solid_diff::inputs::is_declaration(&path.to_string_lossy())
            {
                out.push(path);
            }
        }
    }
    let Some(dirs) = std::env::var_os("SOLID_DIFF_CHECKS_INPUTS") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for dir in std::env::split_paths(&dirs) {
        let name = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut files = Vec::new();
        walk(&dir, &mut files);
        files.sort();
        for path in files {
            let relative = path.strip_prefix(&dir).unwrap_or(&path);
            let relative = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            let filename = path.file_name().unwrap().to_string_lossy().into_owned();
            out.push((
                format!("{name}/{relative}"),
                Input {
                    path,
                    kind: InputKind::of(&filename),
                    filename,
                    source,
                },
            ));
        }
    }
    out
}

#[test]
fn rules_over_every_input() {
    let only_extra = std::env::var_os("SOLID_DIFF_CHECKS_ONLY_INPUTS").is_some();
    let inputs = if only_extra { Vec::new() } else { inputs() };
    let mut golden = String::new();
    let mut report = String::new();
    let mut counts: BTreeMap<(&'static str, String), usize> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut fixes = 0;
    // The client-host pass (`client_host_diagnostics`): its own report, of the same inputs (the
    // corpus only with `SOLID_DIFF_CHECKS_CLIENT_CORPUS`).
    let client_path = std::env::var_os("SOLID_DIFF_CHECKS_CLIENT_REPORT");
    let client_corpus = std::env::var_os("SOLID_DIFF_CHECKS_CLIENT_CORPUS").is_some();
    let mut client = String::new();
    let mut client_pass = |key: &str, input: &Input, options: &CompileOptions| {
        if client_path.is_none() || (input.in_corpus() && !client_corpus) {
            return;
        }
        match client_host_diagnostics(key, &input.source, options) {
            Some(diagnostics) => {
                for diagnostic in &diagnostics {
                    report_entry(&mut client, key, &input.source, diagnostic);
                }
            }
            None => report_unchecked(&mut client, key),
        }
    };
    for input in &inputs {
        let options = compile_options(input);
        client_pass(&input.key(), input, &options);
        let Some(diagnostics) = rule_diagnostics(&input.source, &options) else {
            report_unchecked(&mut report, &input.key());
            continue;
        };
        let group = if input.in_corpus() { "corpus" } else { "repo" };
        for diagnostic in &diagnostics {
            let (line, column) = line_column(&input.source, diagnostic.start);
            if !input.in_corpus() {
                let _ = writeln!(
                    golden,
                    "{}:{line}:{column} {}",
                    input.key(),
                    diagnostic.code
                );
            }
            report_entry(&mut report, &input.key(), &input.source, diagnostic);
            *counts.entry((group, diagnostic.code.clone())).or_default() += 1;
        }
        // Every fix compiles and removes one diagnostic of its rule.
        let compiled = compile(&input.source, &options).is_ok();
        for diagnostic in &diagnostics {
            for suggestion in &diagnostic.suggestions {
                fixes += 1;
                let fixed = suggestion.apply(&input.source);
                if compiled && let Err(error) = compile(&fixed, &options) {
                    failures.push(format!(
                        "{}: fix `{}` of {} does not compile: {}",
                        input.key(),
                        suggestion.message,
                        diagnostic.code,
                        error.message()
                    ));
                    continue;
                }
                let count = |diagnostics: &[Diagnostic]| {
                    diagnostics
                        .iter()
                        .filter(|other| other.code == diagnostic.code)
                        .count()
                };
                let after = rule_diagnostics(&fixed, &options).unwrap_or_default();
                if count(&after) >= count(&diagnostics) {
                    failures.push(format!(
                        "{}: fix `{}` of {} at {} leaves the rule as many diagnostics",
                        input.key(),
                        suggestion.message,
                        diagnostic.code,
                        diagnostic.start
                    ));
                }
            }
        }
    }
    let extra = extra_inputs();
    for (key, input) in &extra {
        let options = compile_options(input);
        client_pass(key, input, &options);
        let Some(diagnostics) = rule_diagnostics(&input.source, &options) else {
            report_unchecked(&mut report, key);
            continue;
        };
        for diagnostic in diagnostics {
            report_entry(&mut report, key, &input.source, &diagnostic);
            *counts
                .entry(("extra", diagnostic.code.clone()))
                .or_default() += 1;
        }
    }
    if let Some(path) = std::env::var_os("SOLID_DIFF_CHECKS_REPORT") {
        std::fs::write(path, &report).expect("write the report");
    }
    if let Some(path) = &client_path {
        std::fs::write(path, &client).expect("write the client-host report");
    }
    eprintln!(
        "{} inputs and {} extra, {fixes} fixes applied; diagnostics: {counts:#?}",
        inputs.len(),
        extra.len()
    );
    if only_extra {
        return;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("checks.golden");
    if std::env::var_os("SOLID_DIFF_UPDATE_CHECKS").is_some() {
        std::fs::write(&path, &golden).expect("write checks.golden");
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        expected == golden,
        "the rules' diagnostics on the in-repo inputs moved (review them; SOLID_DIFF_UPDATE_CHECKS=1 rewrites checks.golden):\n{}",
        diff(&expected, &golden)
    );
}

fn diff(expected: &str, actual: &str) -> String {
    let expected: std::collections::BTreeSet<&str> = expected.lines().collect();
    let actual: std::collections::BTreeSet<&str> = actual.lines().collect();
    let mut out = String::new();
    for line in expected.difference(&actual) {
        let _ = writeln!(out, "- {line}");
    }
    for line in actual.difference(&expected) {
        let _ = writeln!(out, "+ {line}");
    }
    out
}

#[test]
fn transform_is_the_same_with_checks() {
    let all: Vec<CheckRule> = check_rules()
        .iter()
        .map(|rule| CheckRule::new(rule.id, Severity::Warning))
        .collect();
    let mut checked = 0;
    for input in inputs().iter().filter(|input| !input.in_corpus()) {
        let options = CompileOptions {
            source_map: true,
            ..compile_options(input)
        };
        let with = CompileOptions {
            checks: all.clone(),
            ..options.clone()
        };
        match (
            compile(&input.source, &options),
            compile(&input.source, &with),
        ) {
            (Ok(plain), Ok(with)) => {
                assert_eq!(plain.code, with.code, "{}", input.key());
                assert_eq!(plain.source_map, with.source_map, "{}", input.key());
                let (rules, rest): (Vec<_>, Vec<_>) =
                    with.diagnostics.into_iter().partition(is_rule);
                assert_eq!(plain.diagnostics, rest, "{}", input.key());
                // A directive on a method is the server-function pass's own error: a compile
                // leaves it to the pass, only a check-only host renames it
                // (docs/rules/valid-use-server.md; `CheckCx::host_compiles`). No JSX input had
                // one before the scripts were checked (#334).
                let expected: Vec<_> = rule_diagnostics(&input.source, &options)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|diagnostic| {
                        !(diagnostic.code == "solid/valid-use-server"
                            && diagnostic.message.contains("has no effect on a method"))
                    })
                    .collect();
                assert_eq!(rules, expected, "{}", input.key());
                checked += 1;
            }
            (Err(plain), Err(with)) => assert_eq!(plain, with, "{}", input.key()),
            (plain, with) => panic!("{}: {plain:?} against {with:?}", input.key()),
        }
    }
    assert!(checked > 1000, "{checked}");
}

#[test]
fn unknown_rule() {
    let options = CompileOptions {
        checks: vec![CheckRule::new("solid/nope", Severity::Warning)],
        ..CompileOptions::default()
    };
    let error = compile("const a = <i />;", &options).unwrap_err();
    assert_eq!(error.code(), Some("solid/configuration"));
    assert!(
        error.message().contains("solid/nope"),
        "{}",
        error.message()
    );
}

// no-invalid-server-capture: begin
/// `solid/no-invalid-server-capture` is the server-function pass's capture check: on every input
/// (scripts too), the pass rejects a module with a capture error exactly where the rule reports,
/// at the reference the error names first (the pass reports one error; the rule every capture).
#[test]
fn no_invalid_server_capture_is_the_server_function_check() {
    let rules = vec![CheckRule::new(
        "solid/no-invalid-server-capture",
        Severity::Warning,
    )];
    let (mut rejected, mut accepted) = (0, 0);
    let mut failures = Vec::new();
    for input in solid_diff::inputs::discover() {
        if input.kind == InputKind::Tsrx || !input.source.contains("use server") {
            continue;
        }
        let Ok(diagnostics) = check(
            &input.source,
            &CheckOptions {
                compile: compile_options(&input),
                rules: Some(rules.clone()),
            },
        ) else {
            continue;
        };
        let options = solidjs_compiler::TransformDirectivesOptions {
            filename: Some(input.filename.clone()),
            mode: Some("server".to_owned()),
            ..Default::default()
        };
        let error = solidjs_compiler::rebuilt::transform_directives(&input.source, Some(&options))
            .err()
            .map(|error| error.reason.clone());
        // Pass hygiene's bail (`server functions cannot be compiled …`) is no capture.
        let capture = error.as_deref().filter(|message| {
            message.contains(": server functions cannot ")
                && !message.contains(": server functions cannot be compiled ")
        });
        match (capture, diagnostics.first()) {
            (Some(message), Some(first)) => {
                rejected += 1;
                let (line, column) = line_column(&input.source, first.start);
                if !message.contains(&format!(":{line}:{column}: ")) {
                    failures.push(format!(
                        "{}: the rule's first report at {line}:{column}, the pass: {message}",
                        input.key()
                    ));
                }
            }
            (None, None) => accepted += 1,
            // The validator's own earlier error, a directive on a method (the rule leaves it to
            // `solid/valid-use-server`), stops the pass before the captures after it. Any other
            // error comes after a clean capture check (a broadcast read, a hygiene bail; an
            // export error is a module-level file's, which the rule never checks): a report
            // there is a failure.
            (None, Some(_))
                if error
                    .as_deref()
                    .is_some_and(|message| message.contains("has no effect on a method")) => {}
            (capture, first) => failures.push(format!(
                "{}: the pass {capture:?}, the rule {:?}",
                input.key(),
                first.map(|first| &first.message)
            )),
        }
    }
    eprintln!("no-invalid-server-capture: {rejected} rejected, {accepted} accepted modules agree");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(rejected > 0 && accepted > 10, "{rejected} / {accepted}");
}
// no-invalid-server-capture: end

// removed-api:begin
/// `solid/removed-api`'s JSX part renames the compile's own verdict: on every input (with
/// `// @ts-nocheck` in front, so TypeScript does not check it) and in every output mode (DOM,
/// SSR, each hydratable or not, universal, dynamic with `div` and `span` as the DOM's),
/// `check` reports nothing where the compile succeeds, and where it refuses a removed 1.x
/// attribute form `check` reports that span with the compile's message, unless the module
/// fails otherwise once the forms are gone (outside the verdicts' contract: then the rule may
/// be silent, never report where the compile succeeds).
#[test]
fn removed_api_is_the_removed_attribute_error() {
    use solidjs_compiler::{Generate, Renderer};
    let rules = vec![CheckRule::new("solid/removed-api", Severity::Warning)];
    let modes: Vec<(&str, CompileOptions)> = vec![
        ("dom", CompileOptions::default()),
        (
            "dom-hydratable",
            CompileOptions {
                hydratable: true,
                ..CompileOptions::default()
            },
        ),
        (
            "ssr",
            CompileOptions {
                generate: Generate::Ssr,
                ..CompileOptions::default()
            },
        ),
        (
            "ssr-hydratable",
            CompileOptions {
                generate: Generate::Ssr,
                hydratable: true,
                ..CompileOptions::default()
            },
        ),
        (
            "universal",
            CompileOptions {
                generate: Generate::Universal,
                module_name: "./renderer".to_owned(),
                ..CompileOptions::default()
            },
        ),
        (
            "dynamic",
            CompileOptions {
                generate: Generate::Dynamic,
                module_name: "./renderer".to_owned(),
                renderers: vec![Renderer {
                    name: "dom".to_owned(),
                    module_name: Some("@solidjs/web".to_owned()),
                    elements: vec!["div".to_owned(), "span".to_owned()],
                }],
                ..CompileOptions::default()
            },
        ),
    ];
    let without_forms = |source: &str| {
        let mut out = source.replace("classList", "class");
        for prefix in ["oncapture:", "on:", "attr:", "bool:", "use:"] {
            out = out.replace(prefix, &format!("data-{}-", &prefix[..prefix.len() - 1]));
        }
        out
    };
    let (mut refused, mut reported, mut otherwise) = (0, 0, 0);
    let mut failures = Vec::new();
    for input in inputs() {
        if input.kind == InputKind::Tsrx {
            continue;
        }
        let source = format!("// @ts-nocheck\n{}", input.source);
        let candidate = ["classList", "on:", "oncapture:", "attr:", "bool:", "use:"]
            .iter()
            .any(|form| source.contains(form));
        for (mode, base) in &modes {
            let options = CompileOptions {
                filename: Some(input.filename.clone()),
                ..base.clone()
            };
            let Ok(found) = check(
                &source,
                &CheckOptions {
                    compile: options.clone(),
                    rules: Some(rules.clone()),
                },
            ) else {
                continue;
            };
            let found: Vec<_> = found
                .into_iter()
                .filter(|diagnostic| diagnostic.code == "solid/removed-api")
                .collect();
            if !candidate {
                if !found.is_empty() {
                    failures.push(format!("{} {mode}: reported with no form", input.key()));
                }
                continue;
            }
            reported += found.len();
            match compile(&source, &options) {
                Ok(_) => {
                    if !found.is_empty() {
                        failures.push(format!(
                            "{} {mode}: compiles, reported at {:?}",
                            input.key(),
                            found.iter().map(|d| d.start).collect::<Vec<_>>()
                        ));
                    }
                }
                Err(error) => {
                    let Some(diagnostic) = error
                        .diagnostic()
                        .filter(|diagnostic| diagnostic.code == "solid/removed-attribute")
                    else {
                        continue;
                    };
                    refused += 1;
                    let agrees = found.iter().any(|ours| {
                        ours.start == diagnostic.start
                            && ours.end == diagnostic.end
                            && diagnostic.message.starts_with(&ours.message)
                    });
                    if agrees {
                        continue;
                    }
                    if compile(&without_forms(&source), &options).is_err() {
                        otherwise += 1;
                    } else {
                        failures.push(format!(
                            "{} {mode}: refused at {}, not reported",
                            input.key(),
                            diagnostic.start
                        ));
                    }
                }
            }
        }
    }
    eprintln!(
        "removed-api: {refused} refusals, {reported} reports, {otherwise} refused otherwise too"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(refused > 0, "{refused}");
}
// removed-api:end

// validate-jsx-nesting: begin
/// Whether `source`'s comments name another JSX runtime than Solid's
/// (`solid_syntax::comments::other_jsx_runtime`, the reading of `Calls::solid_jsx`); a source
/// that does not parse is taken to.
fn other_jsx_runtime(source: &str) -> bool {
    if !source.contains("@jsx") {
        return false;
    }
    let allocator = oxc_allocator::Allocator::default();
    solid_syntax::parse_source(&allocator, source, solid_kernel::SourceType::tsx())
        .map_or(true, |module| {
            solid_syntax::comments::other_jsx_runtime(&module.program.comments, source)
        })
}

/// `solid/validate-jsx-nesting` is the compile's template validation (`invalid_templates`, every
/// template the mode's `validate` refuses) under the rule's id, in a check-only host: on every
/// JSX input, in each web mode the host names (`generate` and `hydratable` known), each report
/// is a refused template, at its root, with the markup the compile's error quotes and what the
/// parser makes of it. The refused templates it leaves out are the ones an attribute may keep
/// (`annotation-xml`, `input`), the ones under a `@jsx…` pragma naming another runtime than
/// Solid's (`Calls::solid_jsx`) and the
/// ones no build is proven to render (mode reachability), which these inputs do not hold: every
/// other one is reported.
#[test]
fn validate_jsx_nesting_is_the_template_validation() {
    use solidjs_compiler::Generate;
    let rules = vec![CheckRule::new(
        "solid/validate-jsx-nesting",
        Severity::Warning,
    )];
    let quoted = |message: &str, label: &str| {
        let mut lines = message.lines();
        lines.find(|line| *line == label)?;
        lines.next().map(|line| line.trim_start().to_owned())
    };
    let (mut reported, mut left, mut failures) = (0usize, 0usize, Vec::new());
    for input in inputs() {
        for (generate, hydratable) in [
            (Generate::Dom, false),
            (Generate::Dom, true),
            (Generate::Ssr, false),
            (Generate::Ssr, true),
        ] {
            let options = CompileOptions {
                generate,
                hydratable,
                ..compile_options(&input)
            };
            let Ok(verdicts) = solidjs_compiler::invalid_templates(&input.source, &options) else {
                continue;
            };
            let Ok(diagnostics) = check(
                &input.source,
                &CheckOptions {
                    compile: options.clone(),
                    rules: Some(rules.clone()),
                },
            ) else {
                continue;
            };
            let mode = format!("{} {generate:?} hydratable={hydratable}", input.key());
            for diagnostic in &diagnostics {
                let Some(verdict) = verdicts
                    .iter()
                    .find(|verdict| verdict.start == diagnostic.start)
                else {
                    failures.push(format!(
                        "{mode}: no refused template at {}",
                        diagnostic.start
                    ));
                    continue;
                };
                let (Some(html), Some(browser)) = (
                    quoted(&verdict.message, "User HTML:"),
                    quoted(&verdict.message, "Browser HTML:"),
                ) else {
                    failures.push(format!("{mode}: unquoted verdict {}", verdict.message));
                    continue;
                };
                if !diagnostic
                    .message
                    .ends_with(&format!("it reads `{html}` as `{browser}`"))
                {
                    failures.push(format!(
                        "{mode}: {} against {}",
                        diagnostic.message, verdict.message
                    ));
                }
                reported += 1;
            }
            // Every other refused template is reported but under a pragma naming another JSX
            // runtime: on these inputs no build is unproven to render one, and the JSX facts'
            // pre-filter (`may_restructure`) skips none.
            for verdict in &verdicts {
                if diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.start == verdict.start)
                {
                    continue;
                }
                left += 1;
                let html = quoted(&verdict.message, "User HTML:").unwrap_or_default();
                // `Calls::solid_jsx` reads a `@jsx…` pragma as another runtime's JSX, unless it
                // is `@jsxImportSource @solidjs/web` (C10a, #92): Solid's own.
                if !(html.contains("<annotation-xml")
                    || html.contains("<input")
                    || other_jsx_runtime(&input.source))
                {
                    failures.push(format!("{mode}: not reported: {}", verdict.message));
                }
            }
        }
    }
    eprintln!(
        "validate-jsx-nesting: {reported} reports, each a refused template; {left} refused templates left out"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(reported > 10, "{reported}");
}
// validate-jsx-nesting: end
