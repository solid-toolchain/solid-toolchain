//! The recall map's runner (`scripts/recall-map/`): checks every seeded file under
//! `RECALL_MAP_INPUTS` in three passes and writes one line per (file, pass, rule) reported to
//! `RECALL_MAP_REPORT`: `dom` (the compile API's `check`, DOM, `serverDirective: "use server"`),
//! `client` (checks.rs's client-host pass: client build, Vite attested, no DOM shim, Solid
//! specifiers not redirected) and `ssr` (the compile API's `check`, SSR). Measurement only:
//! ignored unless `RECALL_MAP_INPUTS` is set.

use std::fmt::Write as _;

use solid_diff::{Input, InputKind};
use solidjs_compiler::{CheckOptions, CompileOptions, Diagnostic, Generate, check, check_rules};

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
fn line_column(source: &str, offset: u32) -> (usize, usize) {
    let before = &source[..offset as usize];
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |index| index + 1) + 1;
    (line, column)
}

/// The JSX and script files (no declaration file) under each directory of
/// `RECALL_MAP_INPUTS`, sorted, each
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
    let Some(dirs) = std::env::var_os("RECALL_MAP_INPUTS") else {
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
fn recall_map() {
    let Some(out) = std::env::var_os("RECALL_MAP_REPORT") else {
        return;
    };
    let mut report = String::new();
    for (key, input) in extra_inputs() {
        let base = CompileOptions {
            server_directive: Some("use server".to_owned()),
            ..compile_options(&input)
        };
        let ssr = CompileOptions {
            generate: Generate::Ssr,
            ..base.clone()
        };
        let passes = [
            ("dom", rule_diagnostics(&input.source, &base)),
            (
                "client",
                client_host_diagnostics(&key, &input.source, &base),
            ),
            ("ssr", rule_diagnostics(&input.source, &ssr)),
        ];
        for (pass, diagnostics) in passes {
            match diagnostics {
                None => {
                    let _ = writeln!(report, "{key}\t{pass}\t(unchecked)\t0\t0\t0\t");
                }
                Some(diagnostics) => {
                    for diagnostic in diagnostics {
                        let (line, _) = line_column(&input.source, diagnostic.start);
                        let _ = writeln!(
                            report,
                            "{key}\t{pass}\t{}\t{}\t{}\t{line}\t{}",
                            diagnostic.code,
                            diagnostic.start,
                            diagnostic.end,
                            diagnostic.message.replace(['\n', '\t'], " ")
                        );
                    }
                }
            }
        }
    }
    std::fs::write(out, report).expect("write the recall-map report");
}
