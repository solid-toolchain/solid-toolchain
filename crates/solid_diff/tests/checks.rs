//! The lint rules (`solidjs_compiler::check`, ARCHITECTURE.md D6) over every JSX and script input: the
//! in-repo ones (probes, Babel fixtures, pass fixtures, Solid's own tests and examples) and the
//! fetched corpus when present.
//!
//! - **Golden.** Every diagnostic on an in-repo input is listed in `checks.golden` (`path:line:
//!   column rule`), each one reviewed as genuine: a new one is either a real finding to add or a
//!   false positive to fix (`SOLID_DIFF_UPDATE_CHECKS=1` rewrites the file). The in-repo inputs
//!   are the harness's (`solid_diff::inputs::discover_checked`) and this test's own
//!   (`tests/checks/`: a rule's report the others do not hold).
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
//! `SOLID_DIFF_CHECKS_HYDRATION_UNKNOWN_REPORT=<file>` and `SOLID_DIFF_CHECKS_HYDRATABLE_REPORT=<file>`
//! also check every reported input but the corpus's (with `SOLID_DIFF_CHECKS_HYDRATION_CORPUS=1`,
//! the corpus's too) with hydration unknown and with `hydratable: true` (`hydration_diagnostics`)
//! and write those reports there: the delta gate's hydration passes (#364).
//! Every report writes an input the check refuses as one `(unchecked)` line.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use solid_diff::{Input, InputKind};
use solidjs_compiler::{
    CheckOptions, CheckRule, CompileOptions, Diagnostic, Severity, check, check_rules, compile,
};

const COMPILE_REPORT: &str = "SOLID_DIFF_CHECKS_REPORT";
const CLIENT_REPORT: &str = "SOLID_DIFF_CHECKS_CLIENT_REPORT";

/// Every JSX input and every script (`.ts`/`.js`/`.mts`/`.mjs`/`.cts`/`.cjs`, no declaration
/// file): server functions, stores and hooks live in plain modules (#334).
fn inputs() -> Vec<Input> {
    let mut inputs: Vec<Input> = solid_diff::inputs::discover_checked()
        .into_iter()
        .filter(|input| input.kind != InputKind::Tsrx)
        .collect();
    inputs.extend(own_inputs());
    inputs
}

/// This test's own inputs (`tests/checks/`, keyed by their path as every in-repo input): a
/// rule's report no other in-repo input holds, so the golden holds it too (#370:
/// `solid/no-write-in-pure-computation`'s premise RC). The harness's other tests do not read
/// them.
fn own_inputs() -> Vec<Input> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/checks");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .expect("tests/checks")
        .map(|entry| entry.expect("tests/checks").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "tsx" || ext == "jsx")
        })
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let filename = path.file_name().unwrap().to_string_lossy().into_owned();
            Input {
                source: std::fs::read_to_string(&path).expect("read a tests/checks input"),
                kind: InputKind::of(&filename),
                filename,
                path,
            }
        })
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

/// The pipeline's options for the DOM compile `options` describe, with `host` (the compile's
/// own render configuration is not yet over it: [`solid_compile::TransformOptions::render_config`]).
/// What the compile API builds for a DOM compile, the source names and the source map left out
/// (no fact reads them).
fn dom_transform<'o>(
    options: &'o CompileOptions,
    host: solid_compile::host::Host<'o>,
) -> solid_compile::TransformOptions<'o> {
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
        "the host passes check a DOM compile"
    );
    let filename = options.filename.as_deref();
    solid_compile::TransformOptions {
        host,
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
    }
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
    let attested = RenderConfig {
        build: Ok(Build::Client),
        vite_env: Known::Known(true),
        server_installs_dom: Known::Known(false),
        ..options.render.clone()
    };
    let transform = dom_transform(
        options,
        solid_compile::host::Host {
            programs: TypeScope::from_option(options.check_js),
            render: &attested,
            test_module: solid_semantic::host::test_module(key),
            ..solid_compile::host::Host::default()
        },
    );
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

/// The delta gate's hydration passes (#364): what a compile with `hydratable: false` (the
/// `compile` pass's, `CompileOptions::default()`) never measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hydration {
    /// `hydration-unknown`: a host that knows the compile's output mode and build but not
    /// whether it hydrates ([`host_rule_diagnostics`]): a project host's `solid-check.json`
    /// with no `hydratable`, a Vite config it cannot read whole.
    Unknown,
    /// `hydratable`: the compile API's `check` of the same compile with `hydratable: true`.
    Hydratable,
}

impl Hydration {
    const ALL: [Hydration; 2] = [Hydration::Unknown, Hydration::Hydratable];

    /// The variable naming the pass's report.
    fn report_variable(self) -> &'static str {
        match self {
            Hydration::Unknown => "SOLID_DIFF_CHECKS_HYDRATION_UNKNOWN_REPORT",
            // delta-gate.sh greps checks.rs for this name. Renaming it in the gate makes
            // older bases with the current name look like they predate the hydration passes.
            Hydration::Hydratable => "SOLID_DIFF_CHECKS_HYDRATABLE_REPORT",
        }
    }
}

#[test]
fn delta_gate_uses_the_checks_report_variables() {
    // The gate can copy this reporter to a revision that has no script at build time.
    let gate = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/scripts/delta-gate.sh"
    ))
    .expect("read delta-gate.sh");
    let hydratable = Hydration::Hydratable.report_variable();
    for variable in [
        COMPILE_REPORT,
        CLIENT_REPORT,
        Hydration::Unknown.report_variable(),
        hydratable,
    ] {
        assert!(
            gate.contains(&format!("export {variable}=")),
            "delta-gate.sh must export {variable}"
        );
    }
    for detection in [
        format!("grep -q {CLIENT_REPORT} "),
        format!("== *{CLIENT_REPORT}*"),
        format!("!= *{hydratable}*"),
    ] {
        assert!(
            gate.contains(&detection),
            "delta-gate.sh must detect the reporter with `{detection}`"
        );
    }
}

/// The rules' diagnostics on `source` in a hydration pass ([`Hydration`]), of the compile
/// `options` describe. `None` where the check refuses the module, as [`rule_diagnostics`].
fn hydration_diagnostics(
    source: &str,
    options: &CompileOptions,
    hydration: Hydration,
) -> Option<Vec<Diagnostic>> {
    match hydration {
        Hydration::Hydratable => rule_diagnostics(
            source,
            &CompileOptions {
                hydratable: true,
                ..options.clone()
            },
        ),
        Hydration::Unknown => {
            host_rule_diagnostics(source, options, Some(solid_compile::host::Known::Unknown))
        }
    }
}

/// The rules' diagnostics on `source` as a host that checks without compiling does
/// (`solid_project`'s store): the session parsed with the analysis options,
/// [`solid_compile::analyze_for_checks`], then [`solid_compile::Session::run_checks`]. The
/// host is the compile's own (the render configuration of the DOM compile `options` describe,
/// as the compile API builds it), with `hydratable` replaced by `hydratable` where given. A
/// compile always knows whether it hydrates (`TransformOptions::render_config` sets it from
/// `DomOptions::hydratable`, over any host), so `solid_compile::check` cannot leave it unknown:
/// this is the path where it can be. With `hydratable` `None` it is the compile API's `check`
/// (`host_path_is_the_compile_check` holds it to that over the in-repo inputs). `None` where
/// the analysis refuses the module.
fn host_rule_diagnostics(
    source: &str,
    options: &CompileOptions,
    hydratable: Option<solid_compile::host::Known<bool>>,
) -> Option<Vec<Diagnostic>> {
    use solid_compile::host::TypeScope;
    let transform = dom_transform(
        options,
        solid_compile::host::Host {
            programs: TypeScope::from_option(options.check_js),
            render: &options.render,
            ..solid_compile::host::Host::default()
        },
    );
    let mut render = transform.render_config();
    if let Some(hydratable) = hydratable {
        render.hydratable = hydratable;
    }
    let transform = solid_compile::TransformOptions {
        host: solid_compile::host::Host {
            render: &render,
            ..transform.host
        },
        ..transform
    };
    let rules = solid_compile::check::recommended();
    solid_kernel::stack::for_source(source, || {
        let allocator = oxc_allocator::Allocator::default();
        let path = transform.filename.unwrap_or("");
        let source_type = solid_syntax::source_type(path).ok()?;
        let mut session = solid_compile::Session::parse(
            &allocator,
            source,
            path,
            source_type,
            transform.analysis(),
        )
        .ok()?;
        let analysis = solid_compile::analyze_for_checks(
            &mut session,
            &solid_compile::AnalyzeOptions::new(&transform),
            &rules,
        )
        .ok()?;
        if !analysis.skipped {
            session.run_checks(&rules);
        }
        Some(
            session
                .all_diagnostics()
                .iter()
                .map(Diagnostic::from)
                .filter(is_rule)
                .collect(),
        )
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
    match std::env::var_os("SOLID_DIFF_CHECKS_INPUTS") {
        Some(dirs) => inputs_under(std::env::split_paths(&dirs)),
        None => Vec::new(),
    }
}

/// The JSX and script files (no declaration file) under each of `dirs`, sorted, each with its
/// key (`<dir's name>/<path under it>`).
fn inputs_under(dirs: impl IntoIterator<Item = std::path::PathBuf>) -> Vec<(String, Input)> {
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
    let mut out = Vec::new();
    for dir in dirs {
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
    let client_path = std::env::var_os(CLIENT_REPORT);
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
    // The hydration passes (`hydration_diagnostics`): a report each, of the same inputs (the
    // corpus only with `SOLID_DIFF_CHECKS_HYDRATION_CORPUS`).
    let hydration_paths = Hydration::ALL.map(|hydration| {
        std::env::var_os(hydration.report_variable()).map(|path| (hydration, path))
    });
    let hydration_corpus = std::env::var_os("SOLID_DIFF_CHECKS_HYDRATION_CORPUS").is_some();
    let mut hydration_reports = [String::new(), String::new()];
    let mut hydration_pass = |key: &str, input: &Input, options: &CompileOptions| {
        if input.in_corpus() && !hydration_corpus {
            return;
        }
        for ((hydration, _), report) in hydration_paths
            .iter()
            .zip(&mut hydration_reports)
            .filter_map(|(pass, report)| Some((pass.as_ref()?, report)))
        {
            match hydration_diagnostics(&input.source, options, *hydration) {
                Some(diagnostics) => {
                    for diagnostic in &diagnostics {
                        report_entry(report, key, &input.source, diagnostic);
                    }
                }
                None => report_unchecked(report, key),
            }
        }
    };
    for input in &inputs {
        let options = compile_options(input);
        client_pass(&input.key(), input, &options);
        hydration_pass(&input.key(), input, &options);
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
        hydration_pass(key, input, &options);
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
    if let Some(path) = std::env::var_os(COMPILE_REPORT) {
        std::fs::write(path, &report).expect("write the report");
    }
    if let Some(path) = &client_path {
        std::fs::write(path, &client).expect("write the client-host report");
    }
    for (pass, report) in hydration_paths.iter().zip(&hydration_reports) {
        if let Some((hydration, path)) = pass {
            std::fs::write(path, report)
                .unwrap_or_else(|error| panic!("write the {hydration:?} report: {error}"));
        }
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

/// The delta gate's extra inputs of this checkout, as `delta-gate.sh` makes them for the
/// `fixtures` and `matrix` sets (`delta-gate.mjs inputs`): `rule-tests/` (the literals of
/// `crates/solid_check/tests`, each as TSX, as TSX under `// @ts-nocheck` and as JSX),
/// `fuzz-fixes/` (`crates/solid_fuzz/fixes`) and `matrix/` (the composition matrix), written
/// under the test's temporary directory in `name`.
fn gate_extra_inputs(name: &str) -> Vec<(String, Input)> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let output = std::process::Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scripts/delta-gate.mjs"
        ))
        .arg("inputs")
        .arg(&dir)
        .arg("fixtures,matrix")
        .arg("--rule-tests")
        .arg(format!("{root}/crates/solid_check/tests"))
        .arg("--fixes")
        .arg(format!("{root}/crates/solid_fuzz/fixes"))
        .output()
        .expect("run node");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    inputs_under(["rule-tests", "fuzz-fixes", "matrix"].map(|set| dir.join(set)))
}

/// The `hydration-unknown` pass's path (`host_rule_diagnostics`), with hydration left as the
/// compile says, is the compile API's `check`: every in-repo input, and every extra input the
/// delta gate checks (the rules' tests, the fuzz fixes, the matrix: [`gate_extra_inputs`],
/// where most hydration-sensitive reports are), reports the same diagnostics (spans, messages,
/// fixes) both ways, or is refused both ways. So that pass differs from the `compile` pass by
/// hydration alone, not by how it checks.
#[test]
fn host_path_is_the_compile_check() {
    let mut checked = BTreeMap::<&str, usize>::new();
    let mut differ = Vec::new();
    let mut compare = |key: &str, input: &Input| {
        let options = compile_options(input);
        let compile = rule_diagnostics(&input.source, &options);
        let host = host_rule_diagnostics(&input.source, &options, None);
        if compile != host {
            differ.push(format!("{key}:\n  compile: {compile:?}\n  host: {host:?}"));
        }
    };
    for input in inputs().iter().filter(|input| !input.in_corpus()) {
        compare(&input.key(), input);
        *checked.entry("in-repo").or_default() += 1;
    }
    let extras = gate_extra_inputs("host-path-extras");
    for (key, input) in &extras {
        compare(key, input);
        *checked.entry(key.split('/').next().unwrap()).or_default() += 1;
    }
    for (set, at_least) in [
        ("in-repo", 100),
        ("rule-tests", 1000),
        ("fuzz-fixes", 10),
        ("matrix", 100),
    ] {
        let count = checked.get(set).copied().unwrap_or(0);
        assert!(count >= at_least, "only {count} {set} inputs: {checked:?}");
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// One pass's report of `source` (`report_entry`, `report_unchecked`), keyed `key`.
fn report_of(key: &str, source: &str, diagnostics: Option<Vec<Diagnostic>>) -> String {
    let mut report = String::new();
    match diagnostics {
        Some(diagnostics) => {
            for diagnostic in &diagnostics {
                report_entry(&mut report, key, source, diagnostic);
            }
        }
        None => report_unchecked(&mut report, key),
    }
    report
}

/// The hydration passes (#364) end to end, on a change only hydration sees: a class built from
/// a piece with two outcomes (the base) becomes one with three (the head), of the same length.
/// `solid/prefer-structured-class` reports both where nothing hydrates (`hydratable: false`,
/// the `compile` pass), so that pass's reports are byte for byte the same on both sides and
/// its section has no row; it reports the head's only there (a hydrating client keeps a class
/// only the server's value held), so the hydration passes lose it. The delta gate's comparison
/// (`delta-gate.mjs diff`) prints the first section exactly as without the hydration passes,
/// then their rows in a section of their own.
#[test]
fn hydration_passes_show_what_only_hydration_changes() {
    const PRELUDE: &str = r#"import { createSignal } from "solid-js";
const [kind, setKind] = createSignal("a");
export const flip = () => setKind("b");
"#;
    let base = format!(
        r#"{PRELUDE}export const El = () => <div class={{`base ${{kind() === "a" ? "x" : kind() === "b" ? "x" : "z"}}`}} />;
"#
    );
    let head = format!(
        r#"{PRELUDE}export const El = () => <div class={{`base ${{kind() === "a" ? "x" : kind() === "b" ? "y" : "z"}}`}} />;
"#
    );
    assert_eq!(base.len(), head.len());
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("delta-gate-hydration");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let key = "fixtures/hydration.tsx";
    const RULE: &str = "solid/prefer-structured-class";
    // Each side's report of each pass, as `rules_over_every_input` writes them.
    let mut files = BTreeMap::new();
    for (side, source) in [("base", &base), ("head", &head)] {
        let path = dir.join(format!("{side}.tsx"));
        std::fs::write(&path, source).unwrap();
        let input = Input {
            path,
            filename: "hydration.tsx".into(),
            source: source.clone(),
            kind: InputKind::Jsx,
        };
        let options = compile_options(&input);
        let compile = rule_diagnostics(source, &options);
        let reported = |diagnostics: &Option<Vec<Diagnostic>>| {
            diagnostics
                .as_ref()
                .expect("checked")
                .iter()
                .filter(|diagnostic| diagnostic.code == RULE)
                .count()
        };
        assert_eq!(reported(&compile), 1, "{side}: the compile pass reports");
        files.insert(("compile", side), report_of(key, source, compile));
        for (hydration, pass) in [
            (Hydration::Unknown, "hydration-unknown"),
            (Hydration::Hydratable, "hydratable"),
        ] {
            let diagnostics = hydration_diagnostics(source, &options, hydration);
            let expected = usize::from(side == "base");
            assert_eq!(reported(&diagnostics), expected, "{side} {pass}");
            files.insert((pass, side), report_of(key, source, diagnostics));
        }
    }
    // The default set: the same reports on both sides, as the gate reads them (the span's
    // first line, `  > …`, is the source's own text, which the comparison ignores).
    let read = |pass: &str, side: &str| {
        files[&(pass, side)]
            .lines()
            .filter(|line| !line.starts_with("  > "))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(read("compile", "base"), read("compile", "head"));
    assert!(files[&("compile", "base")].contains(RULE));
    let path = |pass: &str, side: &str| {
        let path = dir.join(format!("{pass}.{side}.txt"));
        std::fs::write(&path, &files[&(pass, side)]).unwrap();
        path.to_string_lossy().into_owned()
    };
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/delta-gate.mjs");
    let run = |out: &str, hydration: bool| {
        let mut command = std::process::Command::new("node");
        command
            .arg(script)
            .arg("diff")
            .arg(path("compile", "base"))
            .arg(path("compile", "head"))
            .arg(dir.join(out))
            .args(["--sets", "fixtures"]);
        if hydration {
            for pass in ["hydration-unknown", "hydratable"] {
                command
                    .arg(format!("--{pass}-base"))
                    .arg(path(pass, "base"))
                    .arg(format!("--{pass}-head"))
                    .arg(path(pass, "head"));
            }
            command.args(["--hydration-sets", "fixtures"]);
        }
        let output = command.output().expect("run node");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let without = run("without", false);
    let with = run("with", true);
    // The first section: exactly what it is without the hydration passes, on stdout and in
    // its files, with no row.
    assert!(
        with.starts_with(&without),
        "without:\n{without}\nwith:\n{with}"
    );
    assert!(
        without.starts_with("0 changed row(s) over compile (fixtures)."),
        "{without}"
    );
    for suffix in [
        ".md",
        ".tsv",
        ".summary.md",
        ".summary.tsv",
        ".summary.json",
    ] {
        let read = |out: &str| std::fs::read_to_string(dir.join(format!("{out}{suffix}"))).unwrap();
        assert_eq!(read("without"), read("with"), "{suffix}");
    }
    assert!(!dir.join("without.hydration.tsv").exists());
    // The hydration section: the report lost in each pass, and only there.
    let section = &with[without.len()..];
    assert!(section.starts_with("\n### Hydration passes"), "{section}");
    assert!(
        section
            .contains("2 changed row(s) over hydration-unknown (fixtures); hydratable (fixtures)."),
        "{section}"
    );
    let tsv = std::fs::read_to_string(dir.join("with.hydration.tsv")).unwrap();
    let rows: Vec<&str> = tsv.lines().skip(1).collect();
    assert_eq!(rows.len(), 2, "{tsv}");
    for (row, pass) in rows.iter().zip(["hydration-unknown", "hydratable"]) {
        let cells: Vec<&str> = row.split('\t').collect();
        assert_eq!(cells[1], RULE, "{row}");
        assert_eq!(cells[4], "lost report", "{row}");
        assert_eq!(cells[5], pass, "{row}");
        assert!(cells[0].starts_with(key), "{row}");
    }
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
/// be silent, never report where the compile succeeds). The context part (`<Theme.Provider>`)
/// compiles, so it is set apart: reported only in a module that writes `.Provider` and calls
/// `createContext`.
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
    let (mut refused, mut reported, mut otherwise, mut providers) = (0, 0, 0, 0);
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
            // The context part (`<Theme.Provider>` of a local `createContext`) is no compile
            // verdict: Solid 2.0.4 compiles it and throws when the element is created
            // (`rules/removed_api/provider.rs`); it is counted apart, only where it is written.
            let (contexts, found): (Vec<_>, Vec<_>) = found
                .into_iter()
                .filter(|diagnostic| diagnostic.code == "solid/removed-api")
                .partition(|diagnostic| {
                    diagnostic
                        .message
                        .contains(".Provider` is `undefined` in Solid 2")
                });
            if !contexts.is_empty() {
                if source.contains(".Provider") && source.contains("createContext") {
                    providers += contexts.len();
                } else {
                    failures.push(format!(
                        "{} {mode}: a context report with no `.Provider`",
                        input.key()
                    ));
                }
            }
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
        "removed-api: {refused} refusals, {reported} reports, {otherwise} refused otherwise too, \
         {providers} context reports"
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
/// parser makes of it, or a template whose markup holds an attribute that decides its parse,
/// which the compile's validator drops and the rule's layout reads
/// (`solid_html::validate::decided_attributes`: the rule quotes it). The refused templates it
/// leaves out are the ones such an attribute keeps (`annotation-xml`, `font`, `input`, or a
/// value written inside such a tag on the server), the ones under a `@jsx…` pragma naming another runtime than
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
            // The canonical attributes `decided_attributes` writes into the rule's markup.
            let decided = |message: &str| {
                [
                    " encoding=\"text/html\"",
                    " encoding=\"application/xhtml+xml\"",
                    " color=\"\"",
                    " type=\"hidden\"",
                ]
                .iter()
                .any(|attribute| message.contains(attribute))
            };
            for diagnostic in &diagnostics {
                if decided(&diagnostic.message) {
                    reported += 1;
                    continue;
                }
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
                    || html.contains("<font")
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
