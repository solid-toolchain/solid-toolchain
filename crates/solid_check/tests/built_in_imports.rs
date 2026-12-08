//! A fix that writes one of Solid's control-flow components (`components-return-once`'s
//! `<Show>`, `<Switch>`/`<Match>`; `prefer-for`'s `<For>`) writes it under a name that resolves
//! to Solid's export, and imports it in the same suggestion when the file does not: the compiler
//! imports an unbound built-in itself, TypeScript does not (`TS2304: Cannot find name 'Show'`).
mod support;
use solid_kernel::{Diagnostic, SourceType};
use support::*;

const RETURN_ONCE: &str = "solid/components-return-once";
const PREFER_FOR: &str = "solid/prefer-for";

/// A component returning `props.on ? <i /> : <b />` after `imports`.
fn ternary(imports: &str) -> String {
    format!("{imports}export function A(props) {{ return props.on ? <i /> : <b />; }}")
}

/// `<Show>` written as `tag` for [`ternary`].
fn show(tag: &str) -> String {
    format!(
        "export function A(props) {{ return <{tag} when={{props.on}} fallback={{<b />}}><i /></{tag}>; }}"
    )
}

/// The first fix of the one diagnostic `rule` makes on `source`, applied (which leaves nothing
/// to report).
fn first_fix(rule: &str, source: &str) -> String {
    let diagnostics = check(rule, source);
    assert_eq!(diagnostics.len(), 1, "{source}\n{diagnostics:#?}");
    fixed_by(rule, source, &diagnostics[0], 0)
}

fn show_offered(diagnostics: &[Diagnostic]) -> bool {
    diagnostics[0]
        .suggestions
        .iter()
        .any(|suggestion| suggestion.message.contains("<Show>"))
}

#[test]
fn already_imported_adds_nothing() {
    for imports in [
        "import { Show } from 'solid-js';\n",
        "import { Show } from \"@solidjs/web\";\n",
        "import { createSignal, Show } from 'solid-js';\n",
    ] {
        let source = ternary(imports);
        let diagnostics = check(RETURN_ONCE, &source);
        assert_eq!(diagnostics[0].suggestions[0].edits.len(), 1, "{source}");
        assert_eq!(
            first_fix(RETURN_ONCE, &source),
            format!("{imports}{}", show("Show"))
        );
    }
}

#[test]
fn imported_under_another_name_writes_that_name() {
    let imports = "import { Show as When } from 'solid-js';\n";
    assert_eq!(
        first_fix(RETURN_ONCE, &ternary(imports)),
        format!("{imports}{}", show("When"))
    );
    let imports = "import { For as Each } from 'solid-js';\n";
    let source = format!(
        "{imports}export function A(props) {{ return <ul>{{Array.from(props.rows).map((n) => <li>{{typeof n === \"number\" && n}}</li>)}}</ul>; }}"
    );
    // Under a host attesting no hydration: a prop's list is not proven the same in both
    // builds (#232 (c)).
    let diagnostics = check_spa(PREFER_FOR, &source);
    assert_eq!(diagnostics.len(), 1, "{source}");
    assert_eq!(
        diagnostics[0].suggestions[0].apply(&source),
        format!(
            "{imports}export function A(props) {{ return <ul><Each each={{Array.from(props.rows)}}>{{(n) => <li>{{typeof n === \"number\" && n}}</li>}}</Each></ul>; }}"
        )
    );
    // An alias spelled as an element (`<show>`) is no component: `Show` is imported as well.
    let imports = "import { Show as show } from 'solid-js';\n";
    assert_eq!(
        first_fix(RETURN_ONCE, &ternary(imports)),
        format!(
            "import {{ Show as show, Show }} from 'solid-js';\n{}",
            show("Show")
        )
    );
    // An alias a local shadows at the tag is not visible there.
    let source = "import { Show as When } from 'solid-js';\nexport function A(props) { const When = props.w; return props.on ? <i /> : <b />; }";
    assert_eq!(
        first_fix(RETURN_ONCE, source),
        "import { Show as When, Show } from 'solid-js';\nexport function A(props) { const When = props.w; return <Show when={props.on} fallback={<b />}><i /></Show>; }"
    );
}

#[test]
fn a_name_taken_withholds_the_fix() {
    for source in [
        // Bound to something else at the tag.
        ternary("import { Show } from './ui';\n"),
        "export function A(props) { const Show = props.show; return props.on ? <i /> : <b />; }"
            .to_owned(),
        // A type of that name at the top level: the import would redeclare it.
        ternary("import type { Show } from 'solid-js';\n"),
        ternary("type Show = { on: boolean };\n"),
        ternary("interface Show { on: boolean }\n"),
    ] {
        let diagnostics = check(RETURN_ONCE, &source);
        assert!(!show_offered(&diagnostics), "{source}\n{diagnostics:#?}");
        // The fragment is still offered.
        assert_eq!(diagnostics[0].suggestions.len(), 1, "{source}");
    }
    // A type-only import of `Show` does not bring the value into scope either way.
    let source = ternary("import { type Show } from 'solid-js';\n");
    assert!(!show_offered(&check(RETURN_ONCE, &source)), "{source}");
}

#[test]
fn joins_the_files_solid_import() {
    for (imports, joined) in [
        (
            "import { createSignal } from 'solid-js';\n",
            "import { createSignal, Show } from 'solid-js';\n",
        ),
        // A trailing comma, a type specifier, a default import before the braces.
        (
            "import {\n  createSignal,\n  type JSX,\n} from \"solid-js\";\n",
            "import {\n  createSignal,\n  type JSX, Show,\n} from \"solid-js\";\n",
        ),
        (
            "import solid, { createSignal } from 'solid-js';\n",
            "import solid, { createSignal, Show } from 'solid-js';\n",
        ),
        // `@solidjs/web` re-exports Solid's control flow: the file's module is kept.
        (
            "import { render } from '@solidjs/web';\n",
            "import { render, Show } from '@solidjs/web';\n",
        ),
        // `solid-js` first when the file imports both.
        (
            "import { render } from '@solidjs/web';\nimport { createSignal } from 'solid-js';\n",
            "import { render } from '@solidjs/web';\nimport { createSignal, Show } from 'solid-js';\n",
        ),
    ] {
        assert_eq!(
            first_fix(RETURN_ONCE, &ternary(imports)),
            format!("{joined}{}", show("Show")),
            "{imports}"
        );
    }
}

#[test]
fn a_new_declaration_after_the_last_import() {
    for (imports, with) in [
        (
            "import { a } from './a';\nimport b from './b';\n",
            "import { a } from './a';\nimport b from './b';\nimport { Show } from 'solid-js';\n",
        ),
        // The file's quotes and semicolons.
        (
            "import { a } from \"./a\"\n",
            "import { a } from \"./a\"\nimport { Show } from \"solid-js\"\n",
        ),
        // Comments on its line stay on it.
        (
            "import { a } from './a'; // eslint-disable-line\n",
            "import { a } from './a'; // eslint-disable-line\nimport { Show } from 'solid-js';\n",
        ),
        // A declaration of the module without braces, or with a comment inside them.
        (
            "import * as solid from 'solid-js';\n",
            "import * as solid from 'solid-js';\nimport { Show } from 'solid-js';\n",
        ),
        (
            "import { createSignal /* the one */ } from 'solid-js';\n",
            "import { createSignal /* the one */ } from 'solid-js';\nimport { Show } from 'solid-js';\n",
        ),
        // Line ends as written.
        (
            "import { a } from './a';\r\n",
            "import { a } from './a';\r\nimport { Show } from 'solid-js';\r\n",
        ),
    ] {
        assert_eq!(
            first_fix(RETURN_ONCE, &ternary(imports)),
            format!("{with}{}", show("Show")),
            "{imports}"
        );
    }
}

#[test]
fn a_new_declaration_in_a_file_with_no_import() {
    assert_eq!(
        first_fix(RETURN_ONCE, &ternary("")),
        format!("import {{ Show }} from \"solid-js\";\n{}", show("Show"))
    );
    // After directives and plain comments.
    assert_eq!(
        first_fix(RETURN_ONCE, &ternary("\"use client\";\n// The profile.\n")),
        format!(
            "\"use client\";\n// The profile.\nimport {{ Show }} from \"solid-js\";\n{}",
            show("Show")
        )
    );
    // After comments about the whole file.
    for comments in [
        "/** @jsxImportSource solid-js */\n",
        "// @ts-nocheck\n",
        "/*! (c) the authors */\n",
        "// @refresh reload\n",
    ] {
        assert_eq!(
            first_fix(RETURN_ONCE, &ternary(comments)),
            format!(
                "{comments}import {{ Show }} from \"solid-js\";\n{}",
                show("Show")
            ),
            "{comments}"
        );
    }
    // Not after a comment that may apply to the statement it stood before.
    for comments in [
        "// @ts-expect-error\n",
        "/* eslint-disable-next-line */\n",
        "/** @jsxImportSource solid-js */\n/** @type {any} */\n",
    ] {
        let source = ternary(comments);
        assert!(!show_offered(&check(RETURN_ONCE, &source)), "{source}");
    }
}

#[test]
fn no_fix_where_no_place_is_safe() {
    // Code after the last import on its line: no place for a new line.
    let source = ternary("import { a } from './a'; a();\n");
    assert!(!show_offered(&check(RETURN_ONCE, &source)), "{source}");
}

#[test]
fn switch_and_match_share_one_import() {
    let source = "export function S(props) { return props.a ? <A /> : props.b ? <B /> : <C />; }";
    assert_eq!(
        first_fix(RETURN_ONCE, source),
        "import { Switch, Match } from \"solid-js\";\nexport function S(props) { return <Switch fallback={<C />}>\n<Match when={props.a}><A /></Match>\n<Match when={props.b}><B /></Match>\n</Switch>; }"
    );
    // One of the two imported already, the other under another name.
    let source = "import { Switch, Match as Case } from 'solid-js';\nexport function S(props) { return props.a ? <A /> : props.b ? <B /> : <C />; }";
    assert_eq!(
        first_fix(RETURN_ONCE, source),
        "import { Switch, Match as Case } from 'solid-js';\nexport function S(props) { return <Switch fallback={<C />}>\n<Case when={props.a}><A /></Case>\n<Case when={props.b}><B /></Case>\n</Switch>; }"
    );
    let source = "import { Switch } from 'solid-js';\nexport function S(props) { return props.a ? <A /> : props.b ? <B /> : <C />; }";
    assert!(
        first_fix(RETURN_ONCE, source).starts_with("import { Switch, Match } from 'solid-js';\n")
    );
}

#[test]
fn two_fixes_add_the_same_edit() {
    let source = "import { a } from './a';\nexport function A(props) { return <div><ul>{Array.from(props.a).map((x) => <li>{typeof x === \"string\" && x}</li>)}</ul><ol>{Array.from(props.b).map((x) => <li>{typeof x === \"string\" && x}</li>)}</ol></div>; }";
    // Under a host attesting no hydration (props' lists, #232 (c)).
    let diagnostics = check_spa(PREFER_FOR, source);
    assert_eq!(diagnostics.len(), 2);
    let import = |diagnostic: &Diagnostic| diagnostic.suggestions[0].edits[0].clone();
    assert_eq!(import(&diagnostics[0]), import(&diagnostics[1]));
}

#[test]
fn javascript_gets_the_same_import() {
    let source = ternary("import { a } from './a';\n");
    let diagnostics = check_in(RETURN_ONCE, &source, false, SourceType::jsx());
    assert_eq!(
        diagnostics[0].suggestions[0].apply(&source),
        format!(
            "import {{ a }} from './a';\nimport {{ Show }} from 'solid-js';\n{}",
            show("Show")
        )
    );
}
