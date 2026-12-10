//! Runs one rule on a TSX source, as `solid_compile` does: the facts the JSX transform
//! computes, the default built-ins.

#![allow(dead_code)]

pub mod scaling;

use oxc_allocator::Allocator;
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// A DOM compile's render configuration, with the default server-function directive.
pub fn dom_render() -> RenderConfig {
    RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        server_directive: Known::Known(Some("use server".to_owned())),
        // A project host that read the manifests and found no DOM installer.
        server_installs_dom: Known::Known(false),
        effect_wrapper: Known::Known(true),
        // A compile's own: the static marker and built-ins the analysis reads are the build's
        // (`solid_check`'s `attested`).
        static_marker: Known::Known("@static".to_owned()),
        built_ins: Known::Known(BUILT_INS.iter().map(|name| (*name).to_owned()).collect()),
        ..RenderConfig::UNKNOWN
    }
}

/// [`dom_render`] where a project host read the one Vite config that compiles the module
/// (`RenderConfig::vite_env`): Vite's loaders, Solid's own renderer, the plugin's options as
/// read (dead code, D2: a module that throws at load is sealed under it).
#[allow(dead_code)]
pub fn vite_render() -> RenderConfig {
    RenderConfig {
        vite_env: Known::Known(true),
        ..dom_render()
    }
}

/// `render` attesting the static marker and built-ins `options` analyze with, as a compile's
/// own configuration does (`RenderConfig::static_marker`, `RenderConfig::built_ins`).
pub fn attesting(render: RenderConfig, options: &AnalysisOptions<'_>) -> RenderConfig {
    RenderConfig {
        static_marker: Known::Known(options.static_marker.to_owned()),
        built_ins: Known::Known(options.built_ins.to_vec()),
        ..render
    }
}

pub const BUILT_INS: [&str; 10] = [
    "For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored",
];

/// [`dom_render`] with a host attesting that the output hydrates nothing (`hydratable: false`):
/// for a fix's shape apart from what the server's build and the client's may render apart
/// (`solid/prefer-for`'s #232 (c), tested under [`check`]'s unknown hydration).
#[allow(dead_code)]
pub fn spa_render() -> RenderConfig {
    RenderConfig {
        hydratable: Known::Known(false),
        ..dom_render()
    }
}

/// [`check`] under [`spa_render`].
#[allow(dead_code)]
pub fn check_spa(rule: &str, source: &str) -> Vec<Diagnostic> {
    check_under(rule, source, false, SourceType::tsx(), &spa_render())
}

pub fn check(rule: &str, source: &str) -> Vec<Diagnostic> {
    check_with(rule, source, false)
}

pub fn check_with(rule: &str, source: &str, universal: bool) -> Vec<Diagnostic> {
    check_in(rule, source, universal, SourceType::tsx())
}

/// [`check_with`] on a source of the dialect `dialect` (`SourceType::jsx()`: JavaScript).
#[allow(dead_code)]
pub fn check_in(rule: &str, source: &str, universal: bool, dialect: SourceType) -> Vec<Diagnostic> {
    let render = RenderConfig {
        generate: Known::Known(if universal {
            OutputMode::Universal
        } else {
            OutputMode::Dom
        }),
        ..dom_render()
    };
    check_under(rule, source, universal, dialect, &render)
}

/// [`check_in`] under the host render configuration `render`.
#[allow(dead_code)]
pub fn check_under(
    rule: &str,
    source: &str,
    universal: bool,
    dialect: SourceType,
    render: &RenderConfig,
) -> Vec<Diagnostic> {
    check_hosted(rule, source, universal, dialect, render, false)
}

/// [`check_under`], `test_module` saying whether the host marks the module a test runner's.
pub fn check_hosted(
    rule: &str,
    source: &str,
    universal: bool,
    dialect: SourceType,
    render: &RenderConfig,
    test_module: bool,
) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, dialect)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    // The module is the whole program: what code outside an element may write is this
    // module's own (`solid_check::Outside`; with no program read, anything).
    // Its page holds `#root`: a `render` into it is a mount point ([`mounted`]).
    let mut program = solid_semantic::program::ProgramScan::bare("/app");
    program.page_ids = vec!["root".into()];
    let options = AnalysisOptions {
        built_ins: &built_ins,
        universal,
        host: Host {
            render,
            test_module,
            program: Some(&program),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(rule).expect("a rule");
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    for diagnostic in &diagnostics {
        assert_eq!(diagnostic.code, rule);
    }
    diagnostics
}

/// The source text each diagnostic points at.
pub fn spans<'s>(source: &'s str, diagnostics: &[Diagnostic]) -> Vec<&'s str> {
    diagnostics
        .iter()
        .map(|diagnostic| &source[diagnostic.span.start as usize..diagnostic.span.end as usize])
        .collect()
}

/// `source` with the first suggestion of the only diagnostic applied, which must parse and
/// leave the rule nothing to report at that place.
pub fn fixed(rule: &str, source: &str) -> String {
    let diagnostics = check(rule, source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    fixed_by(rule, source, &diagnostics[0], 0)
}

pub fn fixed_by(rule: &str, source: &str, diagnostic: &Diagnostic, index: usize) -> String {
    let suggestion = diagnostic
        .suggestions
        .get(index)
        .unwrap_or_else(|| panic!("no suggestion {index}: {diagnostic:#?}"));
    let fixed = suggestion.apply(source);
    let after = check(rule, &fixed);
    assert!(
        after.is_empty(),
        "the fix left diagnostics:\n{fixed}\n{after:#?}"
    );
    fixed
}

pub fn assert_none(rule: &str, source: &str) {
    let diagnostics = check(rule, source);
    assert!(diagnostics.is_empty(), "{source}\n{diagnostics:#?}");
}

/// `rule` on `source` with the type layer answering each question with `answer(ask, token)`
/// (the source text at the question's span): the canned answers of a type oracle.
pub fn check_typed(
    rule: &str,
    source: &str,
    answer: impl Fn(solid_check::types::Ask, &str) -> solid_check::types::Answer,
) -> (Vec<Diagnostic>, Vec<solid_check::types::Pending>) {
    check_typed_as(rule, source, SourceType::tsx(), answer)
}

/// [`check_typed`] on a source of the dialect `dialect` (`SourceType::jsx()`: JavaScript).
pub fn check_typed_as(
    rule: &str,
    source: &str,
    dialect: SourceType,
    answer: impl Fn(solid_check::types::Ask, &str) -> solid_check::types::Answer,
) -> (Vec<Diagnostic>, Vec<solid_check::types::Pending>) {
    check_typed_under(rule, source, dialect, dom_render(), answer)
}

/// [`check_typed_as`] under the host render configuration `render`.
#[allow(dead_code)]
pub fn check_typed_under(
    rule: &str,
    source: &str,
    dialect: SourceType,
    render: RenderConfig,
    answer: impl Fn(solid_check::types::Ask, &str) -> solid_check::types::Answer,
) -> (Vec<Diagnostic>, Vec<solid_check::types::Pending>) {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, dialect)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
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
    let check = solid_check::rule(rule).expect("a rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    let mut diagnostics = checked.diagnostics;
    for case in &checked.pending {
        diagnostics.extend(
            case.resolve(|question| {
                answer(
                    question.ask,
                    &source[question.span.start as usize..question.span.end as usize],
                )
            })
            .iter()
            .cloned(),
        );
    }
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    (diagnostics, checked.pending)
}

/// The question tokens that name an import ([`solid_check::types::ImportedToken`]) as `rule`
/// records them in `source`: `(token text, specifier, imported)`.
pub fn imported_tokens(rule: &str, source: &str) -> Vec<(String, String, String)> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let render = dom_render();
    let options = AnalysisOptions {
        built_ins: &built_ins,
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(rule).expect("a rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    checked
        .imported
        .into_iter()
        .map(|found| {
            (
                source[found.token.start as usize..found.token.end as usize].to_owned(),
                found.specifier,
                found.imported,
            )
        })
        .collect()
}

/// A module parsed and analyzed once (its allocator and source leaked for the life of the
/// test), so that a scaling test counts one rule's own work ([`Analyzed::run`]) and not the
/// parse or the facts (`scaling::assert_linear`'s `prepare`).
pub struct Analyzed {
    pub source: &'static str,
    pub module: solid_syntax::Module<'static>,
    pub facts: solid_semantic::Facts,
    pub options: AnalysisOptions<'static>,
}

impl Analyzed {
    pub fn new(source: String, source_type: SourceType, options: AnalysisOptions<'static>) -> Self {
        let allocator: &'static Allocator = Box::leak(Box::default());
        let source: &'static str = Box::leak(source.into_boxed_str());
        let module = solid_syntax::parse_source(allocator, source, source_type)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        Self {
            source,
            module,
            facts,
            options,
        }
    }

    /// `rule` alone, as a warning.
    pub fn run(&self, rule: &str) -> Vec<Diagnostic> {
        let check = solid_check::rule(rule).expect("a rule");
        solid_check::run(
            &self.module,
            &self.facts,
            None,
            &self.options,
            &[solid_check::RuleSetting::new(check, Severity::Warning)],
        )
    }
}

/// The options [`check`] analyzes with (a DOM compile's host, the default built-ins), leaked
/// for [`Analyzed`].
pub fn dom_options() -> AnalysisOptions<'static> {
    let built_ins: &'static [String] =
        Box::leak(BUILT_INS.iter().map(|name| (*name).to_owned()).collect());
    let render: &'static RenderConfig = Box::leak(Box::new(dom_render()));
    AnalysisOptions {
        built_ins,
        host: Host {
            render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    }
}

/// `source` followed by an exported array of every value binding its imports declare.
pub fn with_uses(source: &str, source_type: SourceType) -> String {
    use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let mut names = Vec::new();
    for statement in &module.program.body {
        let Statement::ImportDeclaration(declaration) = statement else {
            continue;
        };
        if declaration.import_kind.is_type() {
            continue;
        }
        for specifier in declaration.specifiers.iter().flatten() {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier)
                    if !specifier.import_kind.is_type() =>
                {
                    names.push(specifier.local.name.as_str());
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => {
                    names.push(specifier.local.name.as_str());
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
                    names.push(specifier.local.name.as_str());
                }
                ImportDeclarationSpecifier::ImportSpecifier(_) => {}
            }
        }
    }
    format!("{source}\nexport const __used = [{}];\n", names.join(", "))
}

/// `source` with its last JSX binding (`let el = <… />`, `const a = <… />`) rendered into the
/// page's `#root` instead (`render` of `@solidjs/web`): an element placed in a page, which a
/// report base (main) never made needs (review 7 B7).
#[allow(dead_code)]
pub fn mounted(source: &str) -> String {
    let at = ["let el = ", "const a = ", "export const a = "]
        .iter()
        .filter_map(|binding| source.rfind(binding).map(|at| (at, binding.len())))
        .max()
        .expect("a JSX binding");
    let (head, rest) = source.split_at(at.0);
    let jsx = rest[at.1..].trim_end().trim_end_matches(';');
    let (pragma, head) = match head.strip_prefix("// @ts-nocheck\n") {
        Some(head) => ("// @ts-nocheck\n", head),
        None => ("", head),
    };
    format!(
        "{pragma}import {{ render }} from \"@solidjs/web\";\n{head}render(() => {jsx}, document.getElementById(\"root\"));\n"
    )
}
