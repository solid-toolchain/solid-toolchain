//! The dead-path mutation harness (`support/dead_paths.rs`) over every rule that declares
//! `Needs::executes`: each reporting literal of its tests, its reported statement moved where
//! it never runs, leaves it silent there.

#[path = "support/dead_paths.rs"]
mod dead_paths;
mod support;

use oxc_allocator::Allocator;
use solid_check::types::TypeScope;
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::Redirected;
use solid_semantic::host::{AskRedirects, Build, Host, RenderConfig};

/// The rule on `source` (TSX) in a DOM compile of the client build, in a file no checking
/// program holds (so a rule gated on TypeScript's checks reports at once), with a resolver that
/// redirects no Solid specifier: the widest of the flagged rules' own tests' hosts.
fn hosted(rule: &str, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    // JavaScript where it parses as such (TypeScript's checks never hold a `.jsx` file no
    // program names), TypeScript otherwise.
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx())
        .or_else(|_| solid_syntax::parse_source(&allocator, source, SourceType::tsx()))
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let render = RenderConfig {
        build: Ok(Build::Client),
        ..support::dom_render()
    };
    let built_ins: Vec<String> = support::BUILT_INS
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    // The host's resolver: no Solid specifier redirected.
    let redirects = || Redirected::NONE;
    let options = AnalysisOptions {
        built_ins: &built_ins,
        host: Host {
            render: &render,
            programs: TypeScope::Unchecked,
            ask_redirects: Some(AskRedirects(&redirects)),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(rule).expect("a rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

/// The harness over `rule`, by its test file (`None` where it has none).
fn tally(rule: &str) -> Option<dead_paths::Tally> {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(format!(
            "{}.rs",
            rule.strip_prefix("solid/").unwrap().replace('-', "_")
        ));
    let tests = std::fs::read_to_string(&file).ok()?;
    let both =
        |rule: &str, source: &str| [support::check(rule, source), hosted(rule, source)].concat();
    Some(dead_paths::run(rule, &tests, &both, &|rule, source| {
        solid_check::unfiltered(|| both(rule, source))
    }))
}

fn line(rule: &str, tally: &dead_paths::Tally) -> String {
    format!(
        "{rule}: {} reporting literals, {} mutants ({} not parsing; the rule's own logic still \
         reports in {}), {} reported as shipped",
        tally.reporting,
        tally.mutants,
        tally.skipped,
        tally.live,
        tally.failures.len()
    )
}

/// The rules that declare `Needs::executes`, in registry order.
fn flagged() -> Vec<&'static str> {
    solid_check::REGISTRY
        .iter()
        .filter(|meta| meta.check.needs().executes_build().is_some())
        .map(|meta| meta.check.rule())
        .collect()
}

/// The flagged rules run in [`SHARDS`] tests (rule `i` in shard `i % SHARDS`), so the test
/// runner spreads them across cores; together they cover every flagged rule.
const SHARDS: usize = 6;

/// Every rule of `shard` that declares `Needs::executes`: silent on every dead-path mutant.
fn flagged_rules_are_silent_on_dead_paths(shard: usize) {
    let mut failures = Vec::new();
    for (index, rule) in flagged().into_iter().enumerate() {
        if index % SHARDS != shard {
            continue;
        }
        let tally = tally(rule).unwrap_or_else(|| panic!("{rule}: no test file"));
        eprintln!("{}", line(rule, &tally));
        failures.extend(
            tally
                .failures
                .into_iter()
                .map(|failure| format!("{rule}:\n{failure}")),
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The shards' guard: some rule declares `Needs::executes` (else every shard passes on nothing).
#[test]
fn flagged_rules_exist() {
    assert!(!flagged().is_empty(), "no rule declares Needs::executes");
}

macro_rules! shards {
    ($($name:ident = $shard:literal),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                flagged_rules_are_silent_on_dead_paths($shard);
            }
        )*
        /// Every shard index has its test.
        #[test]
        fn every_shard_has_a_test() {
            assert_eq!([$($shard),*], std::array::from_fn::<usize, SHARDS, _>(|i| i));
        }
    };
}

shards! {
    flagged_rules_are_silent_on_dead_paths_0 = 0,
    flagged_rules_are_silent_on_dead_paths_1 = 1,
    flagged_rules_are_silent_on_dead_paths_2 = 2,
    flagged_rules_are_silent_on_dead_paths_3 = 3,
    flagged_rules_are_silent_on_dead_paths_4 = 4,
    flagged_rules_are_silent_on_dead_paths_5 = 5,
}

/// Every other rule, report only: how many dead-path mutants each still reports in (what is
/// left of this class of false report). Never fails, unless a rule panics on a mutant.
/// Ignored in the debug runs (ten minutes of CI's four cores there): the nightly
/// workflow (.github/workflows/nightly.yml) runs it in the release build, the report in its summary;
/// locally `cargo nextest run --release -p solid_check --test dead_paths --run-ignored only
/// --no-capture`.
#[test]
#[ignore = "report only, minutes in a debug build: run in release (nightly.yml)"]
fn unflagged_rules_on_dead_paths() {
    for meta in solid_check::REGISTRY {
        let rule = meta.check.rule();
        if meta.check.needs().executes_build().is_some() {
            continue;
        }
        match tally(rule) {
            Some(tally) => eprintln!("{}", line(rule, &tally)),
            None => eprintln!("{rule}: no test file"),
        }
    }
}

/// A test rule that declares `Needs::executes` and reports every `mark()` (its text), on any
/// path: the harness's own check (review of #F1, N2). No-write's own logic is already silent
/// on its mutants, so a harness that never fails would pass it too; this one's logic reports
/// in every mutant.
struct Marks;

impl solid_check::Check for Marks {
    fn rule(&self) -> &'static str {
        "test/marks"
    }
    fn description(&self) -> &'static str {
        "each mark() call"
    }
    fn needs(&self) -> solid_semantic::Needs {
        solid_semantic::Needs::executes(Build::Client)
    }
    fn run(&self, cx: &mut solid_check::CheckCx<'_, '_>) {
        let source = cx.source().to_owned();
        for (start, _) in source.match_indices("mark()") {
            let span = oxc_span::Span::new(start as u32, start as u32 + 6);
            cx.report(span, "a mark", Vec::new());
        }
    }
}

/// The literals the harness reads for [`Marks`]: written as a rule's tests are.
const MARKS_TESTS: &str = r#"
    "const mark = () => 1;\nmark();\nexport {};",
    "const mark = () => 1;\nexport function App() { mark(); return <p />; }",
    "const mark = () => 1;\nfunction Row() { mark(); return null; }\nexport function App() { return <div><Row /></div>; }",
    "const mark = () => 1;\nexport function App() { const x = mark(); return <p />; }",
"#;

fn marks(source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(&Marks, Severity::Warning)],
    )
}

/// The harness passes a rule whose filter works, and fails it with the filter off: with the
/// shipped check replaced by the rule's own logic (`solid_check::unfiltered`), every mutant
/// the reference reports in is a failure.
#[test]
fn the_harness_fails_a_disabled_filter() {
    let unfiltered = |_: &str, source: &str| solid_check::unfiltered(|| marks(source));
    let shipped = dead_paths::run(
        "test/marks",
        MARKS_TESTS,
        &|_, source| marks(source),
        &unfiltered,
    );
    eprintln!("{}", line("test/marks (filter on)", &shipped));
    assert_eq!(shipped.reporting, 4, "{shipped:?}");
    assert!(
        shipped.live > 0,
        "the reference reports in no mutant: {shipped:?}"
    );
    assert!(
        shipped.failures.is_empty(),
        "{}",
        shipped.failures.join("\n\n")
    );
    // Not silence everywhere: the filtered rule still reports each original, where it runs.
    for literal in dead_paths::literals(MARKS_TESTS) {
        assert_eq!(marks(&literal).len(), 1, "{literal}");
    }
    let disabled = dead_paths::run("test/marks", MARKS_TESTS, &unfiltered, &unfiltered);
    eprintln!("{}", line("test/marks (filter off)", &disabled));
    assert_eq!(disabled.failures.len(), disabled.live, "{disabled:?}");
    assert!(
        !disabled.failures.is_empty(),
        "the harness passed a disabled filter"
    );
}
