//! The per-file analysis session (ARCHITECTURE.md D1): each slot is computed once per
//! generation of the tree, a request for more facts grows the slot, every way of changing
//! the tree ends the generation's analysis, and a stage that changed nothing hands its scoping
//! to the next generation.

use oxc_allocator::Allocator;
use solid_compile::{AnalysisOptions, Session};
use solid_kernel::SourceType;
use solid_passes::{Jsx, Lazy, Pass, SourceNames};
use solid_semantic::Needs;

const SOURCE: &str = "import { createSignal, lazy } from \"solid-js\";\n\
                      const [count] = createSignal(0);\n\
                      const Page = lazy(() => import(\"./page\"));\n\
                      export const App = () => <div>{count()}<Page /></div>;\n";

fn session(allocator: &Allocator) -> Session<'_, 'static> {
    Session::parse(
        allocator,
        SOURCE,
        "app.tsx",
        SourceType::tsx(),
        AnalysisOptions::default(),
    )
    .expect("parses")
}

#[test]
fn a_slot_is_computed_once_per_generation() {
    let allocator = Allocator::default();
    let mut session = session(&allocator);
    let first: *const _ = session.facts(Needs::JSX);
    let second: *const _ = session.facts(Needs::JSX);
    assert!(std::ptr::eq(first, second), "the facts were recomputed");
    let plans: *const _ = session.analyze_jsx(Jsx::NEEDS).expect("plans").plans;
    let again: *const _ = session.analyze_jsx(Jsx::NEEDS).expect("plans").plans;
    assert!(std::ptr::eq(plans, again), "the plans were rebuilt");
    assert_eq!(session.generation(), 0);
}

#[test]
fn a_request_for_more_facts_grows_the_slot() {
    let allocator = Allocator::default();
    let mut session = session(&allocator);
    let symbols = session.scoping().symbols_len();
    session.facts(Needs::LAZY);
    let facts = session.facts(Needs::JSX);
    // Both requests are answered, on the scopes built first.
    assert_eq!(facts.lazy().0.len(), 1);
    assert!(!facts.jsx().is_empty());
    assert_eq!(facts.scoping.symbols_len(), symbols);
}

#[test]
fn passes_end_the_generation() {
    let allocator = Allocator::default();
    let mut session = session(&allocator);
    session.facts(Needs::JSX);
    let run = session
        .run_passes(&[&SourceNames {
            location_base: Some("app.tsx"),
        }])
        .expect("names the signal");
    assert!(run.changed);
    assert_eq!(session.generation(), 1);
    assert!(session.computed_facts().is_none());
    assert!(session.computed_plans().is_none());
    // The next request analyzes the tree the pass left; positions still read the source.
    session.facts(Needs::JSX | Needs::LAZY);
    assert_eq!(
        session.line_column(SOURCE.find("const [").unwrap() as u32),
        (2, 0)
    );
    // No passes, no new generation.
    session.run_passes(&[]).expect("nothing to run");
    assert_eq!(session.generation(), 1);
    assert!(session.computed_facts().is_some());
}

#[test]
fn any_edit_ends_the_generation() {
    let allocator = Allocator::default();
    let mut session = session(&allocator);
    session.analyze_jsx(Jsx::NEEDS).expect("plans");
    session.module_mut();
    assert_eq!(session.generation(), 1);
    assert!(session.computed_facts().is_none());
    assert!(session.computed_plans().is_none());
    // The consumed session hands over the analysis of the generation it ended in.
    session
        .analyze_jsx(Jsx::NEEDS | Lazy.needs())
        .expect("plans");
    let parts = session.into_parts();
    assert!(parts.facts.is_some() && parts.plans.is_some());
}

#[test]
fn analysis_errors_come_from_the_precheck() {
    let allocator = Allocator::default();
    let mut session = Session::parse(
        &allocator,
        "function f() { export const x = 1; }\nconst v = <div />;",
        "a.tsx",
        SourceType::tsx(),
        AnalysisOptions::default(),
    )
    .expect("parses");
    let error = session.analyze_jsx(Jsx::NEEDS).expect_err("not JavaScript");
    assert_eq!(error.code, "solid/module-declaration-position");
    // A failed precheck computes nothing.
    assert!(session.computed_facts().is_none());
}

const SOURCE_WITHOUT_LAZY: &str = "const a = 1;\nexport const App = () => <div title={a} />;\n";

#[test]
fn a_stage_that_changes_nothing_keeps_the_scoping() {
    let allocator = Allocator::default();
    let mut session = Session::parse(
        &allocator,
        SOURCE_WITHOUT_LAZY,
        "app.tsx",
        SourceType::tsx(),
        AnalysisOptions::default(),
    )
    .expect("parses");
    // No `lazy()` call: the pass changes nothing.
    let run = session.run_passes(&[&Lazy]).expect("runs");
    assert!(!run.changed);
    assert_eq!(session.generation(), 1);
    assert!(session.computed_facts().is_none());
    // `=` then `<` without an attribute value to rewrite: nothing changes either.
    assert!(!session.edit(|allocator, module| {
        solid_syntax::normalize_jsx_attribute_values(allocator, &mut module.program)
    }));
    assert_eq!(session.generation(), 2);
    // The JSX analysis takes over the scoping the pass read; the facts it computes on it are
    // the ones a fresh session computes.
    let facts = format!(
        "{:?}",
        session.analyze_jsx(Jsx::NEEDS).expect("plans").facts.jsx()
    );
    assert_eq!(session.scoping_builds(), 1);
    let mut fresh = Session::parse(
        &allocator,
        SOURCE_WITHOUT_LAZY,
        "app.tsx",
        SourceType::tsx(),
        AnalysisOptions::default(),
    )
    .expect("parses");
    let expected = format!(
        "{:?}",
        fresh.analyze_jsx(Jsx::NEEDS).expect("plans").facts.jsx()
    );
    assert_eq!(facts, expected);
}

#[test]
fn a_stage_that_changes_the_tree_builds_the_scoping_again() {
    let allocator = Allocator::default();
    let mut session = session(&allocator);
    session.scoping();
    assert!(session.run_passes(&[&Lazy]).expect("runs").changed);
    session.scoping();
    assert_eq!(session.scoping_builds(), 2);
    assert!(session.edit(|_, module| {
        module.program.body.pop();
        true
    }));
    session.scoping();
    assert_eq!(session.scoping_builds(), 3);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "an edit that reported no change changed the tree")]
fn an_edit_that_hides_a_change_fails_in_debug_builds() {
    let allocator = Allocator::default();
    let mut session = session(&allocator);
    session.scoping();
    session.edit(|_, module| {
        module.program.body.pop();
        false
    });
}
