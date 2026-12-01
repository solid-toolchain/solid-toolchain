mod support;
use support::*;

const RULE: &str = "solid/no-react-specific-props";

#[test]
fn class_name_and_html_for() {
    let source = r#"const a = <label className="field" htmlFor="name">Name</label>;"#;
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        [r#"className="field""#, r#"htmlFor="name""#]
    );
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.to_owned(), |code, diagnostic| {
            diagnostic.suggestions[0].apply(&code)
        });
    assert_eq!(
        fixed,
        r#"const a = <label class="field" for="name">Name</label>;"#
    );
    assert_none(RULE, &fixed);
}

#[test]
fn both_spelled_no_fix() {
    let source = r#"const a = <div class="a" className="b" />;"#;
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn key() {
    let source = "const a = <For each={rows}>{(row) => <li key={row.id}>{row.name}</li>}</For>;";
    assert_eq!(
        fixed(RULE, source),
        "const a = <For each={rows}>{(row) => <li>{row.name}</li>}</For>;"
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
        assert_none(RULE, source);
    }
    // A universal renderer decides what its elements' props mean.
    let source = r#"const a = <mesh className="x" key="k" />;"#;
    assert!(check_with(RULE, source, true).is_empty());
    assert_eq!(check_with(RULE, source, false).len(), 2);
}
