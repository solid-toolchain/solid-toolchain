//! `solid/removed-api` on one module, the host's answers given (`answer(ask, token)`): which
//! questions it asks where, what each outcome reports, the render configuration it reads, and
//! its fix's text. The answers' agreement with Solid 2.0.4's packages is `solid_project`'s
//! (`tests/checks.rs`) and `solid_equiv`'s (`tests/removed_api.rs`, run in Node, Vite and
//! SSR); the JSX part's agreement with every compile is `solid_diff`'s (`tests/checks.rs`).

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, Rename, TypeScope};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Alias, Host, Known, OutputMode, RenderConfig};
use support::BUILT_INS;

const RULE: &str = "solid/removed-api";

struct Run {
    source_type: SourceType,
    /// The host's coverage for JavaScript with no pragma.
    programs: TypeScope,
    render: RenderConfig,
    /// Plans built for dynamic output with these DOM elements.
    dynamic: Option<Vec<String>>,
    /// The host compiles after the checks.
    compiles: bool,
    /// Leave the imports as the source uses them (by default each gets a use after the text:
    /// the API part reports a name only where the module keeps a use of it).
    unused: bool,
}

impl Default for Run {
    fn default() -> Self {
        Run {
            source_type: SourceType::jsx(),
            programs: TypeScope::Unchecked,
            render: RenderConfig {
                generate: Known::Known(OutputMode::Dom),
                hydratable: Known::Known(false),
                ..RenderConfig::UNKNOWN
            },
            dynamic: None,
            compiles: false,
            unused: false,
        }
    }
}

/// What a run gives: the diagnostics under the answers, the questions `(ask, token)`, and the
/// imported tokens `(token, specifier, imported)`.
struct Ran {
    diagnostics: Vec<Diagnostic>,
    asked: Vec<(Ask, String)>,
    imported: Vec<(String, String, String)>,
}

impl Run {
    fn go(&self, source: &str, answer: impl Fn(Ask, &str) -> Answer) -> Ran {
        let used = if self.unused {
            source.to_owned()
        } else {
            support::with_uses(source, self.source_type)
        };
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, &used, self.source_type)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
        let render = support::attesting(
            self.render.clone(),
            &AnalysisOptions {
                built_ins: &built_ins,
                ..AnalysisOptions::default()
            },
        );
        let options = AnalysisOptions {
            built_ins: &built_ins,
            universal: self.dynamic.is_some()
                || self.render.generate.known() == Some(&OutputMode::Universal),
            dom_elements: self.dynamic.as_deref(),
            host: Host {
                programs: self.programs,
                render: &render,
                compiles: self.compiles,
                ..Host::default()
            },
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let check = solid_check::rule(RULE).expect("a rule");
        let setting = [solid_check::RuleSetting::new(check, Severity::Warning)];
        let checked = solid_check::run_typed(
            &module,
            &facts,
            None,
            &options,
            &setting,
            &solid_check::Shared::default(),
        );
        let text =
            |span: solid_kernel::Span| source[span.start as usize..span.end as usize].to_owned();
        let mut asked = Vec::new();
        let mut diagnostics = checked.diagnostics;
        for case in &checked.pending {
            for question in &case.questions {
                asked.push((question.ask, text(question.span)));
            }
            diagnostics.extend(
                case.resolve(|question| answer(question.ask, &text(question.span)))
                    .iter()
                    .cloned(),
            );
        }
        let imported = checked
            .imported
            .iter()
            .map(|token| {
                (
                    text(token.token),
                    token.specifier.clone(),
                    token.imported.clone(),
                )
            })
            .collect();
        diagnostics.sort_by_key(|diagnostic| diagnostic.span.start);
        for diagnostic in &diagnostics {
            assert_eq!(diagnostic.code, RULE);
        }
        Ran {
            diagnostics,
            asked,
            imported,
        }
    }
}

fn texts<'s>(source: &'s str, diagnostics: &[Diagnostic]) -> Vec<&'s str> {
    support::spans(source, diagnostics)
}

/// The project host's answers for Solid 2.0.4 installed, for imports from `solid-js` and the
/// 1.x subpaths: every 1.x name and subpath is missing, `isEqual` links; no type layer.
fn solid_2_0_4(ask: Ask, _token: &str) -> Answer {
    match ask {
        Ask::MissingExport | Ask::MissingModule | Ask::Renamed(Rename::IsEqual) | Ask::SolidTwo => {
            Answer::Yes
        }
        _ => Answer::Unknown,
    }
}

/// Unchecked JavaScript under Solid 2.0.4.
fn js(source: &str) -> Vec<Diagnostic> {
    Run::default().go(source, solid_2_0_4).diagnostics
}

fn fixed(source: &str) -> String {
    let diagnostics = js(source);
    let mut code = source.to_owned();
    let mut edits: Vec<_> = diagnostics
        .iter()
        .filter_map(|diagnostic| diagnostic.suggestions.first())
        .flat_map(|suggestion| suggestion.edits.iter().cloned())
        .collect();
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.span.start));
    for edit in edits {
        code.replace_range(
            edit.span.start as usize..edit.span.end as usize,
            &edit.replacement,
        );
    }
    code
}

// ---------------------------------------------------------------------------------------------
// The API part.

#[test]
fn removed_and_replaced_names_where_the_import_does_not_link() {
    let source = "import { onMount, batch, mergeProps, createDeferred, createResource, from, observable, Index, Suspense, createSignal } from \"solid-js\";";
    let ran = Run::default().go(source, solid_2_0_4);
    assert_eq!(
        texts(source, &ran.diagnostics),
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
    assert!(ran.diagnostics.iter().all(|d| d.suggestions.is_empty()));
    assert!(ran.diagnostics[0].message.starts_with(
        "'onMount' was replaced by 'onSettled' in Solid 2.0, which behaves differently: `onSettled` runs"
    ));
    assert_eq!(
        ran.diagnostics[3].message,
        "'createResource' was removed in Solid 2.0. Async derivation is built into Solid 2.0 computations. Use an async `createMemo(async () => ...)` and read it where needed."
    );
    // One gate per candidate, at the imported name's token, which names the import.
    assert!(ran.asked.iter().all(|(ask, _)| *ask == Ask::MissingExport));
    assert_eq!(ran.asked.len(), 7);
    assert!(ran.imported.contains(&(
        "createResource".to_owned(),
        "solid-js".to_owned(),
        "createResource".to_owned()
    )));
    // A link the host does not prove missing: silent (`unknown` or `no`).
    for answer in [Answer::No, Answer::Unknown] {
        let ran = Run::default().go(source, |_, _| answer);
        assert!(ran.diagnostics.is_empty(), "{answer:?}");
    }
}

/// gate-pr32 4: `mergeProps` from `@solidjs/web` is still exported there (the compiler's spread
/// helper) and works; the host says it links, so nothing is reported. No export list here:
/// the installed packages decide (`solid_project`'s and `solid_equiv`'s tests).
/// sol-pr32 1: a 1.x name fails only where a build keeps its import. Vite's server build and a
/// library build leave Solid external and drop an import the module keeps no running use of
/// (unused, behind a condition the build folds, a type only, in code the module shows
/// unused); `solid_equiv`'s `removed_api.rs` runs the same shapes through Vite. A 1.x subpath
/// fails in every form: the build keeps the module's import and Vite resolves it first.
#[test]
fn a_name_the_module_does_not_keep_is_silent() {
    let import = "import { equalFn, createResource } from \"solid-js\";\n";
    for generate in [
        Known::Known(OutputMode::Dom),
        Known::Known(OutputMode::Ssr),
        Known::Known(OutputMode::Universal),
        Known::Unknown,
    ] {
        let run = Run {
            unused: true,
            render: RenderConfig {
                generate: generate.clone(),
                ..RenderConfig::UNKNOWN
            },
            ..Run::default()
        };
        for rest in [
            "",
            "if (!import.meta.env.SSR) equalFn(1, 1), createResource();\n",
            "if (import.meta.env.DEV) { equalFn(1, 1); createResource(); }\n",
            "if (process.env.NODE_ENV === \"test\") { equalFn(1, 1); createResource(); }\n",
            "/** @param {typeof equalFn} a @param {ReturnType<typeof createResource>} b */\nexport function f(a, b) {}\n",
            "function never() { return [equalFn(1, 1), createResource()]; }\n",
            "function a() { return equalFn(1, 1) && createResource(); }\nfunction b() { return a(); }\n",
            "const f = () => equalFn(1, 1) && createResource();\n",
            "class K { m() { return equalFn(1, 1) && createResource(); } }\n",
            "const x = equalFn, y = createResource;\n",
            "const o = { eq: equalFn, r: createResource }, list = [equalFn, createResource];\n",
            "equalFn; createResource; void equalFn;\n",
            "let y;\ny = equalFn;\ny = createResource;\n",
            "/*#__PURE__*/ equalFn(1, 1);\nconst z = /*#__PURE__*/ createResource();\n",
            "function id(x) { return x; }\nid(equalFn); id(createResource);\n",
            "Object.keys(equalFn); String(createResource);\n",
            "if (false) { equalFn(1, 1); createResource(); }\n",
        ] {
            let source = format!("{import}{rest}");
            let ran = run.go(&source, solid_2_0_4);
            assert!(ran.diagnostics.is_empty(), "{generate:?}\n{source}");
            assert!(ran.asked.is_empty(), "{generate:?}\n{source}");
        }
        for rest in [
            "console.log(equalFn(1, 1), createResource());\n",
            "export function f() { return equalFn(1, 1) && createResource(); }\n",
            "export const f = () => [equalFn, createResource];\n",
            "export { equalFn, createResource };\n",
            "export default { equalFn, createResource };\n",
            "function f() { return [equalFn, createResource]; }\nexport const g = () => f();\n",
            "export function f(props) { if (props.on) return equalFn(1, 1) && createResource(); }\n",
            "const [value] = createResource(equalFn);\nexport { value };\n",
            "export const View = () => <Show when={createResource()}>{equalFn}</Show>;\n",
            "it(\"works\", () => { equalFn(1, 1); createResource(); });\n",
            "(async () => { await equalFn(1, 1); await createResource(); })();\n",
            "let y, z;\ny = equalFn;\nz = createResource;\nexport { y, z };\n",
        ] {
            let source = format!("{import}{rest}");
            let ran = run.go(&source, solid_2_0_4);
            assert_eq!(
                texts(&source, &ran.diagnostics),
                ["equalFn", "createResource"],
                "{generate:?}\n{source}"
            );
        }
        // A subpath: every form, used or not.
        for source in [
            "import { render } from \"solid-js/web\";\n",
            "import * as Web from \"solid-js/web\";\n",
            "import h from \"solid-js/h\";\n",
            "import \"solid-js/store\";\n",
            "import { render } from \"solid-js/web\";\nif (!import.meta.env.SSR) render();\n",
        ] {
            let ran = run.go(source, solid_2_0_4);
            assert_eq!(ran.diagnostics.len(), 1, "{generate:?}\n{source}");
        }
    }
    // The build decides which of a module's uses run (`CheckCx::module_build`, the host's one
    // fact of it): one that runs only on the client is kept by the client build, one that
    // runs only on the server by the server build, and where the host does not know the
    // build (a server render exists, a test runner's module) a use must run in both.
    use solid_semantic::host::{Build, Unbuilt};
    let guarded = |guard: &str| {
        format!(
            "import {{ equalFn }} from \"solid-js\";\nimport {{ isServer }} from \"@solidjs/web\";\nexport function f() {{ if ({guard}) return equalFn(1, 1); }}\n"
        )
    };
    for (build, guard, reported) in [
        (Ok(Build::Client), "!isServer", true),
        (Ok(Build::Client), "isServer", false),
        (Ok(Build::Server), "isServer", true),
        (Ok(Build::Server), "!isServer", false),
        (Err(Unbuilt::ServerRender), "isServer", false),
        (Err(Unbuilt::ServerRender), "!isServer", false),
        (Err(Unbuilt::Unstated), "!isServer", false),
        (Ok(Build::Client), "typeof window !== \"undefined\"", true),
        (Ok(Build::Server), "typeof window !== \"undefined\"", false),
        (Err(Unbuilt::Unstated), "true", true),
    ] {
        let run = Run {
            unused: true,
            render: RenderConfig {
                build,
                ..RenderConfig::UNKNOWN
            },
            ..Run::default()
        };
        let source = guarded(guard);
        let ran = run.go(&source, solid_2_0_4);
        assert_eq!(
            ran.diagnostics.len(),
            usize::from(reported),
            "{build:?} {guard}"
        );
    }
    // A test runner's module: its environment picks the build, which no project setting says.
    let source = guarded("!isServer");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::jsx()).unwrap();
    let render = RenderConfig {
        build: Ok(Build::Client),
        ..RenderConfig::UNKNOWN
    };
    for (test_module, questions) in [(false, 1), (true, 0)] {
        let options = AnalysisOptions {
            host: Host {
                programs: TypeScope::Unchecked,
                render: &render,
                test_module,
                ..Host::default()
            },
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
            &solid_check::Shared::default(),
        );
        assert_eq!(
            checked.pending.len(),
            questions,
            "test module: {test_module}"
        );
    }
}

/// #185: a use in a component's props or children keeps the import (Solid's transform hands it
/// to the component, which no build sees through), even in a module whose environment reads
/// entangle its data conditions (`let on = isServer`). Any other condition on the way decides.
#[test]
fn a_use_handed_to_a_component_is_kept() {
    let run = Run {
        unused: true,
        ..Run::default()
    };
    let import = "import { isServer } from \"@solidjs/web\";\nimport { equalFn } from \"solid-js\";\nlet on = isServer;\n";
    for rest in [
        "export const App = () => <Tabs active={on}>{String(equalFn(1, 1))}</Tabs>;\n",
        "export const App = () => <Foo same={equalFn} />;\n",
        "export const App = () => <Foo>{() => <p>{equalFn(1, 1)}</p>}</Foo>;\n",
    ] {
        let source = format!("{import}{rest}");
        let found = run.go(&source, solid_2_0_4).diagnostics;
        assert_eq!(found.len(), 1, "{source}\n{found:#?}");
        assert_eq!(found[0].suggestions.len(), 1, "{source}");
    }
    for rest in [
        "export const App = () => <Show>{on && equalFn(1, 1)}</Show>;\n",
        "export const App = () => on && <Show>{equalFn(1, 1)}</Show>;\n",
        "export const App = () => <Show>{import.meta.env.SSR || equalFn(1, 1)}</Show>;\n",
        // A `<Show>` `lowerShow` may rewrite: a ternary on `when`, which a build may fold.
        "export const App = () => <Show when={on}>{String(equalFn(1, 1))}</Show>;\n",
    ] {
        let source = format!("{import}{rest}");
        let found = run.go(&source, solid_2_0_4).diagnostics;
        assert!(found.is_empty(), "{source}\n{found:#?}");
    }
}

#[test]
fn a_name_the_module_still_exports_is_silent() {
    // `@solidjs/web` 2.0.4 exports it: the link fact answers no.
    let web = |ask: Ask, _: &str| match ask {
        Ask::MissingExport => Answer::No,
        _ => Answer::Unknown,
    };
    for source in [
        "import { mergeProps } from \"@solidjs/web\";\nexport const App = () => <p>{mergeProps({ a: 1 }, { a: 2 }).a}</p>;",
        "import { mergeProps as mp, render } from \"@solidjs/web\";",
    ] {
        let ran = Run::default().go(source, web);
        assert!(ran.diagnostics.is_empty(), "{source}");
        assert_eq!(ran.asked, [(Ask::MissingExport, "mergeProps".to_owned())]);
    }
    // `solid-js` 2.0.4 does not.
    assert_eq!(js("import { mergeProps } from \"solid-js\";").len(), 1);
}

/// gate2-pr32 3: one report per 1.x subpath import, at the module, whatever it imports and in
/// every form; its members are not scanned.
#[test]
fn modules() {
    for (source, reported) in [
        (
            "import { render } from \"solid-js/web\";",
            "\"solid-js/web\"",
        ),
        (
            "import { createDynamic, renderToStringAsync, render } from \"solid-js/web\";",
            "\"solid-js/web\"",
        ),
        ("import h from 'solid-js/h';", "'solid-js/h'"),
        ("import html from \"solid-js/html\";", "\"solid-js/html\""),
        (
            "import { createRenderer } from \"solid-js/universal\";",
            "\"solid-js/universal\"",
        ),
        (
            "import { createStore, reconcile, unwrap } from \"solid-js/store\";",
            "\"solid-js/store\"",
        ),
        ("import * as Web from \"solid-js/web\";", "\"solid-js/web\""),
        (
            "import Web, { render } from \"solid-js/web\";",
            "\"solid-js/web\"",
        ),
        ("import \"solid-js/store\";", "\"solid-js/store\""),
    ] {
        let ran = Run::default().go(source, solid_2_0_4);
        assert_eq!(texts(source, &ran.diagnostics), [reported], "{source}");
        assert!(ran.diagnostics[0].suggestions.is_empty(), "{source}");
        assert_eq!(
            ran.asked,
            [(Ask::MissingModule, reported.to_owned())],
            "{source}"
        );
        let specifier = &reported[1..reported.len() - 1];
        assert_eq!(
            ran.imported,
            [(reported.to_owned(), specifier.to_owned(), String::new())]
        );
    }
    let ran = Run::default().go("import { render } from \"solid-js/web\";", solid_2_0_4);
    assert_eq!(
        ran.diagnostics[0].message,
        "The \"solid-js/web\" module is now the \"@solidjs/web\" package in Solid 2.0."
    );
    // A subpath some installed copy exports (or that the host cannot read): silent.
    for answer in [Answer::No, Answer::Unknown] {
        let ran = Run::default().go("import { render } from \"solid-js/web\";", |_, _| answer);
        assert!(ran.diagnostics.is_empty());
    }
}

/// The one fix: `isEqual` is `a === b`, as `equalFn` was, offered only where the host proves
/// `isEqual` links from the same module; the imported name's token alone changes.
#[test]
fn renamed() {
    for (source, output) in [
        (
            "import { equalFn } from \"solid-js\";\nconst same = equalFn(a, b);",
            "import { isEqual as equalFn } from \"solid-js\";\nconst same = equalFn(a, b);",
        ),
        (
            "import { equalFn as eq } from \"solid-js\";\neq(a, b);",
            "import { isEqual as eq } from \"solid-js\";\neq(a, b);",
        ),
        (
            "import { \"equalFn\" as eq } from \"solid-js\";",
            "import { isEqual as eq } from \"solid-js\";",
        ),
        (
            "import { equalFn /* keep */ as eq, createSignal } from \"solid-js\";",
            "import { isEqual /* keep */ as eq, createSignal } from \"solid-js\";",
        ),
        (
            "import { equalFn, isEqual } from \"solid-js\";",
            "import { isEqual as equalFn, isEqual } from \"solid-js\";",
        ),
        (
            "import { equalFn as isEqual } from \"solid-js\";",
            "import { isEqual as isEqual } from \"solid-js\";",
        ),
    ] {
        assert_eq!(fixed(source), output);
        // The fixed import is no candidate.
        assert!(js(output).is_empty(), "{output}");
    }
    let ran = Run::default().go("import { equalFn } from \"solid-js\";", solid_2_0_4);
    assert_eq!(
        ran.asked,
        [
            (Ask::MissingExport, "equalFn".to_owned()),
            (Ask::Renamed(Rename::IsEqual), "equalFn".to_owned())
        ]
    );
    assert_eq!(
        ran.diagnostics[0].message,
        "'equalFn' was renamed to 'isEqual' in Solid 2.0."
    );
    // `isEqual` not proven to link there: reported, no fix.
    for renamed in [Answer::No, Answer::Unknown] {
        let ran = Run::default().go(
            "import { equalFn } from \"@solidjs/web\";",
            |ask, _| match ask {
                Ask::MissingExport => Answer::Yes,
                _ => renamed,
            },
        );
        assert_eq!(ran.diagnostics.len(), 1);
        assert!(ran.diagnostics[0].suggestions.is_empty());
    }
    // `getObserver` is `null` where 2.0 does not track: reported, no fix.
    let diagnostics = js("import { getListener } from \"solid-js\";");
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
    assert!(diagnostics[0].message.starts_with(
        "'getListener' was replaced by 'getObserver' in Solid 2.0, which behaves differently: it returns `null`"
    ));
}

/// D12: TypeScript reports a missing export or module itself where it checks the file (TS2305,
/// TS2724, TS2307).
#[test]
fn where_typescript_checks_the_file() {
    let source =
        "import { createResource } from \"solid-js\";\nimport { render } from \"solid-js/web\";";
    // A TypeScript dialect, or `@ts-check`: never asked.
    for run in [
        Run {
            source_type: SourceType::tsx(),
            ..Run::default()
        },
        Run {
            programs: TypeScope::Checked,
            ..Run::default()
        },
    ] {
        let ran = run.go(source, solid_2_0_4);
        assert!(ran.diagnostics.is_empty() && ran.asked.is_empty());
    }
    let ran = Run::default().go(&format!("// @ts-check\n{source}"), solid_2_0_4);
    assert!(ran.diagnostics.is_empty() && ran.asked.is_empty());
    // `@ts-nocheck`, even in TSX: the file decides.
    let ran = Run {
        source_type: SourceType::tsx(),
        programs: TypeScope::Unknown,
        ..Run::default()
    }
    .go(&format!("// @ts-nocheck\n{source}"), solid_2_0_4);
    assert_eq!(ran.diagnostics.len(), 2);
    // Coverage unknown: the type layer decides, with no fix (a case has one outcome per
    // answer set).
    let unknown = Run {
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    let with = |checked: Answer| {
        move |ask: Ask, token: &str| match ask {
            Ask::Checked => checked,
            _ => solid_2_0_4(ask, token),
        }
    };
    assert_eq!(unknown.go(source, with(Answer::No)).diagnostics.len(), 2);
    assert!(unknown.go(source, with(Answer::Yes)).diagnostics.is_empty());
    assert!(
        unknown
            .go(source, with(Answer::Unknown))
            .diagnostics
            .is_empty()
    );
    let ran = unknown.go("import { equalFn } from \"solid-js\";", with(Answer::No));
    assert_eq!(ran.diagnostics.len(), 1);
    assert!(ran.diagnostics[0].suggestions.is_empty());
    assert!(ran.asked.iter().any(|(ask, _)| *ask == Ask::Checked));
    // Type-only imports are TypeScript's alone.
    for source in [
        "import type { Store } from \"solid-js/store\";",
        "import { type Suspense } from \"solid-js\";",
    ] {
        let ran = Run {
            source_type: SourceType::tsx(),
            ..Run::default()
        }
        .go(&format!("// @ts-nocheck\n{source}"), solid_2_0_4);
        assert!(
            ran.diagnostics.is_empty() && ran.asked.is_empty(),
            "{source}"
        );
    }
}

/// gate2-pr32 4: a bundler alias the host forwarded that may touch a Solid specifier
/// (`"solid-js/web": "@solidjs/web"` makes the 1.x import build): silent.
#[test]
fn an_alias_on_a_solid_specifier_is_silent() {
    for find in ["solid-js/web", "solid-js", "@solidjs"] {
        let run = Run {
            render: RenderConfig {
                aliases: Known::Known(vec![Alias::Text {
                    find: find.to_owned(),
                    replacement: "@solidjs/web".to_owned(),
                }]),
                ..Run::default().render
            },
            ..Run::default()
        };
        let ran = run.go(
            "import { renderToString } from \"solid-js/web\";\nimport { createResource } from \"solid-js\";",
            solid_2_0_4,
        );
        assert!(ran.diagnostics.is_empty() && ran.asked.is_empty(), "{find}");
    }
    // An alias of one's sources is not Solid's.
    let run = Run {
        render: RenderConfig {
            aliases: Known::Known(vec![Alias::Text {
                find: "~".to_owned(),
                replacement: "./src".to_owned(),
            }]),
            ..Run::default().render
        },
        ..Run::default()
    };
    assert_eq!(
        run.go("import { render } from \"solid-js/web\";", solid_2_0_4)
            .diagnostics
            .len(),
        1
    );
}

#[test]
fn not_candidates() {
    for source in [
        "import { createSignal, createMemo, createEffect } from \"solid-js\";",
        "import { merge, omit, flush, snapshot, isEqual, onSettled } from \"solid-js\";",
        "import { createStore, reconcile } from \"solid-js\";",
        "import { render, Portal, Dynamic } from \"@solidjs/web\";",
        "import { createResource } from \"solid-js-extra\";",
        "import { createResource } from \"@solidjs/signals\";",
        "import { createDeferred, from } from \"solid-js\";",
        // Re-exports, `require`, `import()`: not read (documented misses).
        "export { createResource } from \"solid-js\";",
        "export * from \"solid-js/web\";",
        "const { createResource } = require(\"solid-js\");",
        "const web = import(\"solid-js/web\");",
        // Server-only code (a module directive).
        "\"use server\";\nimport { createResource } from \"solid-js\";",
        // `<Ctx.Provider>` of an exported context: a module importing it may give it one
        // (gate-pr32 4). A module-private one is the context part's (`a_context_s_provider`).
        "import { createContext } from \"solid-js\";\nexport const Theme = createContext(\"light\");\nlet el = <Theme.Provider value=\"dark\"><App /></Theme.Provider>;",
    ] {
        let ran = Run::default().go(source, |_, _| Answer::Yes);
        assert!(
            ran.diagnostics.is_empty() && ran.asked.is_empty(),
            "{source}\n{:#?}",
            ran.diagnostics
        );
    }
}

/// `solid/imports` reports a name the other Solid module exports; no name this rule reads is
/// one of those, so one import is never reported twice.
#[test]
fn disjoint_from_imports() {
    let source = "import { equalFn, getListener, batch, onMount, mergeProps, unwrap, createResource, createComputed, createSelector, on, onError, catchError, resetErrorBoundaries, startTransition, useTransition, observable, indexArray, enableScheduling, createDynamic, pipeToWritable, pipeToNodeWritable, splitProps, renderToStringAsync, createMutable, modifyMutable, produce, Index, ErrorBoundary, Suspense, SuspenseList } from \"solid-js\";";
    let ran = Run::default().go(source, |_, _| Answer::Yes);
    assert_eq!(ran.diagnostics.len(), 30);
    for (token, _, imported) in &ran.imported {
        assert_eq!(solid_check::preferred_source(imported), None, "{token}");
    }
}

/// eslint-plugin-solid 0.20.1's suite (MIT), as unchecked JavaScript under Solid 2.0.4: its
/// `classList` cases are the JSX part's, its `<Ctx.Provider>` cases not reported, and a 1.x
/// subpath is one report.
#[test]
fn eslint_plugin_solid_cases() {
    for (source, count) in [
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
        ("import { renderToStringAsync } from \"solid-js/web\";", 1),
        (
            "import { createStore, produce } from \"solid-js/store\";",
            1,
        ),
        (
            "import { pipeToWritable, pipeToNodeWritable } from \"@solidjs/web\";",
            2,
        ),
    ] {
        assert_eq!(js(source).len(), count, "{source}");
    }
}

// ---------------------------------------------------------------------------------------------
// The JSX part.

/// The DOM output, in unchecked JavaScript.
fn dom(source: &str) -> Vec<Diagnostic> {
    Run::default()
        .go(source, |_, _| Answer::Unknown)
        .diagnostics
}

fn with_render(render: RenderConfig) -> Run {
    Run {
        render,
        ..Run::default()
    }
}

#[test]
fn every_refused_attribute_under_the_compilers_message() {
    let source = "const a = <div classList={{ a: b }} on:click={f} attr:title={t} />;";
    let diagnostics = dom(source);
    // Every one the backend refuses, not only the compile's first.
    assert_eq!(
        texts(source, &diagnostics),
        ["classList={{ a: b }}", "on:click={f}", "attr:title={t}"]
    );
    assert!(
        diagnostics[0]
            .message
            .starts_with("`classList` on <div> was removed in Solid 2.0."),
        "{}",
        diagnostics[0].message
    );
    // The compile's `(line:column)` is the span's.
    assert!(!diagnostics[0].message.ends_with(')'));
    for (form, message) in [
        (
            "on:click={f}",
            "`on:click` on <div> uses the `on:` namespace",
        ),
        ("oncapture:focus={g}", "`oncapture:focus` on <div>"),
        ("attr:title={t}", "`attr:title` on <div>"),
        ("bool:hidden={h}", "`bool:hidden` on <div>"),
        ("use:tooltip={o}", "`use:tooltip` on <div>"),
        ("on:unit-event={f}", "`on:unit-event` on <div>"),
    ] {
        let source = format!("const a = <div {form} />;");
        let diagnostics = dom(&source);
        assert_eq!(diagnostics.len(), 1, "{form}");
        assert!(diagnostics[0].message.starts_with(message), "{form}");
        assert!(diagnostics[0].suggestions.is_empty(), "{form}");
    }
    // Nested, in a custom element, in a template, in dead code: the compile refuses each.
    for source in [
        "const a = <main><p><b classList={{ x: 1 }} /></p></main>;",
        "const a = <my-el use:tip />;",
        "const a = <template><i on:click={f} /></template>;",
        "if (false) { const a = <div classList={{ a: 1 }} />; }",
        "const a = <Show when={x}><div classList={{ a: 1 }} /></Show>;",
        "const a = <For each={xs}>{(x) => <li classList={{ a: x }} />}</For>;",
    ] {
        assert_eq!(dom(source).len(), 1, "{source}");
    }
}

/// opus-pr32 1: a namespaced tag is a native element.
#[test]
fn namespaced_tag() {
    let source = "const a = <svg:rect classList={{ a: 1 }} />;";
    let diagnostics = dom(source);
    assert_eq!(texts(source, &diagnostics), ["classList={{ a: 1 }}"]);
    assert!(diagnostics[0].message.contains("<svg:rect>"));
}

/// opus-pr32-r2 1: the DOM renders none of a `<noscript>`'s children and still refuses a
/// removed form in them (through native elements alone), so it is reported there too.
#[test]
fn noscript_children_on_the_dom() {
    for (source, reports) in [
        (
            "const a = <noscript><div classList={{ a: 1 }} /></noscript>;",
            1,
        ),
        (
            "const a = <noscript><p><b on:click={f} /><i attr:x=\"1\" /></p></noscript>;",
            2,
        ),
        (
            "const a = <div><noscript><img use:x /></noscript></div>;",
            1,
        ),
        (
            "const a = <noscript classList={{ a: 1 }}><div bool:x={y} /></noscript>;",
            2,
        ),
        // Not lowered: a component's or an expression's JSX is a root of its own, which the
        // DOM drops with the `<noscript>`'s children.
        ("const a = <noscript>ok</noscript>;", 0),
    ] {
        for hydratable in [false, true] {
            let run = with_render(RenderConfig {
                generate: Known::Known(OutputMode::Dom),
                hydratable: Known::Known(hydratable),
                ..RenderConfig::UNKNOWN
            });
            let ran = run.go(&format!("// @ts-nocheck\n{source}"), solid_2_0_4);
            assert_eq!(ran.diagnostics.len(), reports, "{hydratable} {source}");
        }
    }
}

/// sol-pr32 4: every report of an element names its tag, so a long tag is cut in the message
/// (n reports of a t-byte tag are n × 64 bytes at most, never n × t).
#[test]
fn a_long_tag_is_cut_in_the_message() {
    let tag = format!("x-{}", "y".repeat(500));
    let source = format!("const a = <{tag} attr:a=\"1\" attr:b=\"2\"></{tag}>;");
    let diagnostics = dom(&source);
    assert_eq!(diagnostics.len(), 2);
    for diagnostic in &diagnostics {
        assert!(diagnostic.message.len() < 400, "{}", diagnostic.message);
        assert!(
            diagnostic
                .message
                .contains(&format!("<x-{}…>", "y".repeat(62)))
        );
    }
    // A tag within the bound is written whole, as the compile writes it.
    let diagnostics = dom("const a = <my-element attr:a=\"1\" />;");
    assert!(diagnostics[0].message.contains("on <my-element> uses"));
}

#[test]
fn not_refused() {
    for source in [
        // A component's props are its own.
        "const a = <Button classList={{ a: b }} on:click={f} />;",
        "const a = <ui.Button classList={{ a: b }} />;",
        "const a = <_foo classList={{ a: b }} />;",
        "const a = <$x on:click={f} />;",
        // Solid 2's forms.
        "const a = <div class={{ a: b }} onClick={f} title={t} hidden={h} ref={tooltip()} prop:value={v} />;",
        // A namespace the compiler keeps.
        r##"const a = <svg><use xlink:href="#a" /></svg>;"##,
        "const a = <div />;",
        // Server-only code.
        r#"async function f() { "use server"; return <div classList={{ a: 1 }} />; }"#,
    ] {
        assert!(dom(source).is_empty(), "{source}");
    }
}

/// gate-pr32 1: a universal renderer's elements take these props; dynamic output's too, outside
/// its DOM list. Unknown output: silent.
#[test]
fn the_output_mode_decides() {
    let source = "export const App = () => (\n  <view classList={{ active: true }}>\n    <circle classList={{ round: true }} />\n    <text on:click={() => \"click\"}>caption</text>\n  </view>\n);";
    assert_eq!(dom(source).len(), 3);
    let universal = with_render(RenderConfig {
        generate: Known::Known(OutputMode::Universal),
        ..RenderConfig::UNKNOWN
    });
    assert!(
        universal
            .go(source, |_, _| Answer::Unknown)
            .diagnostics
            .is_empty()
    );
    let unknown = with_render(RenderConfig::UNKNOWN);
    assert!(
        unknown
            .go(source, |_, _| Answer::Unknown)
            .diagnostics
            .is_empty()
    );
    // Dynamic: the planning decides which renderer lays each element out.
    let elements = vec!["div".to_owned(), "main".to_owned()];
    let dynamic = Run {
        render: RenderConfig {
            generate: Known::Known(OutputMode::Dynamic(elements.clone())),
            hydratable: Known::Known(false),
            ..RenderConfig::UNKNOWN
        },
        dynamic: Some(elements.clone()),
        ..Run::default()
    };
    let source = "export const A = () => <circle classList={{ a: true }} />;\nexport const B = () => <div classList={{ a: true }} />;";
    let diagnostics = dynamic.go(source, |_, _| Answer::Unknown).diagnostics;
    assert_eq!(texts(source, &diagnostics), ["classList={{ a: true }}"]);
    assert!(diagnostics[0].message.contains("<div>"));
    // Plans not built for that list (a project host plans for the DOM): silent.
    let unplanned = Run {
        dynamic: None,
        ..dynamic
    };
    assert!(
        unplanned
            .go(source, |_, _| Answer::Unknown)
            .diagnostics
            .is_empty()
    );
}

/// gate-pr32 3: the SSR backend drops a `children` attribute's JSX beside content (and renders
/// `<div>ok</div>`), so it refuses nothing there. The DOM backend drops it too since #353 (it
/// failed on it with `solid/internal` before), and is silent as well.
#[test]
fn the_selected_backend_decides() {
    let ssr = with_render(RenderConfig {
        generate: Known::Known(OutputMode::Ssr),
        hydratable: Known::Known(false),
        ..RenderConfig::UNKNOWN
    });
    for source in [
        "export const App = () => (\n  <div children={<span classList={{ active: true }} />}>ok</div>\n);",
        "export const App = () => <input children={<span classList={{a:true}} />} />;",
    ] {
        assert!(
            ssr.go(source, |_, _| Answer::Unknown)
                .diagnostics
                .is_empty(),
            "{source}"
        );
    }
    assert!(
        dom("export const App = () => (\n  <div children={<span classList={{ active: true }} />}>ok</div>\n);")
            .is_empty()
    );
    // SSR refuses what it lays out.
    let source = "export const App = () => <div classList={{ a: true }} />;";
    assert_eq!(ssr.go(source, |_, _| Answer::Unknown).diagnostics.len(), 1);
    // Hydration unknown: reported where both builds refuse it.
    for generate in [OutputMode::Dom, OutputMode::Ssr] {
        let either = with_render(RenderConfig {
            generate: Known::Known(generate),
            ..RenderConfig::UNKNOWN
        });
        assert_eq!(
            either.go(source, |_, _| Answer::Unknown).diagnostics.len(),
            1
        );
    }
}

/// One owner per problem: a compile reports its own `solid/removed-attribute` error.
#[test]
fn silent_in_a_compile() {
    let run = Run {
        compiles: true,
        ..Run::default()
    };
    let ran = run.go("const a = <div classList={{ a: 1 }} />;", |_, _| {
        Answer::Yes
    });
    assert!(ran.diagnostics.is_empty() && ran.asked.is_empty());
}

/// gate-pr32 2: TypeScript rejects each form on a known element (TS2322) where it checks the
/// file: asked there, and reported only where it answers no (a hyphenated name, an `any`
/// spread, no Solid JSX types).
#[test]
fn where_typescript_checks_the_jsx() {
    let source = "export const a = <div classList={{ a: true }} />;";
    let tsx = Run {
        source_type: SourceType::tsx(),
        ..Run::default()
    };
    let ran = tsx.go(source, |_, _| Answer::Unknown);
    assert!(ran.diagnostics.is_empty());
    assert_eq!(
        ran.asked,
        [(
            Ask::rejected(&[2322]).unwrap(),
            "classList={{ a: true }}".to_owned()
        )]
    );
    assert!(tsx.go(source, |_, _| Answer::Yes).diagnostics.is_empty());
    assert_eq!(tsx.go(source, |_, _| Answer::No).diagnostics.len(), 1);
    // `@ts-nocheck`: reported, unasked.
    let ran = tsx.go(&format!("// @ts-nocheck\n{source}"), |_, _| Answer::Unknown);
    assert_eq!(ran.diagnostics.len(), 1);
    assert!(ran.asked.is_empty());
    // JavaScript TypeScript may check.
    let unknown = Run {
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert!(
        unknown
            .go(source, |_, _| Answer::Unknown)
            .diagnostics
            .is_empty()
    );
}

// ---------------------------------------------------------------------------------------------
// Cost.

/// Linear in what it reports (the scaling kit's exact work, n/2n/4n): 1.x names in one
/// declaration and one per declaration (each with its fix's question), 1.x subpaths, removed
/// attributes on one element and across elements (gate-pr32 6's dense line and distinct
/// attributes), each reported; and a module with server functions beside the imports (gate2-pr32
/// 5's chain: no per-report scan of the server spans). The catalog's shapes
/// (`solid_scaling`, `siblings/removed-*@nocheck`) hold the rule's other paths on every
/// workload; these are the inputs every web compile refuses, which the catalog cannot hold.
#[test]
fn removed_api_scales() {
    use support::scaling::assert_linear;
    let run = |source: &String| Run::default().go(source, solid_2_0_4).diagnostics.len();
    type Shape = (&'static str, fn(usize) -> String, usize);
    let shapes: [Shape; 6] = [
        (
            "names",
            |n| {
                format!(
                    "import {{ {} }} from \"solid-js\";",
                    (0..n)
                        .map(|i| format!("createResource as c{i}, equalFn as e{i}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            },
            2,
        ),
        (
            "declarations",
            |n| {
                (0..n)
                    .map(|i| format!("import {{ onMount as m{i} }} from \"solid-js\";\n"))
                    .collect()
            },
            1,
        ),
        (
            "modules",
            |n| {
                (0..n)
                    .map(|i| format!("import {{ render as r{i} }} from \"solid-js/web\";\n"))
                    .collect()
            },
            1,
        ),
        (
            "attributes",
            |n| {
                format!(
                    "export const v = <div {}>x</div>;",
                    (0..n)
                        .map(|i| format!("attr:a{i}=\"x\" on:e{i}={{f}}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            },
            2,
        ),
        (
            "elements",
            |n| {
                format!(
                    "export const v = <main>{}</main>;",
                    "<div classList={{ a: true }} />".repeat(n)
                )
            },
            1,
        ),
        (
            "server-chain",
            |n| {
                format!(
                    "import {{ createResource }} from \"solid-js\";\nexport async function start() {{ \"use server\"; return f0(); }}\n{}function f{n}() {{ return 0; }}\n",
                    (0..n)
                        .map(|i| format!("function f{i}() {{ return f{}(); }}\n", i + 1))
                        .collect::<String>()
                )
            },
            0,
        ),
    ];
    for (name, build, per) in shapes {
        let n = 500;
        assert_eq!(
            run(&build(n)),
            if name == "server-chain" { 1 } else { per * n },
            "{name}"
        );
        assert_linear(&format!("removed-api {name}"), n, build, run);
    }
}

// ---------------------------------------------------------------------------------------------
// The context part.

/// Unchecked JavaScript as written (no uses added), its diagnostics' texts.
fn contexts(source: &str) -> Vec<String> {
    let run = Run {
        unused: true,
        ..Run::default()
    };
    let ran = run.go(source, solid_2_0_4);
    texts(source, &ran.diagnostics)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// eslint-plugin-solid 0.20.1's removed-api invalid #25 and #26 (lane A, proven on Solid
/// 2.0.4: `createContext` returns the provider itself, with no `Provider`, so the element
/// throws when it is created), and the shapes around them.
#[test]
fn a_context_s_provider() {
    for (source, expected) in [
        (
            "import { createContext } from \"solid-js\";\nconst Theme = createContext(\"light\");\nlet el = <Theme.Provider value=\"dark\"><App /></Theme.Provider>;",
            vec!["Theme.Provider"],
        ),
        (
            "import { createContext as cc } from \"solid-js\";\nconst Theme = cc();\nlet el = <Theme.Provider value=\"dark\" />;",
            vec!["Theme.Provider"],
        ),
        // In a component, beside the Solid 2 form and `useContext`.
        (
            "import { createContext, useContext } from \"solid-js\";\nconst Theme = createContext();\nexport function A() { return <Theme value=\"a\"><Theme.Provider value=\"b\" /></Theme>; }\nfunction B() { return useContext(Theme); }",
            vec!["Theme.Provider"],
        ),
        // Review-a (twin `context-twin.jsx`: both throw): a `const` alias names the same
        // object, which has no `Provider` either.
        (
            "import { createContext as make } from \"solid-js\";\nconst Theme = make(\"fallback\");\nconst Alias = Theme;\nexport const Indirect = () => <Alias.Provider value=\"app\" />;",
            vec!["Alias.Provider"],
        ),
        (
            "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst T = Theme;\nconst U = T;\nlet el = <><Theme.Provider value=\"dark\" /><U.Provider value=\"x\" /></>;",
            vec!["Theme.Provider", "U.Provider"],
        ),
    ] {
        assert_eq!(contexts(source), expected, "{source}");
    }
    let message = &Run {
        unused: true,
        ..Run::default()
    }
    .go(
        "import { createContext } from \"solid-js\";\nconst T = createContext();\nlet el = <T.Provider value={1} />;",
        solid_2_0_4,
    )
    .diagnostics[0]
        .message;
    assert!(
        message.contains("`T.Provider` is `undefined` in Solid 2")
            && message.contains("<T value={…}>"),
        "{message}"
    );
}

/// Review 6 B10: the message says what Solid 2 lacks (no `Provider` to call), not when a
/// throw comes: an argument may throw first (`Theme.Provider(stop())` throws `stop`'s error).
/// Code no build runs (`if (false) …`) is not reported.
#[test]
fn a_provider_call_says_what_is_missing_and_dead_code_is_silent() {
    let run = |source: &str| {
        Run {
            unused: true,
            ..Run::default()
        }
        .go(source, solid_2_0_4)
        .diagnostics
    };
    let argument = run(
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nfunction stop() { throw new Error(\"argument\"); }\ntry { Theme.Provider(stop()); } catch (error) { if (error.message !== \"argument\") throw error; }",
    );
    assert_eq!(argument.len(), 1);
    assert!(
        argument[0]
            .message
            .contains("no `Provider` function to call")
            && !argument[0].message.contains("TypeError"),
        "{}",
        argument[0].message
    );
    // The direct call (the control).
    assert_eq!(
        run("import { createContext } from \"solid-js\";\nconst Theme = createContext();\nTheme.Provider({ value: 1 });").len(),
        1
    );
    for source in [
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nif (false) Theme.Provider({ value: 1 });",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nif (false) { let el = <Theme.Provider value={1} />; }",
    ] {
        assert!(run(source).is_empty(), "{source}");
    }
}

#[test]
fn a_context_something_may_give_a_provider_is_silent() {
    for source in [
        // The Solid 2 form.
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nlet el = <Theme value=\"dark\" />;",
        // Something may give it a `Provider`: a member write, an export, a call it is handed
        // to, an alias.
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nTheme.Provider = (p) => p.children;\nlet el = <Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nexport const Theme = createContext();\nlet el = <Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nexport { Theme };\nlet el = <Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\npatch(Theme);\nlet el = <Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nObject.assign(Theme, { Provider: X });\nlet el = <Theme.Provider value=\"dark\" />;",
        // An alias something may give a `Provider` (review-a): the same object.
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst T = Theme;\nexport { T };\nlet el = <Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst T = Theme;\nT.Provider = X;\nlet el = <Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nlet T = Theme;\nlet el = <T.Provider value=\"dark\" />;",
        // `useContext` that is not Solid's.
        "import { createContext } from \"solid-js\";\nimport { useContext } from \"./mine\";\nconst Theme = createContext();\nuseContext(Theme);\nlet el = <Theme.Provider value=\"dark\" />;",
        // Not Solid's `createContext`: another module's, React's, a local one, a `let`.
        "import { createContext } from \"react\";\nconst Theme = createContext();\nlet el = <Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"./ctx\";\nconst Theme = createContext();\nlet el = <Theme.Provider value=\"dark\" />;",
        "const createContext = () => ({ Provider: (p) => p.children });\nconst Theme = createContext();\nlet el = <Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nlet Theme = createContext();\nlet el = <Theme.Provider value=\"dark\" />;",
        // Another member, a member's member, a context from another module.
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nlet el = <Theme.Consumer />;",
        "import { Theme } from \"./theme\";\nimport { createContext } from \"solid-js\";\nlet el = <Theme.Provider value=\"dark\" />;",
        // Not at the module's top level.
        "import { createContext } from \"solid-js\";\nfunction A() { const Theme = createContext(); return <Theme.Provider value=\"dark\" />; }",
    ] {
        assert!(contexts(source).is_empty(), "{source}");
    }
}

/// Review lane-a F5 (runtime: `createComponent: expected a component function but got
/// undefined`; `TypeError: aliases.t.Provider is not a function`): a module-level `const` object
/// literal holding the context, read only as `holder.key`, gives it no `Provider`; a call of
/// `.Provider` calls `undefined` as the element does.
#[test]
fn a_context_through_a_holder_or_a_call() {
    for (source, expected) in [
        (
            "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst nested = { Theme };\nlet el = <nested.Theme.Provider value=\"dark\" />;",
            vec!["nested.Theme.Provider"],
        ),
        (
            "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst aliases = { t: Theme };\nexport const v = aliases.t.Provider({ value: 1 });",
            vec!["aliases.t.Provider"],
        ),
        (
            "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nexport const v = Theme.Provider({ value: 1 });",
            vec!["Theme.Provider"],
        ),
        // The holder's other uses that give nothing: the context's own tag, `useContext`.
        (
            "import { createContext, useContext } from \"solid-js\";\nconst Theme = createContext();\nconst c = { Theme, \"x\": 1 };\nlet el = <c.Theme value=\"a\"><c.Theme.Provider value=\"b\" /></c.Theme>;\nfunction B() { return useContext(c.Theme); }",
            vec!["c.Theme.Provider"],
        ),
    ] {
        assert_eq!(contexts(source), expected, "{source}");
    }
    for source in [
        // The holder is read otherwise: handed on, exported, written, a method called on it
        // (`this`), spread; a key written twice; a computed key; `let`.
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst nested = { Theme };\npatch(nested);\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nexport const nested = { Theme };\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst nested = { Theme };\nnested.Theme.Provider = (p) => p.children;\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst nested = { Theme, give: function () { this.Theme.Provider = (p) => p.children; } };\nnested.give();\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst nested = { Theme };\nconst copy = { ...nested };\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst nested = { Theme, Theme: X };\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst nested = { [\"Theme\"]: Theme };\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nlet nested = { Theme };\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        // The context is written elsewhere; an optional call.
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nconst nested = { Theme };\nTheme.Provider = X;\nlet el = <nested.Theme.Provider value=\"dark\" />;",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nexport const v = Theme.Provider?.({ value: 1 });",
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nexport const v = Theme?.Provider({ value: 1 });",
    ] {
        assert!(contexts(source).is_empty(), "{source}");
    }
}

/// An alias of `solid-js` the host forwards: its `createContext` is not proven Solid's.
#[test]
fn a_context_under_an_alias_of_solid_is_silent() {
    let run = Run {
        unused: true,
        render: RenderConfig {
            aliases: Known::Known(vec![Alias::Text {
                find: "solid-js".to_owned(),
                replacement: "./my-solid".to_owned(),
            }]),
            ..Run::default().render
        },
        ..Run::default()
    };
    let ran = run.go(
        "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nlet el = <Theme.Provider value=\"dark\" />;",
        |_, _| Answer::Unknown,
    );
    assert!(ran.diagnostics.is_empty());
}

/// In a file TypeScript checks, TS2339 reports the member: asked, reported only where the type
/// layer says TypeScript reports nothing there (a context typed `any`).
#[test]
fn a_context_s_provider_where_typescript_checks_the_file() {
    let run = Run {
        unused: true,
        source_type: SourceType::tsx(),
        ..Run::default()
    };
    let source = "import { createContext } from \"solid-js\";\nconst Theme = createContext(\"light\");\nlet el = <Theme.Provider value=\"dark\" />;";
    let ran = run.go(source, |_, _| Answer::Unknown);
    assert!(ran.diagnostics.is_empty());
    assert!(
        matches!(ran.asked.as_slice(), [(Ask::SolidTwo, two), (Ask::Rejected(codes), token)]
            if two == "createContext" && codes.as_slice() == [2339] && token == "Theme.Provider"),
        "{:?}",
        ran.asked
    );
    let ran = run.go(source, |ask, _| match ask {
        Ask::Rejected(_) => Answer::No,
        Ask::SolidTwo => Answer::Yes,
        _ => Answer::Unknown,
    });
    assert_eq!(texts(source, &ran.diagnostics), ["Theme.Provider"]);
    let ran = run.go(source, |ask, _| match ask {
        Ask::Rejected(_) => Answer::Yes,
        Ask::SolidTwo => Answer::Yes,
        _ => Answer::Unknown,
    });
    assert!(ran.diagnostics.is_empty());
}

/// The 2026-12-10 corpus delta (eslint-plugin-solid's `test/valid/stores/context/counter.tsx`,
/// a Solid 1 lint fixture with no Solid installed): a context's `Provider` is missing only in
/// Solid 2, so a check-only host reports it only where every copy of `solid-js` the module can
/// load is proven Solid 2 (`Ask::SolidTwo`). A compile host too (review 5 B6): it emits JSX for
/// Solid 2.0.4's runtime, but `createContext` is the installed package's, which a legacy
/// package of a mixed workspace links to 1.x (a context with its `Provider`).
#[test]
fn a_context_s_provider_needs_solid_2_installed() {
    let source = "// @ts-nocheck\nimport { createSignal, createContext, useContext } from \"solid-js\";\nconst CounterContext = createContext();\nexport function CounterProvider(props) {\n  return <CounterContext.Provider value={1}>{props.children}</CounterContext.Provider>;\n}\nexport function useCounter() { return useContext(CounterContext); }\n";
    let run = Run {
        unused: true,
        source_type: SourceType::tsx(),
        ..Run::default()
    };
    for answer in [Answer::Unknown, Answer::No] {
        let ran = run.go(source, |ask, _| match ask {
            Ask::SolidTwo => answer,
            _ => Answer::Unknown,
        });
        assert!(ran.diagnostics.is_empty(), "{answer:?}");
    }
    let ran = run.go(source, solid_2_0_4);
    assert_eq!(texts(source, &ran.diagnostics), ["CounterContext.Provider"]);
    let compiled = Run {
        compiles: true,
        ..run
    };
    for answer in [Answer::Unknown, Answer::No] {
        let ran = compiled.go(source, |ask, _| match ask {
            Ask::SolidTwo => answer,
            _ => Answer::Unknown,
        });
        assert!(ran.diagnostics.is_empty(), "compiled, {answer:?}");
    }
    let ran = compiled.go(source, solid_2_0_4);
    assert_eq!(texts(source, &ran.diagnostics), ["CounterContext.Provider"]);
    // A plain call in a compiled module (review 5 B6's legacy probe): the same proof.
    let call = "// @ts-nocheck\nimport { createContext, createRoot } from \"solid-js\";\nconst Theme = createContext();\ncreateRoot(() => {\n  let out = Theme.Provider({ value: \"dark\", children: \"ok\" });\n  while (typeof out === \"function\") out = out();\n  console.log(out);\n});\n";
    let plain = Run {
        source_type: SourceType::mjs(),
        ..compiled
    };
    assert!(
        plain
            .go(call, |_, _| Answer::Unknown)
            .diagnostics
            .is_empty()
    );
    let ran = plain.go(call, solid_2_0_4);
    assert_eq!(texts(call, &ran.diagnostics), ["Theme.Provider"]);
}
