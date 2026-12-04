mod support;
use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, TypeScope};
use support::*;

const RULE: &str = "solid/no-react-specific-props";

/// A file TypeScript does not check: `support::check` parses TSX, which TypeScript checks
/// unless the file says otherwise.
const NOCHECK: &str = "// @ts-nocheck\n";

fn unchecked(source: &str) -> String {
    format!("{NOCHECK}{source}")
}

/// The rule on `source` parsed as `source_type`, compiled for the DOM, under the host's
/// knowledge of the programs that hold it (`programs`), with no type layer.
fn check_as(source: &str, source_type: SourceType, programs: TypeScope) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let render = dom_render();
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            programs,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("a rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

#[test]
fn class_name_and_html_for() {
    let source = unchecked(r#"const a = <label className="field" htmlFor="name">Name</label>;"#);
    let diagnostics = check(RULE, &source);
    assert_eq!(
        spans(&source, &diagnostics),
        [r#"className="field""#, r#"htmlFor="name""#]
    );
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.clone(), |code, diagnostic| {
            diagnostic.suggestions[0].apply(&code)
        });
    assert_eq!(
        fixed,
        unchecked(r#"const a = <label class="field" for="name">Name</label>;"#)
    );
    assert_none(RULE, &fixed);
}

#[test]
fn both_spelled_no_fix() {
    let source = unchecked(r#"const a = <div class="a" className="b" />;"#);
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn key() {
    let source =
        unchecked("const a = <For each={rows}>{(row) => <li key={row.id}>{row.name}</li>}</For>;");
    assert_eq!(
        fixed(RULE, &source),
        unchecked("const a = <For each={rows}>{(row) => <li>{row.name}</li>}</For>;")
    );
}

#[test]
fn not_reported() {
    for source in [
        // Components take whatever props they declare.
        r#"const a = <Button className="x" htmlFor="y" key="z" />;"#,
        r#"const a = <ui.Button className="x" />;"#,
        // Solid's own names.
        r#"const a = <label class="x" for="y" />;"#,
    ] {
        assert_none(RULE, &unchecked(source));
    }
    // A universal renderer decides what its elements' props mean.
    let source = unchecked(r#"const a = <mesh className="x" key="k" />;"#);
    assert!(check_with(RULE, &source, true).is_empty());
    assert_eq!(check_with(RULE, &source, false).len(), 2);
}

/// L4 (facts-gaps): in a file TypeScript checks, `tsc` already reports TS2322 on each of these
/// (Solid 2.0.4's JSX types declare none of them): not reported again.
#[test]
fn not_where_typescript_reports_them() {
    let source = r#"const a = <div className="x" key="k"><label htmlFor="i">l</label></div>;"#;
    // No type layer: TypeScript may report them, so nothing.
    assert_none(RULE, source);
    // The type layer says TypeScript rejects each attribute: nothing.
    let (diagnostics, pending) = check_typed(RULE, source, |ask, _| {
        assert_eq!(ask, Ask::rejected(&[2322]).unwrap());
        Answer::Yes
    });
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    assert_eq!(pending.len(), 3);
    // `tsc` reports the first undeclared attribute of an element alone: `key` beside
    // `className` gets no TS2322 of its own, so it is reported.
    let (diagnostics, _) = check_typed(RULE, source, |_, token| {
        if token.starts_with("key") {
            Answer::No
        } else {
            Answer::Yes
        }
    });
    assert_eq!(spans(source, &diagnostics), [r#"key="k""#]);
    assert_eq!(diagnostics[0].suggestions.len(), 1);
    // Where TypeScript accepts them (a project's own JSX types): reported, with the fixes.
    let (diagnostics, _) = check_typed(RULE, source, |_, _| Answer::No);
    assert_eq!(
        spans(source, &diagnostics),
        [r#"className="x""#, r#"key="k""#, r#"htmlFor="i""#]
    );
    // An unknown answer: nothing.
    let (diagnostics, _) = check_typed(RULE, source, |_, _| Answer::Unknown);
    assert!(diagnostics.is_empty());
}

/// Files TypeScript does not check keep their reports, unasked.
#[test]
fn reported_where_typescript_does_not_check() {
    let source = r#"const a = <div className="x" />;"#;
    // An unchecked `.jsx` (no checking program holds it).
    assert_eq!(
        check_as(source, SourceType::jsx(), TypeScope::Unchecked).len(),
        1
    );
    // A checked one: TypeScript's to report.
    assert!(check_as(source, SourceType::jsx(), TypeScope::Checked).is_empty());
    // `// @ts-nocheck` in a `.tsx`.
    assert_eq!(
        check_as(&unchecked(source), SourceType::tsx(), TypeScope::Checked).len(),
        1
    );
    let (diagnostics, pending) = check_typed(RULE, &unchecked(source), |_, _| {
        panic!("asked in an unchecked file")
    });
    assert!(pending.is_empty());
    assert_eq!(diagnostics.len(), 1);
}
