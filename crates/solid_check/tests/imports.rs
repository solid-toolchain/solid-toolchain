//! `solid/imports` on one module, the project host's answers given (`answer(ask, token)`): which
//! questions it asks where, what each outcome reports, and every fix's text. The answers'
//! agreement with Solid 2.0.4's packages is `solid_project`'s (`tests/checks.rs`) and
//! `solid_equiv`'s (`tests/imports.rs`, run in Node).

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Alias, Host, Known, RenderConfig};

const RULE: &str = "solid/imports";

struct Run {
    source_type: SourceType,
    /// The host's coverage for JavaScript with no pragma.
    programs: TypeScope,
    aliases: Known<Vec<Alias>>,
    /// Leave the imports as the source uses them (by default each gets a use).
    unused: bool,
}

impl Default for Run {
    fn default() -> Self {
        Run {
            source_type: SourceType::jsx(),
            programs: TypeScope::Unchecked,
            aliases: Known::Unknown,
            unused: false,
        }
    }
}

impl Run {
    /// The diagnostics, the questions asked `(ask, token)`, and the imported tokens recorded
    /// `(token, specifier, imported)`.
    #[allow(clippy::type_complexity)]
    fn go(
        &self,
        source: &str,
        answer: impl Fn(Ask, &str) -> Answer,
    ) -> (
        Vec<Diagnostic>,
        Vec<(Ask, String)>,
        Vec<(String, String, String)>,
    ) {
        // Every imported binding is used (after the text, so no span moves): the rule reports
        // only an import the module keeps a use of (`unused_imports_are_left_alone` aside).
        let used = if self.unused {
            source.to_owned()
        } else {
            support::with_uses(source, self.source_type)
        };
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, &used, self.source_type)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        let render = support::attesting(
            RenderConfig {
                aliases: self.aliases.clone(),
                ..RenderConfig::UNKNOWN
            },
            &AnalysisOptions::default(),
        );
        let options = AnalysisOptions {
            host: Host {
                programs: self.programs,
                render: &render,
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
        assert!(checked.diagnostics.is_empty(), "every case is a question");
        // Without a host, nothing: every case is gated.
        assert!(
            solid_check::run(
                &module,
                &facts,
                None,
                &options,
                &[solid_check::RuleSetting::new(check, Severity::Warning)]
            )
            .is_empty()
        );
        let text =
            |span: solid_kernel::Span| source[span.start as usize..span.end as usize].to_owned();
        let mut asked = Vec::new();
        let mut diagnostics = Vec::new();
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
        (diagnostics, asked, imported)
    }
}

/// The host's answers for Solid 2.0.4: these names are missing where they are written (each
/// in the other module), and the preferred module exports every one.
fn solid_2_0_4(ask: Ask, token: &str) -> Answer {
    const MISSING: [&str; 8] = [
        "render",
        "useHead",
        "createSignal",
        "onFlush",
        "createMemo",
        "\"useHead\"",
        "Portal",
        "hydrate",
    ];
    match ask {
        Ask::MissingExport if MISSING.contains(&token) => Answer::Yes,
        Ask::MissingExport => Answer::No,
        Ask::ExportedBy(_) => Answer::Yes,
        _ => Answer::Unknown,
    }
}

fn run(source: &str) -> Vec<Diagnostic> {
    Run::default().go(source, solid_2_0_4).0
}

/// The only report's fix applied; the result reports nothing more (the moved name is in its
/// module now, and every name still written in a module it is missing from is reported again).
fn fixed(source: &str) -> String {
    let diagnostics = run(source);
    assert_eq!(diagnostics.len(), 1, "{source}\n{diagnostics:#?}");
    assert_eq!(diagnostics[0].suggestions.len(), 1, "{source}");
    let fixed = diagnostics[0].suggestions[0].apply(source);
    let allocator = Allocator::default();
    solid_syntax::parse_source(&allocator, &fixed, SourceType::jsx())
        .unwrap_or_else(|error| panic!("{}: {fixed}", error.message));
    // The name moved: asked again where it now is, it is the preferred module's.
    let after = Run::default().go(&fixed, |ask, token| match ask {
        Ask::MissingExport => Answer::No,
        _ => solid_2_0_4(ask, token),
    });
    assert!(after.0.is_empty(), "{fixed}\n{:#?}", after.0);
    fixed
}

/// Reported, with no fix.
fn unfixed(source: &str) {
    let diagnostics = run(source);
    assert_eq!(diagnostics.len(), 1, "{source}\n{diagnostics:#?}");
    assert!(diagnostics[0].suggestions.is_empty(), "{source}");
}

#[test]
fn reported_only_where_the_written_module_lacks_the_name() {
    let source = "import { render } from \"@solidjs/web\";\nimport { createSignal, useHead, For } from \"solid-js\";\nimport { Show, untrack } from \"@solidjs/web\";\n";
    let (diagnostics, asked, imported) = Run::default().go(source, solid_2_0_4);
    // `useHead` is the one candidate there (`Show` and `untrack` from `@solidjs/web` are too,
    // but the host answers they are exported: re-exports, the same binding, silent).
    assert_eq!(support_spans(source, &diagnostics), ["useHead"]);
    assert_eq!(
        diagnostics[0].message,
        "Prefer importing useHead from \"@solidjs/web\"."
    );
    let missing: Vec<&str> = asked
        .iter()
        .filter(|(ask, _)| *ask == Ask::MissingExport)
        .map(|(_, token)| token.as_str())
        .collect();
    assert_eq!(missing, ["useHead", "Show", "untrack"]);
    // Each question's token names its import, for the host.
    assert_eq!(
        imported,
        [
            (
                "useHead".to_owned(),
                "solid-js".to_owned(),
                "useHead".to_owned()
            ),
            (
                "Show".to_owned(),
                "@solidjs/web".to_owned(),
                "Show".to_owned()
            ),
            (
                "untrack".to_owned(),
                "@solidjs/web".to_owned(),
                "untrack".to_owned()
            ),
        ]
    );
    // Unknown answers (no host, a module it cannot read): nothing.
    let (diagnostics, _, _) = Run::default().go(source, |_, _| Answer::Unknown);
    assert!(diagnostics.is_empty());
    // The fix only when the preferred module's export is proven.
    let (diagnostics, _, _) = Run::default().go(source, |ask, token| match ask {
        Ask::ExportedBy(_) => Answer::Unknown,
        _ => solid_2_0_4(ask, token),
    });
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
    let (diagnostics, _, _) = Run::default().go(source, |ask, token| match ask {
        Ask::ExportedBy(_) => Answer::No,
        _ => solid_2_0_4(ask, token),
    });
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

fn support_spans<'s>(source: &'s str, diagnostics: &[Diagnostic]) -> Vec<&'s str> {
    diagnostics
        .iter()
        .map(|diagnostic| &source[diagnostic.span.start as usize..diagnostic.span.end as usize])
        .collect()
}

/// A missing export is TypeScript's error (TS2305) where it checks the file: asked only where
/// the coverage fact proves it does not.
#[test]
fn only_where_typescript_does_not_check_the_file() {
    let source = "import { createSignal, useHead } from \"solid-js\";\n";
    let asks = |run: &Run, text: &str| -> Vec<Ask> {
        let (_, asked, _) = run.go(text, solid_2_0_4);
        asked.into_iter().map(|(ask, _)| ask).collect()
    };
    // TypeScript dialects, `// @ts-check`, a block comment (no pragma to TypeScript), a
    // checked program: never asked.
    for (text, source_type, programs) in [
        (source.to_owned(), SourceType::tsx(), TypeScope::Unchecked),
        (source.to_owned(), SourceType::ts(), TypeScope::Unchecked),
        (
            format!("// @ts-check\n{source}"),
            SourceType::jsx(),
            TypeScope::Unchecked,
        ),
        (
            format!("/* @ts-nocheck */\n{source}"),
            SourceType::tsx(),
            TypeScope::Unchecked,
        ),
        (source.to_owned(), SourceType::jsx(), TypeScope::Checked),
    ] {
        let run = Run {
            source_type,
            programs,
            ..Run::default()
        };
        assert!(asks(&run, &text).is_empty(), "{text}");
    }
    // `// @ts-nocheck`, JavaScript the coverage proves unchecked: asked at once.
    for (text, source_type) in [
        (format!("// @ts-nocheck\n{source}"), SourceType::tsx()),
        (source.to_owned(), SourceType::jsx()),
        (
            format!("#!/usr/bin/env node\n// @ts-check\n// @ts-nocheck\n{source}"),
            SourceType::jsx(),
        ),
    ] {
        let run = Run {
            source_type,
            ..Run::default()
        };
        assert_eq!(asks(&run, &text), [Ask::MissingExport], "{text}");
        assert_eq!(run.go(&text, solid_2_0_4).0.len(), 1, "{text}");
    }
    // Coverage unknown (gate-pr34 B: a file a checking program may reach through an import):
    // TypeScript may report the missing export itself, and a program that holds the file may
    // emit it (sol-pr34 4): nothing is asked, of the host or of the type layer.
    let run = Run {
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert!(asks(&run, source).is_empty());
}

#[test]
fn not_asked() {
    for source in [
        // The preferred module already, or not in the table.
        "import { createSignal, For, Hydration } from \"solid-js\";\nimport { render, Portal } from \"@solidjs/web\";",
        "import { something } from \"@solidjs/web\";",
        // Not Solid 2's two modules (`solid-js/web` is Solid 1's: out of scope), a namespace, a
        // default.
        "import { render } from \"solid-js/web\"; import { createStore } from \"solid-js/store\";",
        "import { createSignal } from \"@solidjs/signals\";",
        "import * as Web from \"@solidjs/web\"; Web.createSignal;",
        "import Web from \"@solidjs/web\";",
        // Re-exports and side-effect imports.
        "export { render } from \"solid-js\";",
        "export * from \"solid-js\";",
        "import \"solid-js\";",
        // Dynamic imports.
        "const { render } = await import(\"solid-js\");",
    ] {
        let (diagnostics, asked, _) = Run::default().go(source, solid_2_0_4);
        assert!(diagnostics.is_empty() && asked.is_empty(), "{source}");
    }
    // Types: TypeScript checks every file that can write one.
    for source in [
        "import type { render } from \"solid-js\";",
        "import { type render } from \"solid-js\";\nimport { createSignal } from \"solid-js\";",
    ] {
        let run = Run {
            source_type: SourceType::tsx(),
            ..Run::default()
        };
        let (_, asked, _) = run.go(&format!("// @ts-nocheck\n{source}"), solid_2_0_4);
        assert!(asked.is_empty(), "{source}");
    }
    // An alias the bundler applies to a Solid specifier (or a regular expression that may match one, or an entry it cannot describe): the
    // host's resolution may not be the build's.
    for aliases in [
        vec![Alias::Text {
            find: "solid-js".to_owned(),
            replacement: "./shim.js".to_owned(),
        }],
        vec![Alias::Regex {
            source: "solid".to_owned(),
            flags: String::new(),
        }],
        vec![Alias::Opaque],
    ] {
        let run = Run {
            aliases: Known::Known(aliases),
            ..Run::default()
        };
        let (_, asked, _) = run.go("import { render } from \"solid-js\";", solid_2_0_4);
        assert!(asked.is_empty());
    }
    let run = Run {
        aliases: Known::Known(vec![Alias::Text {
            find: "@/".to_owned(),
            replacement: "./src/".to_owned(),
        }]),
        ..Run::default()
    };
    assert_eq!(
        run.go("import { render } from \"solid-js\";", solid_2_0_4)
            .0
            .len(),
        1
    );
}

/// The fix moves the specifier as written; never around a comment.
#[test]
fn fixes() {
    let web = "import { Portal } from \"@solidjs/web\";\n";
    let cases = [
        // First, middle, last.
        (
            "import { render, createSignal, For } from \"solid-js\";\n",
            "import { Portal, render } from \"@solidjs/web\";\nimport { createSignal, For } from \"solid-js\";\n",
        ),
        (
            "import { createSignal, render, For } from \"solid-js\";\n",
            "import { Portal, render } from \"@solidjs/web\";\nimport { createSignal, For } from \"solid-js\";\n",
        ),
        (
            "import { createSignal, render } from \"solid-js\";\n",
            "import { Portal, render } from \"@solidjs/web\";\nimport { createSignal } from \"solid-js\";\n",
        ),
        // An alias and a string name, as written.
        (
            "import { createSignal, render as r } from \"solid-js\";\n",
            "import { Portal, render as r } from \"@solidjs/web\";\nimport { createSignal } from \"solid-js\";\n",
        ),
        (
            "import { \"useHead\" as h, createSignal } from \"solid-js\";\n",
            "import { Portal, \"useHead\" as h } from \"@solidjs/web\";\nimport { createSignal } from \"solid-js\";\n",
        ),
        // A trailing comma.
        (
            "import { createSignal, render, } from \"solid-js\";\n",
            "import { Portal, render } from \"@solidjs/web\";\nimport { createSignal, } from \"solid-js\";\n",
        ),
        // Alone in its declaration: the module rewritten, quotes and attributes kept.
        (
            "import { render as r } from 'solid-js';\n",
            "import { Portal } from \"@solidjs/web\";\nimport { render as r } from '@solidjs/web';\n",
        ),
        // Beside a default import: `{ }` stays, still an import of the module.
        (
            "import Solid, { render } from \"solid-js\";\n",
            "import { Portal, render } from \"@solidjs/web\";\nimport Solid, { } from \"solid-js\";\n",
        ),
    ];
    for (core, expected) in cases {
        let source = format!("{web}{core}");
        assert_eq!(fixed(&source), expected, "{source}");
    }
    // The preferred module imported without braces (a namespace, a default, for its effect):
    // a declaration of its own before this one.
    for target in [
        "import * as Solid from \"solid-js\";\n",
        "import \"solid-js\";\n",
    ] {
        let source = format!("{target}import {{ Portal, createSignal }} from \"@solidjs/web\";\n");
        assert_eq!(
            fixed(&source),
            format!(
                "{target}import {{ createSignal }} from \"solid-js\";\nimport {{ Portal }} from \"@solidjs/web\";\n"
            ),
        );
    }
    // A comment before this declaration may apply to the next statement: no new one there.
    unfixed(
        "import * as Solid from \"solid-js\";\n// @ts-ignore\nimport { Portal, createSignal } from \"@solidjs/web\";\n",
    );
    // A comment inside the declaration the specifier leaves (sol-pr34 5: it may be about the
    // specifier, and its comma may stand on either side of it), or inside the one it joins
    // (the name before a comment there would change): reported, no move.
    for core in [
        "import { render, /* keep */ createSignal } from \"solid-js\";\n",
        "import { createSignal, /* keep */ render } from \"solid-js\";\n",
        "import { render /* keep: this is the client entry */, createSignal } from \"solid-js\";\n",
        "import { render // keep\n, createSignal } from \"solid-js\";\n",
        "import { createSignal, // this comment needs its newline\n render } from \"solid-js\";\n",
        "import {\n  render, // the renderer\n  createSignal,\n} from \"solid-js\";\n",
        "import { createSignal, /* @__PURE__ */ render } from \"solid-js\";\n",
        "import /* core */ { createSignal, render } from \"solid-js\";\n",
        "import { createSignal, render } /* core */ from \"solid-js\";\n",
    ] {
        unfixed(&format!("{web}{core}"));
    }
    for target in [
        "import { Portal // Portal only\n} from \"@solidjs/web\";\n",
        "import { Portal /* the portal */ } from \"@solidjs/web\";\n",
        "import { /* the portal */ Portal } from \"@solidjs/web\";\n",
    ] {
        unfixed(&format!(
            "{target}import {{ createSignal, render }} from \"solid-js\";\n"
        ));
    }
    // A comment in a declaration of one name does not stop its module being rewritten: every
    // comment keeps its place and its neighbours.
    assert_eq!(
        fixed(&format!(
            "{web}import {{ /* the entry */ render }} from \"solid-js\"; // client\n"
        )),
        format!("{web}import {{ /* the entry */ render }} from \"@solidjs/web\"; // client\n")
    );
    // A comment after the declarations is outside both.
    assert_eq!(
        fixed(&format!(
            "{web}import {{ createSignal, render }} from \"solid-js\"; // core\n"
        )),
        "import { Portal, render } from \"@solidjs/web\";\nimport { createSignal } from \"solid-js\"; // core\n"
    );
    // Line breaks and a trailing comma in both lists.
    assert_eq!(
        fixed(
            "import {\n  Portal,\n} from \"@solidjs/web\";\nimport {\n  createSignal,\n  render,\n} from \"solid-js\";\n"
        ),
        "import {\n  Portal, render,\n} from \"@solidjs/web\";\nimport {\n  createSignal,\n} from \"solid-js\";\n"
    );
    // No value import of the preferred module (a type-only one does not count): no fix.
    unfixed("import { createSignal, render } from \"solid-js\";\n");
    let tsx = Run {
        source_type: SourceType::tsx(),
        ..Run::default()
    };
    let (diagnostics, _, _) = tsx.go(
        "// @ts-nocheck\nimport type { JSX } from \"@solidjs/web\";\nimport { createSignal, render } from \"solid-js\";\n",
        solid_2_0_4,
    );
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
    // Into the first named import of the module, past one that has no braces.
    assert_eq!(
        fixed(
            "import * as Web from \"@solidjs/web\";\nimport { Portal } from \"@solidjs/web\";\nimport { createSignal, render } from \"solid-js\";\n"
        ),
        "import * as Web from \"@solidjs/web\";\nimport { Portal, render } from \"@solidjs/web\";\nimport { createSignal } from \"solid-js\";\n"
    );
}

/// eslint-plugin-solid 0.20.1's `settings.solid.version: 2` cases, where TypeScript does not
/// check the file: the valid ones silent, the invalid ones (all missing exports) reported. The
/// plugin's fixes add an import of the other module; these files have none, so the module the
/// moved import would resolve to is not the host's to tell: no fix.
#[test]
fn eslint_plugin_solid() {
    for valid in [
        "import { createSignal, createStore, reconcile, merge } from \"solid-js\";",
        "import { render, Portal, Dynamic, isServer } from \"@solidjs/web\";",
        "import { createDeferred, createTrackedEffect, onFlush, until, from, Hydration, NoHydration } from \"solid-js\";\nimport { dynamic, clientOnly, useHead, getRequestEvent, redirect, respond } from \"@solidjs/web\";",
        "import { createStore } from \"solid-js/store\";",
    ] {
        assert!(run(valid).is_empty(), "{valid}");
    }
    for (invalid, reported) in [
        ("import { createSignal, useHead } from \"solid-js\";", 1),
        ("import { render, onFlush } from \"@solidjs/web\";", 1),
        ("import { render } from \"solid-js\";", 1),
        ("import { createSignal } from \"@solidjs/web\";", 1),
    ] {
        let diagnostics = run(invalid);
        assert_eq!(diagnostics.len(), reported, "{invalid}");
        assert!(diagnostics.iter().all(|d| d.suggestions.is_empty()));
    }
}

/// The table is eslint-plugin-solid 0.20.1's `v2` maps.
#[test]
fn the_plugins_table() {
    let core = [
        "createSignal",
        "createMemo",
        "createDeferred",
        "createStore",
        "createEffect",
        "createRenderEffect",
        "createTrackedEffect",
        "createProjection",
        "createOptimistic",
        "createOptimisticStore",
        "createReaction",
        "createRoot",
        "createOwner",
        "createContext",
        "useContext",
        "children",
        "lazy",
        "createUniqueId",
        "createErrorBoundary",
        "createLoadingBoundary",
        "createRevealOrder",
        "onCleanup",
        "onSettled",
        "onFlush",
        "untrack",
        "until",
        "from",
        "flush",
        "merge",
        "omit",
        "mapArray",
        "repeat",
        "getOwner",
        "getObserver",
        "runWithOwner",
        "isEqual",
        "isPending",
        "latest",
        "action",
        "reconcile",
        "snapshot",
        "resolve",
        "refresh",
        "flatten",
        "deep",
        "affects",
        "dynamicComponent",
        "isHydrating",
        "DEV",
        "For",
        "Repeat",
        "Show",
        "Switch",
        "Match",
        "Errored",
        "Loading",
        "Reveal",
        "Hydration",
        "NoHydration",
    ];
    let web = [
        "Portal",
        "Dynamic",
        "render",
        "hydrate",
        "isServer",
        "renderToString",
        "renderToStream",
        "generateHydrationScript",
        "HydrationScript",
        "dynamic",
        "clientOnly",
        "useHead",
        "getRequestEvent",
        "redirect",
        "reload",
        "respond",
        "httpStatus",
        "httpHeader",
    ];
    assert_eq!((core.len(), web.len()), (59, 18));
    for name in core {
        assert_eq!(
            solid_check::preferred_source(name),
            Some("solid-js"),
            "{name}"
        );
    }
    for name in web {
        assert_eq!(
            solid_check::preferred_source(name),
            Some("@solidjs/web"),
            "{name}"
        );
    }
    for name in ["JSX", "Component", "createResource", "useTransition", ""] {
        assert_eq!(solid_check::preferred_source(name), None);
    }
}

/// sol-pr32 1: a build that leaves Solid external (Vite's server build, a library build) drops
/// an import the module keeps no use of, and then nothing fails. Reported only where the
/// module keeps a use that may run (`CheckCx::import_use`); the host is not even asked
/// elsewhere.
#[test]
fn imports_the_module_does_not_keep_are_left_alone() {
    let run = Run {
        unused: true,
        ..Run::default()
    };
    let import = "import { render } from \"solid-js\";\n";
    for rest in [
        // Unused.
        "",
        // Behind a condition a build folds.
        "if (!import.meta.env.SSR) render(() => 1, document.body);\n",
        "if (process.env.NODE_ENV !== \"production\") render(() => 1, document.body);\n",
        // A type only.
        "/** @type {typeof render} */\nexport const r = null;\n",
        // In code the module shows unused.
        "function never() { render(() => 1, document.body); }\n",
        "const mount = () => render(() => 1, document.body);\n",
        "const x = render;\n",
        "render;\n",
        "let y;\ny = render;\n",
        "/*#__PURE__*/ render(() => 1, document.body);\n",
    ] {
        let source = format!("{import}{rest}");
        let (diagnostics, asked, _) = run.go(&source, solid_2_0_4);
        assert!(diagnostics.is_empty(), "{source}\n{diagnostics:#?}");
        assert!(asked.is_empty(), "{source}");
    }
    for rest in [
        "render(() => 1, document.body);\n",
        "export function mount() { render(() => 1, document.body); }\n",
        "export const mount = () => render(() => 1, document.body);\n",
        "export { render };\n",
        // Runtime data decides: no build folds it.
        "export function mount(props) { if (props.ready) render(() => 1, props.root); }\n",
        "function mount() { render(() => 1, document.body); }\nexport default mount;\n",
    ] {
        let source = format!("{import}{rest}");
        let (diagnostics, _, _) = run.go(&source, solid_2_0_4);
        assert_eq!(diagnostics.len(), 1, "{source}");
    }
}

/// #185: a use in a component's props or children is a use: Solid's transform hands it to the
/// component (`createComponent`'s props), which no build sees through, even where the module's
/// environment reads make its data conditions entangled (`isServer` reaching JSX). Any other
/// condition on the way still decides.
#[test]
fn a_use_handed_to_a_component_keeps_the_import() {
    let run = Run {
        unused: true,
        ..Run::default()
    };
    let answer = |ask: Ask, token: &str| match ask {
        Ask::MissingExport if token == "isServer" => Answer::Yes,
        _ => solid_2_0_4(ask, token),
    };
    // The file imports `@solidjs/web` already: the move adds no module (#72).
    let import =
        "import { Dynamic } from \"@solidjs/web\";\nimport { isServer } from \"solid-js\";\n";
    for rest in [
        "export const App = () => <Dynamic component=\"div\">{isServer ? <i /> : <b />}</Dynamic>;\n",
        "export const App = () => <Tabs active={1}>{isServer ? \"s\" : \"c\"}</Tabs>;\n",
        "export const App = () => <Foo x={isServer} />;\n",
        "export const App = () => <Foo render={() => isServer} />;\n",
        "export const App = () => <Foo><Bar>{[isServer]}</Bar></Foo>;\n",
    ] {
        let source = format!("{import}{rest}");
        let (diagnostics, asked, _) = run.go(&source, answer);
        assert_eq!(diagnostics.len(), 1, "{source}\n{asked:?}");
        let fixed = diagnostics[0].suggestions[0].apply(&source);
        assert!(
            fixed.contains("\nimport { isServer } from \"@solidjs/web\";\n"),
            "{fixed}"
        );
    }
    for rest in [
        // A condition the build may fold, inside the element or around it; a `<Show>`
        // `lowerShow` may rewrite into `when ? children : fallback` (`true ? "x" : isServer`
        // folds to `"x"`, and the import is dropped).
        "export const App = () => <Show when={true} fallback={isServer}>x</Show>;\n",
        "export const App = () => <Show when={1}>{isServer ? \"s\" : \"c\"}</Show>;\n",
        "export const App = () => <Foo>{import.meta.env.SSR ? null : isServer}</Foo>;\n",
        "export const App = () => import.meta.env.SSR || <Foo>{isServer}</Foo>;\n",
        // Runtime data in a module where the environment reaches JSX: entangled.
        "export const App = (props) => <Foo>{props.on && isServer}</Foo>;\n",
        "export const App = (props) => props.on && <Foo>{isServer}</Foo>;\n",
        // In code the module shows unused.
        "const view = <Foo>{isServer}</Foo>;\n",
        "export const App = () => <Dynamic component=\"div\" />;\n",
    ] {
        let source = format!("{import}{rest}");
        let (diagnostics, asked, _) = run.go(&source, answer);
        assert!(diagnostics.is_empty(), "{source}\n{diagnostics:#?}");
        assert!(asked.is_empty(), "{source}");
    }
}
