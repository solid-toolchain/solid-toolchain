mod support;
use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use support::*;

const RULE: &str = "solid/removed-api";

/// The rule on `source` as `source_type`, the project host answering `Ask::Unchecked` with
/// `unchecked` (`None`: no host, the gate reports nothing).
fn run(source: &str, source_type: SourceType, unchecked: Option<bool>) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let options = AnalysisOptions {
        built_ins: &built_ins,
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("a rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    let mut diagnostics = checked.diagnostics;
    for case in &checked.pending {
        assert!(case.questions.iter().all(|q| q.ask == Ask::Unchecked));
        let answer = match unchecked {
            Some(true) => Answer::Yes,
            Some(false) => Answer::No,
            None => Answer::Unknown,
        };
        if let Some(diagnostic) = case.resolve(|_| answer) {
            diagnostics.push(diagnostic.clone());
        }
    }
    diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    diagnostics
}

/// JavaScript TypeScript does not check (`.jsx`, `checkJs` off).
fn js(source: &str) -> Vec<Diagnostic> {
    run(source, SourceType::jsx(), Some(true))
}

fn texts<'s>(source: &'s str, diagnostics: &[Diagnostic]) -> Vec<&'s str> {
    spans(source, diagnostics)
}

/// `source` with every diagnostic's first fix applied (back to front); the result reports
/// nothing that had a fix.
fn js_fixed(source: &str) -> String {
    let diagnostics = js(source);
    let mut code = source.to_owned();
    let mut edits: Vec<_> = diagnostics
        .iter()
        .filter_map(|d| d.suggestions.first())
        .flat_map(|s| s.edits.iter().cloned())
        .collect();
    edits.sort_by_key(|e| std::cmp::Reverse(e.span.start));
    edits.dedup_by_key(|e| e.span);
    for edit in edits {
        code.replace_range(
            edit.span.start as usize..edit.span.end as usize,
            &edit.replacement,
        );
    }
    let after = js(&code);
    assert_eq!(
        after.len(),
        diagnostics
            .iter()
            .filter(|d| d.suggestions.is_empty())
            .count(),
        "{code}\n{after:#?}"
    );
    code
}

#[test]
fn renamed() {
    assert_eq!(
        js_fixed("import { equalFn } from \"solid-js\";\nconst same = equalFn(a, b);"),
        "import { isEqual as equalFn } from \"solid-js\";\nconst same = equalFn(a, b);"
    );
    assert_eq!(
        js_fixed(
            "import { equalFn as eq, getListener } from \"solid-js\";\neq(a, b); getListener();"
        ),
        "import { isEqual as eq, getObserver as getListener } from \"solid-js\";\neq(a, b); getListener();"
    );
    let diagnostics = js("import { getListener } from \"solid-js\";");
    assert_eq!(
        diagnostics[0].message,
        "'getListener' was renamed to 'getObserver' in Solid 2.0."
    );
}

#[test]
fn replaced_and_removed() {
    let source = "import { onMount, batch, mergeProps, createDeferred, createResource, from, observable, Index, Suspense } from \"solid-js\";";
    let diagnostics = js(source);
    assert_eq!(
        texts(source, &diagnostics),
        [
            "onMount",
            "batch",
            "mergeProps",
            "createResource",
            "observable",
            "Index",
            "Suspense"
        ]
    );
    assert!(diagnostics.iter().all(|d| d.suggestions.is_empty()));
    assert!(diagnostics[0].message.starts_with(
        "'onMount' was replaced by 'onSettled' in Solid 2.0, which behaves differently: `onSettled` runs"
    ));
    assert_eq!(
        diagnostics[3].message,
        "'createResource' was removed in Solid 2.0. Async derivation is built into Solid 2.0 computations. Use an async `createMemo(async () => ...)` and read it where needed."
    );
}

#[test]
fn modules() {
    assert_eq!(
        js_fixed("import { render } from \"solid-js/web\";"),
        "import { render } from \"@solidjs/web\";"
    );
    assert_eq!(
        js_fixed(
            "import h from 'solid-js/h';\nimport html from \"solid-js/html\";\nimport { createRenderer } from \"solid-js/universal\";"
        ),
        "import h from '@solidjs/h';\nimport html from \"@solidjs/html\";\nimport { createRenderer } from \"@solidjs/universal\";"
    );
    assert_eq!(
        js_fixed("import { createStore, reconcile } from \"solid-js/store\";"),
        "import { createStore, reconcile } from \"solid-js\";"
    );
    // A name `@solidjs/web` does not export (a 1.x compiler helper): no module rewrite, which
    // would still not resolve.
    let source = "import { render, Aliases } from \"solid-js/web\";";
    let diagnostics = js(source);
    assert_eq!(texts(source, &diagnostics), ["\"solid-js/web\""]);
    assert!(diagnostics[0].suggestions.is_empty());
    // A name reported on its own does not hold the rewrite back.
    assert_eq!(
        js_fixed("import { render, Suspense } from \"solid-js/web\";"),
        "import { render, Suspense } from \"@solidjs/web\";"
    );
    // A removed name in the declaration: no source rewrite.
    let source = "import { createStore, produce } from \"solid-js/store\";";
    let diagnostics = js(source);
    assert_eq!(texts(source, &diagnostics), ["createStore", "produce"]);
    assert!(diagnostics.iter().all(|d| d.suggestions.is_empty()));
    // 1.x names are reported from `@solidjs/web` too (a mechanical module rewrite).
    let source = "import { onMount, equalFn, render } from \"@solidjs/web\";";
    let diagnostics = js(source);
    assert_eq!(texts(source, &diagnostics), ["onMount", "equalFn"]);
    assert!(diagnostics.iter().all(|d| d.suggestions.is_empty()));
    let source = "import { renderToStringAsync, render, createDynamic } from \"@solidjs/web\";";
    assert_eq!(
        texts(source, &js(source)),
        ["renderToStringAsync", "createDynamic"]
    );
}

#[test]
fn merge_props_from_web() {
    // Still exported there (the compiler's spread helper, `merge` itself): TypeScript accepts
    // it, so it is reported in a checked file too.
    let source = "import { mergeProps } from \"@solidjs/web\";\nconst p = mergeProps(a, b);";
    let diagnostics = check(RULE, source);
    assert_eq!(texts(source, &diagnostics), ["mergeProps"]);
    assert_eq!(
        fixed(RULE, source),
        "import { merge as mergeProps } from \"solid-js\";\nconst p = mergeProps(a, b);"
    );
    let source = "import { mergeProps as mp, render } from \"@solidjs/web\";";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn context_provider() {
    assert_eq!(
        js_fixed(
            "import { createContext } from \"solid-js\";\nconst Theme = createContext(\"light\");\nlet el = <Theme.Provider value=\"dark\"><App /></Theme.Provider>;"
        ),
        "import { createContext } from \"solid-js\";\nconst Theme = createContext(\"light\");\nlet el = <Theme value=\"dark\"><App /></Theme>;"
    );
    assert_eq!(
        js_fixed(
            "import { createContext as cc } from \"solid-js\";\nconst Theme = cc();\nlet el = <Theme.Provider value=\"dark\" />;"
        ),
        "import { createContext as cc } from \"solid-js\";\nconst Theme = cc();\nlet el = <Theme value=\"dark\" />;"
    );
    let diagnostics = js(
        "import { createContext } from \"solid-js\";\nconst T = createContext();\nlet el = <T.Provider value={1} />;",
    );
    assert_eq!(
        diagnostics[0].message,
        "Context objects have no `.Provider` in Solid 2.0; the context is the provider component: `<T value={...}>`."
    );
}

#[test]
fn not_reported() {
    for source in [
        "import { createSignal, createMemo, createEffect } from \"solid-js\";",
        "import { merge, omit, flush, snapshot, isEqual, onSettled } from \"solid-js\";",
        "import { For, Repeat, Show, Switch, Match, Errored, Loading, Reveal } from \"solid-js\";",
        "import { createStore, reconcile } from \"solid-js\";",
        "import { render, Portal, Dynamic } from \"@solidjs/web\";",
        "import { something } from \"somewhere/else\";",
        "import { createResource } from \"solid-js-extra\";",
        "import { createDeferred, from } from \"solid-js\";",
        "import { createDeferred as defer, from as fromSource } from \"solid-js\";",
        "import { dynamic, renderToStream } from \"@solidjs/web\";",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext(\"light\");\nlet el = <Theme value=\"dark\"><App /></Theme>;",
        "import { createContext } from \"react\";\nconst Theme = createContext(\"light\");\nlet el = <Theme.Provider value=\"dark\"><App /></Theme.Provider>;",
        "import { Theme } from \"./theme\";\nlet el = <Theme.Provider value=\"dark\"><App /></Theme.Provider>;",
        "import { createContext } from \"solid-js\";\nlet Theme = createContext();\nlet el = <Theme.Provider value=\"dark\" />;",
        // The removed JSX forms are the compiler's part.
        "let el = <div classList={{ active: isActive() }} />;",
    ] {
        assert!(js(source).is_empty(), "{source}\n{:#?}", js(source));
    }
}

#[test]
fn typescript_checked_files() {
    // Under Solid 2.0.4's types every case but `mergeProps` from `@solidjs/web` is TypeScript's
    // error (TS2305, TS2307, TS2339): left to it in a checked file.
    for source in [
        "import { createResource, onMount, equalFn } from \"solid-js\";",
        "import { render } from \"solid-js/web\";",
        "import { createStore } from \"solid-js/store\";",
        "import { createContext } from \"solid-js\";\nconst T = createContext();\nlet el = <T.Provider value={1} />;",
    ] {
        assert!(check(RULE, source).is_empty(), "{source}");
        assert!(
            run(source, SourceType::jsx(), Some(false)).is_empty(),
            "{source}"
        );
        assert!(run(source, SourceType::jsx(), None).is_empty(), "{source}");
        assert!(!js(source).is_empty(), "{source}");
        let pragma = format!("// @ts-check\n{source}");
        assert!(
            run(&pragma, SourceType::jsx(), Some(true)).is_empty(),
            "{source}"
        );
        let nocheck = format!("// @ts-nocheck\n{source}");
        assert!(!check(RULE, &nocheck).is_empty(), "{source}");
        // Pragmas as TypeScript reads them (`solid_semantic::pragmas`): a block comment is none,
        // and the last one wins.
        let block = format!("/* @ts-nocheck */\n{source}");
        assert!(check(RULE, &block).is_empty(), "{source}");
        assert!(
            run(&block, SourceType::jsx(), Some(false)).is_empty(),
            "{source}"
        );
        let last = format!("// @ts-nocheck\n// @ts-check\n{source}");
        assert!(
            run(&last, SourceType::jsx(), Some(true)).is_empty(),
            "{source}"
        );
    }
    // Type-only imports are TypeScript's alone.
    assert!(
        check(
            RULE,
            "// @ts-nocheck\nimport type { Store } from \"solid-js/store\";"
        )
        .is_empty()
    );
    assert!(
        check(
            RULE,
            "// @ts-nocheck\nimport { type Store } from \"solid-js/store\";"
        )
        .is_empty()
    );
}

#[test]
fn eslint_plugin_solid_cases() {
    // eslint-plugin-solid 0.20.1's suite (MIT), as JavaScript TypeScript does not check; its
    // `classList` cases are the compiler's part, its `import type` case TypeScript's (TS2307).
    // Fixes differ on purpose: a rename keeps the local name (`isEqual as equalFn`, exact,
    // no reference rewritten); the renames that change behaviour get no suggestion (D5: the
    // replacement depends on what the code meant).
    let reported: [(&str, usize); 17] = [
        (
            "import { equalFn } from \"solid-js\";\nconst same = equalFn(a, b);",
            1,
        ),
        (
            "import { getListener } from \"solid-js\";\ngetListener();",
            1,
        ),
        ("import { equalFn as eq } from \"solid-js\";\neq(a, b);", 1),
        (
            "import { onMount } from \"solid-js\";\nonMount(() => console.log(\"hi\"));",
            1,
        ),
        (
            "import { batch } from \"solid-js\";\nbatch(() => update());",
            1,
        ),
        (
            "import { mergeProps } from \"solid-js\";\nconst props2 = mergeProps({ a: 1 }, props);",
            1,
        ),
        (
            "import { unwrap } from \"solid-js/store\";\nconst raw = unwrap(state);",
            1,
        ),
        (
            "import { onMount as om } from \"solid-js\";\nom(() => {});",
            1,
        ),
        ("import { createResource } from \"solid-js\";", 1),
        (
            "import { createDeferred, createResource, from, observable } from \"solid-js\";",
            2,
        ),
        ("import { on, useTransition } from \"solid-js\";", 2),
        (
            "import { Index, Suspense, ErrorBoundary } from \"solid-js\";",
            3,
        ),
        (
            "import { onError, catchError, ErrorBoundary, SuspenseList } from \"solid-js\";",
            4,
        ),
        ("import { renderToStringAsync } from \"@solidjs/web\";", 1),
        ("import { renderToStringAsync } from \"solid-js/web\";", 2),
        (
            "import { createStore, produce } from \"solid-js/store\";",
            2,
        ),
        (
            "import { pipeToWritable, pipeToNodeWritable } from \"@solidjs/web\";",
            2,
        ),
    ];
    for (source, count) in reported {
        assert_eq!(js(source).len(), count, "{source}");
    }
    for (source, output) in [
        (
            "import { render } from \"solid-js/web\";",
            "import { render } from \"@solidjs/web\";",
        ),
        (
            "import { createStore } from \"solid-js/store\";",
            "import { createStore } from \"solid-js\";",
        ),
        (
            "import { createDynamic } from \"@solidjs/web\";",
            "import { createDynamic } from \"@solidjs/web\";",
        ),
        (
            "import { enableScheduling } from \"solid-js\";",
            "import { enableScheduling } from \"solid-js\";",
        ),
        (
            "import h from \"solid-js/h\";",
            "import h from \"@solidjs/h\";",
        ),
        (
            "import html from \"solid-js/html\";",
            "import html from \"@solidjs/html\";",
        ),
        (
            "import { createRenderer } from \"solid-js/universal\";",
            "import { createRenderer } from \"@solidjs/universal\";",
        ),
        (
            "import { createContext } from \"solid-js\";\nconst Theme = createContext(\"light\");\nlet el = <Theme.Provider value=\"dark\"><App /></Theme.Provider>;",
            "import { createContext } from \"solid-js\";\nconst Theme = createContext(\"light\");\nlet el = <Theme value=\"dark\"><App /></Theme>;",
        ),
    ] {
        assert_eq!(js_fixed(source), output);
    }
}
