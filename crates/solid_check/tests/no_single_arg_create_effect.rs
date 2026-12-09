//! `solid/no-single-arg-create-effect` on one module: the callee forms the call graph proves,
//! the build the host says runs the module (`RenderConfig::build`), the mode facts' reach in
//! it, and the coverage fact. The runtime's agreement (Solid 2.0.4, development and production,
//! DOM, hydration and SSR) is `solid_equiv`'s (`tests/no_single_arg_create_effect.rs`).

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::{Redirected, SolidPackage};
use solid_semantic::host::{
    Alias, AskRedirects, Build, Host, Known, OutputMode, Platform, RenderConfig, Unbuilt,
};

const RULE: &str = "solid/no-single-arg-create-effect";

/// The import, and `run`: a function declaration, so that reading the argument completes
/// (an undeclared `run` throws a `ReferenceError` before the call, and the rule, filtered on
/// `executes`, is silent: `the_call_must_run`).
const EFFECT: &str = "import { createEffect } from \"solid-js\";\nfunction run() {}\n";
const SIGNALS: &str = "import { createEffect } from \"@solidjs/signals\";\nfunction run() {}\n";
const IS_SERVER: &str = "import { isServer } from \"@solidjs/web\";\n";

/// How the module is checked.
#[derive(Clone)]
struct Run {
    source_type: SourceType,
    /// The host's coverage for JavaScript with no pragma.
    programs: TypeScope,
    render: RenderConfig,
    /// What the host's resolver says of the module's Solid specifiers.
    redirects: Redirected,
    /// The host says the module is a test runner's.
    test_module: bool,
}

impl Default for Run {
    /// A `.jsx` file no checking program holds, compiled for the client build.
    fn default() -> Self {
        Run {
            source_type: SourceType::jsx(),
            programs: TypeScope::Unchecked,
            render: client(),
            redirects: Redirected::NONE,
            test_module: false,
        }
    }
}

/// A DOM compile's configuration: the client build.
fn client() -> RenderConfig {
    build(Build::Client)
}

fn build(build: Build) -> RenderConfig {
    RenderConfig {
        build: Ok(build),
        ..RenderConfig::UNKNOWN
    }
}

impl Run {
    fn dialect(source_type: SourceType) -> Run {
        Run {
            source_type,
            ..Run::default()
        }
    }

    fn render(render: RenderConfig) -> Run {
        Run {
            render,
            ..Run::default()
        }
    }

    /// The reported texts, and the coverage questions left pending (`Ask::Checked`).
    fn go(&self, source: &str) -> (Vec<String>, usize) {
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, source, self.source_type)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        let redirects = || self.redirects;
        let options = AnalysisOptions {
            host: Host {
                programs: self.programs,
                render: &self.render,
                ask_redirects: Some(AskRedirects(&redirects)),
                test_module: self.test_module,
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
        let text =
            |span: solid_kernel::Span| source[span.start as usize..span.end as usize].to_owned();
        let found = checked
            .diagnostics
            .iter()
            .map(|diagnostic| {
                assert_eq!(diagnostic.code, RULE);
                assert!(diagnostic.suggestions.is_empty(), "no fix");
                text(diagnostic.span)
            })
            .collect();
        for case in &checked.pending {
            assert!(
                case.questions
                    .iter()
                    .all(|question| question.ask == Ask::Checked),
                "only the coverage question: {case:#?}"
            );
        }
        (found, checked.pending.len())
    }

    fn reported(&self, source: &str) -> Vec<String> {
        let (found, pending) = self.go(source);
        assert_eq!(pending, 0, "{source}");
        found
    }
}

fn reported(source: &str) -> Vec<String> {
    Run::default().reported(source)
}

#[track_caller]
fn silent(run: &Run, source: &str) {
    assert_eq!(run.go(source), (vec![], 0), "{source}");
}

/// What the rule reports on each of `calls`, each in a module of its own after `header`: a
/// reported call throws in the client build, so a later one in the same module never runs (and
/// is not reported: `the_call_must_run`).
fn each_alone(header: &str, calls: &[&str]) -> Vec<String> {
    calls
        .iter()
        .flat_map(|call| reported(&format!("{header}function run() {{}}\n{call}\n")))
        .collect()
}

#[test]
fn one_function() {
    let source = r#"import { createEffect, createRenderEffect } from "solid-js";
createEffect(() => console.log(count()));
createRenderEffect(() => update(count()));
createEffect(() => count(), value => console.log(value));
createRenderEffect(count, update, { name: "x" });
"#;
    // The first call throws in the client build: nothing after it runs.
    assert_eq!(
        reported(source),
        ["createEffect(() => console.log(count()))"]
    );
    assert_eq!(
        each_alone(
            "import { createEffect, createRenderEffect } from \"solid-js\";\n",
            &[
                "createEffect(() => console.log(count()));",
                "createRenderEffect(() => update(count()));",
                "createEffect(() => count(), value => console.log(value));",
                "createRenderEffect(count, update, { name: \"x\" });",
            ]
        ),
        [
            "createEffect(() => console.log(count()))",
            "createRenderEffect(() => update(count()))"
        ]
    );
}

#[test]
fn messages_and_severity() {
    // One call a module: the first throws, and what follows it never runs.
    let diagnostics: Vec<_> = ["createEffect(f);", "createRenderEffect(f);"]
        .iter()
        .flat_map(|call| {
            let source = format!(
                "// @ts-nocheck\nimport {{ createEffect, createRenderEffect }} from \"solid-js\";\nfunction f() {{}}\n{call}\n"
            );
            let allocator = Allocator::default();
            let module =
                solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
            let render = client();
            let options = AnalysisOptions {
                host: Host {
                    render: &render,
                    ..Host::default()
                },
                ..AnalysisOptions::default()
            };
            let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
            let check = solid_check::rule(RULE).unwrap();
            solid_check::run(
                &module,
                &facts,
                None,
                &options,
                &[solid_check::RuleSetting::new(check, Severity::Error)],
            )
        })
        .collect();
    assert_eq!(diagnostics.len(), 2);
    assert!(diagnostics[0].message.contains("`createEffect` takes"));
    assert!(
        diagnostics[1]
            .message
            .contains("`createRenderEffect` takes")
    );
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.severity == Severity::Error)
    );
}

/// The callee is a proven primitive (`Calls::primitive`): the import binding itself, under any
/// local name and in parentheses, or a namespace import's member written directly; from
/// `solid-js` or `@solidjs/signals`.
#[test]
fn solid_callees_only() {
    let header = r#"import { createEffect as effect } from "solid-js";
import * as S from "solid-js";
import { createRenderEffect } from "@solidjs/signals";
import * as Signals from "@solidjs/signals";
import { createEffect as other } from "./effects";
import * as Web from "@solidjs/web";
"#;
    assert_eq!(
        each_alone(
            header,
            &[
                "effect(run);",
                "(effect)(run);",
                "S.createEffect(run);",
                "S.createRenderEffect(run);",
                "createRenderEffect(run);",
                "Signals.createEffect(run);",
                "effect?.(run);",
                "effect();",
                "S.createRenderEffect();",
                "other(run);",
                "Web.createEffect(run);",
                "S.createTrackedEffect(run);",
                "S.createMemo(run);",
                "S[\"createEffect\"](run);",
                "function inner(effect) { effect(run); }\ninner(run);",
                "{ const effect = (f) => f(); effect(run); }",
            ]
        ),
        [
            "effect(run)",
            "(effect)(run)",
            "S.createEffect(run)",
            "S.createRenderEffect(run)",
            "createRenderEffect(run)",
            "Signals.createEffect(run)",
            "effect?.(run)",
        ]
    );
}

/// C9 (#77 items 4 and 5): a chain of `const` aliases read where each holds its value, and a
/// spread array literal's elements; nothing else.
#[test]
fn const_aliases_and_spread_literals() {
    let header = r#"import { createEffect, createMemo } from "solid-js";
const effect = createEffect;
const chained = (effect);
const rest = [];
"#;
    let calls = [
        "effect(run);",
        "chained(run);",
        "export const App = () => { effect(run); };",
        "createEffect(...[run]);",
        "createEffect(...[...[run]], ...[]);",
        "effect(...[run]);",
        "createEffect(...[run, done]);",
        "createEffect(...[run], ...rest);",
        "createEffect(...[, run]);",
        "createEffect(...rest);",
        "{ const effect = createMemo; effect(run); }",
        "const pick = globalThis.flag ? createEffect : createMemo;\npick(run);",
        "let later = createEffect;\nlater(run);",
        "export function Hoisted() { effect(run); }",
        "export const early = () => tooLate(run);\nconst tooLate = createEffect;",
    ];
    // The rule's own logic (`PrimitiveCall::identified`, `PrimitiveCall::arity`).
    assert_eq!(
        solid_check::unfiltered(|| each_alone(header, &calls)),
        [
            "effect(run)",
            "chained(run)",
            "effect(run)",
            "createEffect(...[run])",
            "createEffect(...[...[run]], ...[])",
            "effect(...[run])",
        ]
    );
    // What `executes` proves runs: not the exported arrow that returns nothing (no component:
    // whether it is ever called is an unseen caller's), nor a spread (it runs the array's
    // iterator, a built-in the module may replace: the call may get other arguments, or never
    // happen).
    assert_eq!(each_alone(header, &calls), ["effect(run)", "chained(run)"]);
}

#[test]
fn not_reported() {
    for source in [
        // Two functions, options, an effect bundle.
        r#"import { createEffect } from "solid-js"; createEffect(a, b); createEffect(a, b, { defer: true }); createEffect(a, { effect: b, error: c });"#,
        // A spread may pass both.
        r#"import { createEffect } from "solid-js"; createEffect(...fns);"#,
        // Not Solid's, or a removed 1.x module.
        r#"const createEffect = (f) => f(); createEffect(run);"#,
        r#"import { createEffect } from "solid-js/web"; createEffect(run);"#,
        r#"import { createEffect } from "solid-js/store"; createEffect(run);"#,
        // Through an alias the facts do not prove (`const_aliases_and_spread_literals`).
        r#"import { createEffect } from "solid-js"; let g = createEffect; g(run);"#,
        r#"import { createEffect } from "solid-js"; const o = { createEffect }; o.createEffect(run);"#,
        r#"import { createEffect } from "solid-js"; createEffect.call(null, run);"#,
        // Solid 2's one-function effect.
        r#"import { createTrackedEffect } from "solid-js"; createTrackedEffect(run);"#,
        // A tagged template is no call of it.
        r#"import { createEffect } from "solid-js"; createEffect`run`;"#,
    ] {
        silent(&Run::default(), source);
    }
    // A type-only import binds no value.
    silent(
        &Run {
            programs: TypeScope::Unchecked,
            ..Run::dialect(SourceType::tsx())
        },
        "// @ts-nocheck\nimport type { createEffect } from \"solid-js\";\ncreateEffect(run);\n",
    );
}

/// TypeScript rejects every reported call (TS2554) where it checks the file: only a file the
/// coverage fact proves unchecked is reported, and an unknown one asks the type layer
/// (`Ask::Checked`), silent without one.
#[test]
fn only_where_typescript_does_not_check() {
    let body = format!("{EFFECT}createEffect(run);\n");
    let one = vec!["createEffect(run)".to_owned()];
    // A TypeScript dialect: TypeScript's error.
    for source_type in [SourceType::tsx(), SourceType::ts()] {
        silent(&Run::dialect(source_type), &body);
    }
    // `// @ts-check`: checked, whatever the host says.
    silent(&Run::default(), &format!("// @ts-check\n{body}"));
    // `// @ts-nocheck`: unchecked in any dialect, whatever the host says.
    for source_type in [SourceType::tsx(), SourceType::jsx()] {
        let run = Run {
            programs: TypeScope::Checked,
            ..Run::dialect(source_type)
        };
        assert_eq!(run.reported(&format!("// @ts-nocheck\n{body}")), one);
    }
    // A pragma after the first statement is not one.
    silent(
        &Run::dialect(SourceType::tsx()),
        &format!("{body}// @ts-nocheck\n"),
    );
    // JavaScript with no pragma: the host's coverage decides.
    assert_eq!(reported(&body), one);
    assert_eq!(Run::dialect(SourceType::mjs()).reported(&body), one);
    let checked = Run {
        programs: TypeScope::Checked,
        ..Run::default()
    };
    silent(&checked, &body);
    // Unknown (gate-pr23 B: JavaScript a checked program may import): the type layer is asked,
    // and only its "unchecked" reports.
    let unknown = Run {
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert_eq!(unknown.go(&body), (vec![], 1));
    // Nothing is asked for a call that is not reported anyway.
    assert_eq!(
        unknown.go(&format!(
            "{EFFECT}{IS_SERVER}if (isServer) createEffect(run);\n"
        )),
        (vec![], 0)
    );
}

/// The pragmas as TypeScript reads them (`solid_semantic::pragmas`; sol-pr23 P1): only `//`
/// comments before the first token, the name exact up to whitespace or `:`, compared without
/// case, the last one winning. Where TypeScript checks the file the call is its TS2554.
#[test]
fn pragmas_as_typescript_reads_them() {
    let body = format!("{EFFECT}createEffect(run);\n");
    let one = vec!["createEffect(run)".to_owned()];
    for (header, source_type, expected) in [
        // A block comment is no pragma: the `.ts` is checked.
        ("/* @ts-nocheck */\n", SourceType::ts(), vec![]),
        // The last pragma wins: checked.
        ("// @ts-nocheck\n// @ts-check\n", SourceType::jsx(), vec![]),
        // A directive is the first token: the pragma after it is none.
        (
            "\"use strict\";\n// @ts-nocheck\n",
            SourceType::tsx(),
            vec![],
        ),
        // Any case, `///`: checked.
        ("// @TS-CHECK\n", SourceType::jsx(), vec![]),
        ("/// @ts-check\n", SourceType::jsx(), vec![]),
        // Any case, a `:` suffix: unchecked.
        ("// @TS-NOCHECK\n", SourceType::ts(), one.clone()),
        (
            "// @ts-nocheck: intentional\n",
            SourceType::ts(),
            one.clone(),
        ),
        (
            "// @ts-check\n// @ts-nocheck\n",
            SourceType::jsx(),
            one.clone(),
        ),
    ] {
        let source = format!("{header}{body}");
        let run = Run {
            programs: TypeScope::Checked,
            ..Run::dialect(source_type)
        };
        assert_eq!(run.go(&source), (expected, 0), "{source}");
    }
    // A directive line spelled like the pragma, not canonically (TypeScript 6 and 7 may read
    // it apart: #170 reviews): whether TypeScript checks the file is unknowable, so the rule
    // is silent, nothing reported and nothing asked, whatever the host's programs say.
    for pragma in [
        "// @ts-nocheckish",
        "// @ts-check2",
        "//\u{a0}@ts-nocheck",
        "// @ts-check\n// @ts-nocheck2",
    ] {
        for (source_type, programs) in [
            (SourceType::ts(), TypeScope::Checked),
            (SourceType::jsx(), TypeScope::Unchecked),
            (SourceType::jsx(), TypeScope::Unknown),
        ] {
            let source = format!("{pragma}\n{body}");
            let run = Run {
                programs,
                ..Run::dialect(source_type)
            };
            assert_eq!(run.go(&source), (vec![], 0), "{source}");
        }
    }
    // Prose that mentions the pragma is no directive line: a canonical pragma before it decides
    // (round 2 review: `// @ts-check` then prose duplicated TS2554 where the project does not
    // check JavaScript; `// @ts-nocheck` then prose dropped the report).
    for (pragma, expected) in [("// @ts-check", vec![]), ("// @ts-nocheck", one.clone())] {
        for prose in [
            "// Documentation mentions ts-check here.",
            "// TODO: drop @ts-nocheck once typed",
            "// see ts-nocheck",
        ] {
            let source = format!("{pragma}\n{prose}\n{body}");
            for programs in [TypeScope::Checked, TypeScope::Unchecked, TypeScope::Unknown] {
                let run = Run {
                    programs,
                    ..Run::dialect(SourceType::jsx())
                };
                assert_eq!(run.go(&source), (expected.clone(), 0), "{source}");
            }
        }
    }
}

/// `solid-js`'s server entry runs a one-function effect (`serverEffect`): reported only where
/// the host proves the client build runs the module (gate-pr23 A, sol-pr23 P1). With no
/// known build, a module may be one only the server loads, whatever it shows.
#[test]
fn solid_js_in_the_client_build_only() {
    let source =
        format!("{EFFECT}export const App = () => {{ createEffect(run); return <p />; }};\n");
    assert_eq!(reported(&source), ["createEffect(run)"]);
    silent(&Run::render(build(Build::Server)), &source);
    for render in [
        RenderConfig::UNKNOWN,
        // A server render exists: the project does not say which modules each build loads.
        RenderConfig {
            server_render: Known::Known(true),
            ..RenderConfig::UNKNOWN
        },
        // A universal renderer's.
        RenderConfig {
            generate: Known::Known(OutputMode::Universal),
            server_render: Known::Known(false),
            ..RenderConfig::UNKNOWN
        },
        // The project's output mode is not its modules' build.
        RenderConfig {
            generate: Known::Known(OutputMode::Dom),
            ..RenderConfig::UNKNOWN
        },
    ] {
        silent(&Run::render(render), &source);
    }
}

/// `@solidjs/signals` has one implementation under every condition: it throws in either build.
#[test]
fn signals_in_any_build() {
    let source = format!("{SIGNALS}createEffect(run);\n");
    for render in [client(), build(Build::Server), RenderConfig::UNKNOWN] {
        assert_eq!(Run::render(render).reported(&source), ["createEffect(run)"]);
    }
    // With the build unknown, only where it runs in both.
    let guarded = format!("{SIGNALS}{IS_SERVER}if (!isServer) createEffect(run);\n");
    silent(&Run::render(RenderConfig::UNKNOWN), &guarded);
    assert_eq!(Run::default().reported(&guarded), ["createEffect(run)"]);
    silent(&Run::render(build(Build::Server)), &guarded);
    let server = format!("{SIGNALS}{IS_SERVER}if (isServer) createEffect(run);\n");
    assert_eq!(
        solid_check::unfiltered(|| Run::render(build(Build::Server)).reported(&server)),
        ["createEffect(run)"]
    );
    // The rule filters on the client build's `executes` (it runs `solid-js` there): a call only
    // the server build runs is never reported (a missed report).
    silent(&Run::render(build(Build::Server)), &server);
    silent(&Run::default(), &server);
    // A report that rests on the server build's run asks `executes` there too: an IIFE that
    // throws only on the server before the call (the mode facts say `Runs` there; the call
    // never runs).
    let iife = format!(
        "{SIGNALS}{IS_SERVER}if (isServer) (() => {{ throw 0; }})();\ncreateEffect(run);\n"
    );
    assert_eq!(Run::default().reported(&iife), ["createEffect(run)"]);
    for render in [build(Build::Server), RenderConfig::UNKNOWN] {
        silent(&Run::render(render), &iife);
    }
}

/// Whether the call runs in the client build is the mode facts' (M): `isServer` imported by name
/// from `@solidjs/web` is bound per build; every test M does not fold is unknown, and silent.
/// gate-pr23 A's reproducers, and the shapes the old markers missed.
#[test]
fn modes_decide_the_client_build() {
    let run = Run::default();
    for body in [
        // The named guard, aliased or not, and its early return.
        format!("{IS_SERVER}if (isServer) createEffect(run);\n"),
        "import { isServer as ssr } from \"@solidjs/web\";\nif (ssr) { createEffect(run); }\n"
            .to_owned(),
        format!("{IS_SERVER}export function f() {{ if (!isServer) return; createEffect(run); }}\n"),
        format!("{IS_SERVER}if (!isServer) {{}} else {{ createEffect(run); }}\n"),
        format!("{IS_SERVER}export const f = () => isServer ? createEffect(run) : null;\n"),
        format!("{IS_SERVER}isServer && createEffect(run);\n"),
        // A namespace member, a bundler flag: not folded (issue #74), unknown.
        "import * as web from \"@solidjs/web\";\nif (web.isServer) createEffect(run);\n".to_owned(),
        "if (import.meta.env.SSR) createEffect(run);\n".to_owned(),
        "if (typeof window === \"undefined\") createEffect(run);\n".to_owned(),
        // Runtime data: may never run.
        "export function f(flag) { if (flag) createEffect(run); }\n".to_owned(),
        // Never: a constant test, dead code, an unreferenced declaration.
        "if (false) createEffect(run);\n".to_owned(),
        "export function f() { return; createEffect(run); }\n".to_owned(),
        "function unused() { createEffect(run); }\n".to_owned(),
        // A function nothing runs.
        "const unused = () => createEffect(run);\n".to_owned(),
        // Server-only code: a server function.
        "export async function load() { \"use server\"; createEffect(run); }\n".to_owned(),
    ] {
        silent(&run, &format!("{EFFECT}{body}"));
    }
    for body in [
        // Client code: reported, `isServer` elsewhere included.
        format!("{IS_SERVER}if (!isServer) createEffect(run);\n"),
        format!("{IS_SERVER}if (isServer) {{}}\ncreateEffect(run);\n"),
        format!("{IS_SERVER}if (isServer) throw 0;\ncreateEffect(run);\n"),
        format!(
            "{IS_SERVER}export const App = () => {{ if (isServer) return <p />; createEffect(run); return <p />; }};\n"
        ),
        "if (true) createEffect(run);\n".to_owned(),
        // A component: under the owner's lifetime premise, an importer renders it.
        "export function App() { createEffect(run); return <p />; }\n".to_owned(),
    ] {
        assert_eq!(
            run.reported(&format!("{EFFECT}{body}")),
            ["createEffect(run)"],
            "{body}"
        );
    }
    // A function no entry of the module calls (not a component): whether it ever runs is an
    // unseen caller's. The mode facts alone prove the call runs whenever the function does, and
    // the rule's own logic reports it; `executes` does not prove the function is invoked.
    for body in [
        format!("{IS_SERVER}export function f() {{ if (isServer) return; createEffect(run); }}\n"),
        "const handler = () => createEffect(run);\nexport { handler };\n".to_owned(),
        // Not component-shaped (no JSX returned).
        "export function App() { createEffect(run); return null; }\n".to_owned(),
    ] {
        let source = format!("{EFFECT}{body}");
        assert_eq!(
            solid_check::unfiltered(|| run.reported(&source)),
            ["createEffect(run)"],
            "{body}"
        );
        silent(&run, &source);
    }
}

/// A bundler alias that may redirect a Solid specifier (gate-pr23 A's compatibility module):
/// no Solid identity is proven (`CheckCx::solid_host`).
#[test]
fn not_through_a_redirected_solid() {
    let source = format!("{EFFECT}createEffect(run);\n");
    for alias in [
        Alias::Text {
            find: "solid-js".to_owned(),
            replacement: "./compat.js".to_owned(),
        },
        Alias::Regex {
            source: "^solid".to_owned(),
            flags: String::new(),
        },
        Alias::Opaque,
    ] {
        silent(
            &Run::render(RenderConfig {
                aliases: Known::Known(vec![alias]),
                ..client()
            }),
            &source,
        );
    }
    // An alias for the project's own sources leaves Solid alone.
    let run = Run::render(RenderConfig {
        aliases: Known::Known(vec![Alias::Text {
            find: "@".to_owned(),
            replacement: "./src".to_owned(),
        }]),
        ..client()
    });
    assert_eq!(run.reported(&source), ["createEffect(run)"]);
}

/// The build a project's modules run in (`RenderConfig::resolved_with`): known only with no
/// server render and a DOM output, from what the resolver resolves for (gate-pr23 A:
/// `--platform node` runs `solid-js`'s server entry; opus-pr23-r2 B2: with `--conditions`
/// too); each other case with its own reason; a compile's own wins.
#[test]
fn the_project_build() {
    const DEFAULTS: Option<&[&str]> = None;
    let no_server = RenderConfig {
        server_render: Known::Known(false),
        ..RenderConfig::UNKNOWN
    };
    let resolved = |render: &RenderConfig, platform, conditions: Option<&[&str]>| {
        render
            .clone()
            .resolved_with(platform, conditions)
            .module_build()
    };
    assert_eq!(
        resolved(&no_server, Platform::Browser, DEFAULTS),
        Ok(Build::Client)
    );
    assert_eq!(
        resolved(&no_server, Platform::Node, DEFAULTS),
        Ok(Build::Server)
    );
    // opus-pr23-r2 B2: Node resolves with `node` whatever conditions are listed.
    assert_eq!(
        resolved(&no_server, Platform::Node, Some(&["development"])),
        Ok(Build::Server)
    );
    assert_eq!(
        resolved(&no_server, Platform::Browser, Some(&["node"])),
        Err(Unbuilt::Conditions)
    );
    assert_eq!(
        resolved(&RenderConfig::UNKNOWN, Platform::Browser, DEFAULTS),
        Err(Unbuilt::Unstated)
    );
    assert_eq!(RenderConfig::UNKNOWN.module_build(), Err(Unbuilt::Unstated));
    let server = RenderConfig {
        server_render: Known::Known(true),
        ..RenderConfig::UNKNOWN
    };
    assert_eq!(
        resolved(&server, Platform::Browser, DEFAULTS),
        Err(Unbuilt::ServerRender)
    );
    // The output mode's reason, whatever the server render (opus-pr23-r2 follow-ups 2 and 6):
    // never "the host does not say".
    for (generate, reason) in [
        (OutputMode::Ssr, Unbuilt::ServerOutput),
        (OutputMode::Universal, Unbuilt::Universal),
        (
            OutputMode::Dynamic(vec!["div".to_owned()]),
            Unbuilt::Universal,
        ),
    ] {
        for server_render in [Known::Known(false), Known::Known(true), Known::Unknown] {
            let render = RenderConfig {
                generate: Known::Known(generate.clone()),
                server_render: server_render.clone(),
                ..RenderConfig::UNKNOWN
            };
            for platform in [Platform::Browser, Platform::Node] {
                assert_eq!(
                    resolved(&render, platform, DEFAULTS),
                    Err(reason),
                    "{generate:?} {server_render:?}"
                );
            }
            // Before a host resolves it, too.
            assert_eq!(render.module_build(), Err(reason), "{generate:?}");
        }
    }
    // A DOM output, stated: as none stated.
    let dom = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        ..no_server.clone()
    };
    assert_eq!(
        resolved(&dom, Platform::Browser, DEFAULTS),
        Ok(Build::Client)
    );
    // A build the host knows already (a compile's own) is kept, and wins over a layer under it.
    assert_eq!(
        resolved(&build(Build::Server), Platform::Browser, DEFAULTS),
        Ok(Build::Server)
    );
    assert_eq!(
        build(Build::Client).over(server.clone()).module_build(),
        Ok(Build::Client)
    );
    let universal = RenderConfig {
        build: Err(Unbuilt::Universal),
        ..RenderConfig::UNKNOWN
    };
    assert_eq!(
        universal.over(build(Build::Client)).module_build(),
        Err(Unbuilt::Universal)
    );
    assert_eq!(
        RenderConfig::UNKNOWN
            .over(build(Build::Server))
            .module_build(),
        Ok(Build::Server)
    );

    let source = format!("{EFFECT}createEffect(run);\n");
    let project = |platform, conditions: Option<&[&str]>| {
        Run::render(no_server.clone().resolved_with(platform, conditions))
    };
    assert_eq!(
        project(Platform::Browser, DEFAULTS).reported(&source),
        ["createEffect(run)"]
    );
    silent(&project(Platform::Node, DEFAULTS), &source);
    // B2's reproducer: `platform: "node"`, `conditions: ["development"]`.
    silent(&project(Platform::Node, Some(&["development"])), &source);
    silent(&project(Platform::Browser, Some(&["node"])), &source);
    silent(&project(Platform::Browser, Some(&["bun"])), &source);
    assert_eq!(
        project(Platform::Node, Some(&["browser"])).reported(&source),
        ["createEffect(run)"]
    );
    // `@solidjs/signals` throws in every build: reported whatever the platform says.
    let signals = format!("{SIGNALS}createEffect(run);\n");
    for run in [
        project(Platform::Node, Some(&["development"])),
        project(Platform::Browser, Some(&["node"])),
    ] {
        assert_eq!(run.reported(&signals), ["createEffect(run)"]);
    }
}

/// `solid-js` 2.0.4's entry for a platform and the conditions a project lists
/// (`Build::of_resolution`): its `exports` order (`worker`, `browser`, `deno`, `node`, ...,
/// `default`), with `node` always holding under Node. Every row is executed against the
/// package in `solid_equiv` (`solid_js_entries_as_node_bun_and_esbuild_resolve_them`).
#[test]
fn solid_js_entry_by_resolution() {
    use Platform::{Browser, Node};
    let unknown = Err(Unbuilt::Conditions);
    for (platform, conditions, expected) in [
        (Browser, None, Ok(Build::Client)),
        (Node, None, Ok(Build::Server)),
        (Browser, Some(&["browser", "import"][..]), Ok(Build::Client)),
        (Browser, Some(&["default"][..]), Ok(Build::Client)),
        (Browser, Some(&["import", "module"][..]), Ok(Build::Client)),
        (Browser, Some(&["development"][..]), Ok(Build::Client)),
        (Browser, Some(&["react-native"][..]), Ok(Build::Client)),
        (Browser, Some(&[][..]), Ok(Build::Client)),
        (Browser, Some(&["worker", "browser"][..]), Ok(Build::Server)),
        (Browser, Some(&["worker"][..]), Ok(Build::Server)),
        (Browser, Some(&["browser", "node"][..]), Ok(Build::Client)),
        (Browser, Some(&["node", "browser"][..]), Ok(Build::Client)),
        (Browser, Some(&["browser", "deno"][..]), Ok(Build::Client)),
        // A browser bundler adds `browser`, the runtime named does not: not known.
        (Browser, Some(&["node", "import"][..]), unknown),
        (Browser, Some(&["deno"][..]), unknown),
        (Browser, Some(&["bun"][..]), unknown),
        (Browser, Some(&["workerd"][..]), unknown),
        (Browser, Some(&["edge-light", "development"][..]), unknown),
        // Node: `node` holds whatever is listed (opus-pr23-r2 B2).
        (Node, Some(&["development"][..]), Ok(Build::Server)),
        (Node, Some(&["production"][..]), Ok(Build::Server)),
        (Node, Some(&[][..]), Ok(Build::Server)),
        (
            Node,
            Some(&["import", "module", "default"][..]),
            Ok(Build::Server),
        ),
        (Node, Some(&["deno"][..]), Ok(Build::Server)),
        (Node, Some(&["bun"][..]), Ok(Build::Server)),
        (Node, Some(&["worker"][..]), Ok(Build::Server)),
        (Node, Some(&["browser", "worker"][..]), Ok(Build::Server)),
        (Node, Some(&["browser"][..]), Ok(Build::Client)),
        (
            Node,
            Some(&["browser", "development"][..]),
            Ok(Build::Client),
        ),
    ] {
        assert_eq!(
            Build::of_resolution(platform, conditions),
            expected,
            "{platform:?} {conditions:?}"
        );
    }
}

/// opus-pr23-r2 B1: a Solid specifier the host's own resolver sends elsewhere than the
/// package's installed copy (`Host::redirects`: a `tsconfig.json` `paths` pattern, a
/// workspace package of that name) proves no identity, whichever specifier it is: Solid's
/// packages import each other. `solid_project`'s and `solid_resolve`'s tests hold what the
/// resolver answers.
#[test]
fn not_through_a_resolver_redirect() {
    let sources = [
        format!("{EFFECT}createEffect(run);\n"),
        format!("{SIGNALS}createEffect(run);\n"),
        "import * as S from \"solid-js\";\nfunction run() {}\nS.createEffect(run);\n".to_owned(),
    ];
    for source in &sources {
        assert_eq!(Run::default().reported(source).len(), 1, "{source}");
        for package in SolidPackage::ALL {
            let run = Run {
                redirects: Redirected::NONE.with(package),
                ..Run::default()
            };
            silent(&run, source);
        }
        let run = Run {
            redirects: Redirected::ALL,
            ..Run::default()
        };
        silent(&run, source);
    }
}

/// A test runner's module (`Host::test_module`, a project host's by the file's path): the
/// runner's environment picks `solid-js`'s entry (Vitest's `environment: "node"` the
/// server's), so its build is unknown whatever the project's (opus-pr23-r2 follow-up 4).
/// `@solidjs/signals` throws in every build.
#[test]
fn a_test_runner_s_module() {
    let run = Run {
        test_module: true,
        ..Run::default()
    };
    silent(&run, &format!("{EFFECT}createEffect(run);\n"));
    assert_eq!(
        run.reported(&format!("{SIGNALS}createEffect(run);\n")),
        ["createEffect(run)"]
    );
    // Under a guard only one build runs: unknown which, so silent.
    silent(
        &run,
        &format!("{SIGNALS}{IS_SERVER}if (!isServer) createEffect(run);\n"),
    );
    for (path, expected) in [
        ("/app/src/counter.test.jsx", true),
        ("/app/src/counter.spec.tsx", true),
        ("/app/src/__tests__/counter.jsx", true),
        ("/app/test/counter.js", true),
        ("/app/src/counter_test.ts", true),
        ("/app/src/counter-test.mjs", true),
        ("/app/src/test-counter.js", true),
        ("/app/src/test.js", true),
        ("C:\\app\\src\\counter.test.jsx", true),
        ("counter.test.jsx", true),
        ("/app/src/counter.jsx", false),
        ("/app/src/latest.jsx", false),
        ("/app/src/contest.jsx", false),
        ("/app/src/tests.jsx", false),
        ("/app/src/attest/counter.jsx", false),
        ("/app/src/test.utils/counter.jsx", false),
    ] {
        assert_eq!(solid_semantic::host::test_module(path), expected, "{path}");
    }
}

/// eslint-plugin-solid 0.20.1's suite: every valid case silent, every invalid one reported.
#[test]
fn eslint_plugin_solid() {
    for valid in [
        "import { createEffect } from \"solid-js\";\ncreateEffect(() => count(), (value) => console.log(value));",
        "import { createEffect } from \"solid-js\";\ncreateEffect(count, (value) => console.log(value), { name: \"logger\" });",
        "import { createRenderEffect } from \"solid-js\";\ncreateRenderEffect(() => count(), (value) => update(value));",
    ] {
        silent(&Run::default(), valid);
    }
    for invalid in [
        "import { createEffect } from \"solid-js\";\ncreateEffect(() => console.log(count()));",
        "import { createRenderEffect } from \"solid-js\";\ncreateRenderEffect(() => update(count()));",
    ] {
        assert_eq!(reported(invalid).len(), 1, "{invalid}");
    }
}

/// The type layer's answer settles a pending case: reported only on "unchecked".
#[test]
fn the_coverage_answer_settles() {
    let source = format!("{EFFECT}createEffect(run);\n");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::jsx()).unwrap();
    let render = client();
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unknown,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    assert_eq!(checked.pending.len(), 1);
    let case = &checked.pending[0];
    assert!(
        !case.resolve(|_| Answer::No).is_empty(),
        "unchecked: reported"
    );
    assert!(
        case.resolve(|_| Answer::Yes).is_empty(),
        "checked: TypeScript's"
    );
    assert!(
        case.resolve(|_| Answer::Unknown).is_empty(),
        "unknown: silent"
    );
}

/// The rule under a project host that answers which builds load the module
/// (`Host::answers_loaded`): its reports, and the questions of each case left to the host.
fn asked(
    render: &RenderConfig,
    programs: TypeScope,
    test_module: bool,
    source: &str,
) -> (Vec<String>, Vec<Vec<Ask>>) {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
    let options = AnalysisOptions {
        host: Host {
            programs,
            render,
            test_module,
            answers_loaded: true,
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
    let text = |span: solid_kernel::Span| source[span.start as usize..span.end as usize].to_owned();
    (
        checked.diagnostics.iter().map(|d| text(d.span)).collect(),
        checked
            .pending
            .iter()
            .map(|case| {
                // The gate holds the diagnostic in the outcome that reports it.
                assert_eq!(case.yes.len() + case.no.len(), 1, "{case:#?}");
                case.questions.iter().map(|question| question.ask).collect()
            })
            .collect(),
    )
}

/// The build fact (`solid_project::builds`): where the host's build is unknown only for want of
/// its module graph, the report is gated on `Ask::Loaded`, for the build the call throws in;
/// nowhere else.
#[test]
fn gated_on_the_project_s_graph() {
    let call =
        format!("{EFFECT}export const App = () => {{ createEffect(() => 1); return <p />; }};");
    let unstated = RenderConfig::UNKNOWN;
    let server_render = RenderConfig {
        server_render: Known::Known(true),
        ..RenderConfig::UNKNOWN
    };
    for render in [&unstated, &server_render] {
        // `solid-js`: the client build; unchecked, the gate alone.
        assert_eq!(
            asked(render, TypeScope::Unchecked, false, &call),
            (vec![], vec![vec![Ask::Loaded(Build::Client)]])
        );
        // Coverage unknown: the gate and the coverage question.
        assert_eq!(
            asked(render, TypeScope::Unknown, false, &call),
            (vec![], vec![vec![Ask::Loaded(Build::Client), Ask::Checked]])
        );
        // TypeScript checks it: nothing.
        assert_eq!(
            asked(render, TypeScope::Checked, false, &call),
            (vec![], vec![])
        );
    }
    // `@solidjs/signals` behind `isServer`: the server build's, which the rule's own logic
    // gates on the server's graph; filtered on the client build's `executes`, never reported.
    let signals = format!(
        "{SIGNALS}{IS_SERVER}export const App = () => {{ if (isServer) createEffect(() => 1); return <p />; }};"
    );
    assert_eq!(
        solid_check::unfiltered(|| asked(&server_render, TypeScope::Unchecked, false, &signals)),
        (vec![], vec![vec![Ask::Loaded(Build::Server)]])
    );
    assert_eq!(
        asked(&server_render, TypeScope::Unchecked, false, &signals),
        (vec![], vec![])
    );
    // Never asked: a test runner's file, a universal output, a server output mode, conditions
    // that pick different entries, a known build (reported, or not, at once).
    let universal = RenderConfig {
        generate: Known::Known(OutputMode::Universal),
        ..RenderConfig::UNKNOWN
    };
    let ssr = RenderConfig {
        generate: Known::Known(OutputMode::Ssr),
        ..RenderConfig::UNKNOWN
    };
    let conditions = RenderConfig {
        build: Err(Unbuilt::Conditions),
        ..RenderConfig::UNKNOWN
    };
    assert_eq!(
        asked(&unstated, TypeScope::Unchecked, true, &call),
        (vec![], vec![])
    );
    for render in [&universal, &ssr, &conditions] {
        assert_eq!(
            asked(render, TypeScope::Unchecked, false, &call),
            (vec![], vec![])
        );
    }
    assert_eq!(
        asked(&client(), TypeScope::Unchecked, false, &call),
        (vec!["createEffect(() => 1)".to_owned()], vec![])
    );
    assert_eq!(
        asked(&build(Build::Server), TypeScope::Unchecked, false, &call),
        (vec![], vec![])
    );
}

/// The call must run (research F1: the rule declares `Needs::executes(Build::Client)`, so it
/// reports a call only where `executes` proves it runs in the client build: the call's own
/// operands, its callee and its argument, evaluated and completed, and everything its function
/// evaluates before it). #253, the review bank's shapes (`solid_equiv::bank`: S2, S3, S8, S9)
/// and the implementer's checklist's (§S), each silent where `createEffect` is never called,
/// beside a twin that is reported. The runtime's agreement is `solid_equiv`'s
/// (`tests/no_single_arg_create_effect.rs`, "the call never runs").
#[test]
fn the_call_must_run() {
    const HEAD: &str = "// @ts-nocheck\nimport { createEffect, createMemo, createStore, Show, For } from \"solid-js\";\n";
    let run = Run::dialect(SourceType::tsx());
    let app = |body: &str| format!("export const App = () => {{\n  {body}\n  return <p />;\n}};\n");
    let site = "createEffect(() => {});";
    let reported = |module: &str| {
        let source = format!("{HEAD}{module}");
        assert_eq!(run.reported(&source).len(), 1, "{source}");
    };
    let silent = |module: &str| silent(&run, &format!("{HEAD}{module}"));

    // #253, as filed: a caught IIFE that throws before the call.
    silent(&app(
        "try { (() => { throw 0; })(); createEffect(() => {}); } catch {}",
    ));

    // A one-function effect throws in the client build: the one after it never runs. (Each is
    // reported alone: `one_function`.)
    reported(
        "createEffect(() => {}, () => {});\ncreateEffect(() => {});\ncreateEffect(() => {});\n",
    );

    // (shape, the call never runs, the same carrier with the call running).
    for (shape, dead, live) in [
        (
            "<Show when={false}> (M14 K-Show: a truthy literal runs its children)",
            "const Inner = () => { @S@ return null; };\nexport const App = () => <Show when={false}><Inner /></Show>;\n".to_owned(),
            "const Inner = () => { @S@ return null; };\nexport const App = () => <Show when={true}><Inner /></Show>;\n".to_owned(),
        ),
        // S2, the bank's.
        ("after-return", app("return; @S@"), app("@S@")),
        (
            "after-break",
            app("__bank: { break __bank; @S@ }"),
            app("__bank: { @S@ }"),
        ),
        (
            "after-throw",
            app("try { throw 0; @S@ } catch {}"),
            app("try { @S@ } catch (e) { throw e; }"),
        ),
        (
            "after-throwing-iife",
            app("try { (() => { throw 0; })(); @S@ } catch {}"),
            app("try { (() => {})(); @S@ } catch (e) { throw e; }"),
        ),
        // S2, the checklist's.
        (
            "a helper that throws",
            app("function assertServer() { throw 0; }\n  assertServer();\n  @S@"),
            app("function assertServer() {}\n  assertServer();\n  @S@"),
        ),
        (
            "an argument that throws",
            app("createEffect((() => { throw 0; })());"),
            app("createEffect((() => () => {})());"),
        ),
        (
            "an undeclared argument",
            app("createEffect(run);"),
            app("function run() {}\n  createEffect(run);"),
        ),
        (
            "a TDZ read of the argument",
            "createEffect(later);\nconst later = () => {};\n".to_owned(),
            "const later = () => {};\ncreateEffect(later);\n".to_owned(),
        ),
        (
            "createStore(null)",
            app("createStore(null);\n  @S@"),
            app("createStore({});\n  @S@"),
        ),
        (
            "a lazy memo's options",
            app("createMemo(() => { throw 0; }, { lazy: true });\n  @S@"),
            app("createMemo(() => 1);\n  @S@"),
        ),
        // S2: a local component that throws before the call, the module rendering it.
        (
            "a destructured prop the render does not pass",
            "const Inner = ({ a: { b } }) => { @S@ return null; };\nexport const App = () => <div><Inner /></div>;\n".to_owned(),
            "const Inner = (props) => { @S@ return null; };\nexport const App = () => <div><Inner /></div>;\n".to_owned(),
        ),
        (
            "a default that throws, for a parameter Solid never passes",
            "const Inner = (props, x = (() => { throw 0; })()) => { @S@ return null; };\nexport const App = () => <div><Inner /></div>;\n".to_owned(),
            "const Inner = (props) => { @S@ return null; };\nexport const App = () => <div><Inner /></div>;\n".to_owned(),
        ),
        // S8: the module replaces the exported component before any importer renders it.
        (
            "an exported component replaced",
            "export function App() { @S@ return <p />; }\nApp = () => <p />;\n".to_owned(),
            "export function App() { @S@ return <p />; }\nexport const Other = () => <p />;\n"
                .to_owned(),
        ),
        (
            "the module throws after the component",
            format!("{}throw 0;\n", app("@S@")),
            app("@S@"),
        ),
        // S3, the bank's: a local function, never called, then called directly (F1-D).
        (
            "uncalled-arrow",
            app("const __bankNever = () => { @S@ };"),
            app("const __bankNever = () => { @S@ }; __bankNever();"),
        ),
        (
            "uncalled-function",
            app("function __bankNever() { @S@ }"),
            app("function __bankNever() { @S@ } __bankNever();"),
        ),
        // S3, the checklist's: a generator's call runs none of its body.
        (
            "a generator called",
            app("function* g() { @S@ }\n  g();"),
            app("function g() { @S@ }\n  g();"),
        ),
        // S8, the bank's: a binding written is no plain binding, so no direct call of it.
        (
            "reassigned-before-call",
            app("let __bankF = () => { @S@ }; __bankF = () => {}; __bankF();"),
            app("let __bankF = () => { @S@ }; __bankF();"),
        ),
    ] {
        let dead = dead.replace("@S@", site);
        let live = live.replace("@S@", site);
        assert_eq!(
            run.go(&format!("{HEAD}{dead}")),
            (vec![], 0),
            "{shape}: {dead}"
        );
        reported(&live);
    }

    // (shape, the call never runs, the same carrier with the call running): carriers
    // `executes` does not follow yet (an array method's callback, `Function.prototype.call`:
    // neither is an entry or a site of F1), so the live carrier is silent too (a missed report), and the twin is the call as written.
    for (shape, dead, live) in [
        // S3, the bank's.
        (
            "empty-foreach",
            app("([] as number[]).forEach(() => { @S@ });"),
            app("[0].forEach(() => { @S@ });"),
        ),
        // S3, the checklist's.
        (
            "sort of one element",
            app("[1].sort(() => { @S@ });"),
            app("[1, 2].sort(() => { @S@ });"),
        ),
        (
            "<For each={[]}>",
            "const Inner = () => { @S@ return null; };\nexport const App = () => <For each={[]}>{() => <Inner />}</For>;\n".to_owned(),
            "const Inner = () => { @S@ return null; };\nexport const App = () => <For each={[0]}>{() => <Inner />}</For>;\n".to_owned(),
        ),
        (
            "a wrapper that drops its children",
            "const Wrap = (props) => <p />;\nconst Inner = () => { @S@ return null; };\nexport const App = () => <Wrap><Inner /></Wrap>;\n".to_owned(),
            "const Wrap = (props) => <p>{props.children}</p>;\nconst Inner = () => { @S@ return null; };\nexport const App = () => <Wrap><Inner /></Wrap>;\n".to_owned(),
        ),
        // S2: a sibling rendered first (no component's render is proven to complete).
        (
            "a sibling component that throws first",
            "const Boom = () => { throw 0; };\nconst Inner = () => { @S@ return null; };\nexport const App = () => <div><Boom /><Inner /></div>;\n".to_owned(),
            "const Boom = () => null;\nconst Inner = () => { @S@ return null; };\nexport const App = () => <div><Boom /><Inner /></div>;\n".to_owned(),
        ),
        // S8, the bank's and the checklist's.
        (
            "a local component replaced before it renders",
            "let Inner = () => { @S@ return null; };\nInner = () => null;\nexport const App = () => <div><Inner /></div>;\n".to_owned(),
            "let Inner = () => { @S@ return null; };\nexport const App = () => <div><Inner /></div>;\n".to_owned(),
        ),
        // S9, the bank's and the checklist's.
        (
            "own-foreach",
            app("const __bankXs = [0]; __bankXs.forEach = () => {}; __bankXs.forEach(() => { @S@ });"),
            app("const __bankXs = [0]; __bankXs.forEach(() => { @S@ });"),
        ),
        (
            "own-call",
            app("const __bankG = () => { @S@ }; __bankG.call = (() => {}) as any; __bankG.call(null);"),
            app("const __bankG = () => { @S@ }; __bankG.call(null);"),
        ),
        (
            "Array.prototype.forEach replaced",
            app("Array.prototype.forEach = () => {};\n  [0].forEach(() => { @S@ });"),
            app("[0].forEach(() => { @S@ });"),
        ),
        (
            "the array iterator replaced under a spread",
            app("Array.prototype[Symbol.iterator] = function* () { yield () => {}; yield () => {}; };\n  createEffect(...[() => {}]);"),
            app("createEffect(...[() => {}]);"),
        ),
    ] {
        let dead = dead.replace("@S@", site);
        let live = live.replace("@S@", site);
        assert_eq!(run.go(&format!("{HEAD}{dead}")), (vec![], 0), "{shape}: {dead}");
        assert_eq!(run.go(&format!("{HEAD}{live}")), (vec![], 0), "{shape} (live): {live}");
    }
    reported(&app(site));
    // The span asked is the call's, not its statement's: what the statement does after the
    // call (a binding, an assignment, a `return`) is not a predecessor of the call.
    reported(&app("const handle = createEffect(() => {});"));
    reported(&app("let handle;\n  handle = createEffect(() => {});"));
    reported("export const App = () => createEffect(() => {}) && <p />;\n");
    reported(&format!(
        "const Inner = () => {{ {site} return null; }};\nexport const App = () => <div><Inner /></div>;\n"
    ));
}

/// M14 P0: a module defining a context at its top level is loaded (`createContext` of `solid-js`
/// completes where F4 vouches for `Symbol`), so its exported component is an entry and its
/// one-function effect, which throws in the client build, is reported; not where the module
/// may replace `Symbol` (`createContext` may then throw at load: nothing renders).
#[test]
fn a_context_module_is_loaded() {
    let context = "import { createContext } from \"solid-js\";\nconst Ctx = createContext(0);\n";
    let source = format!(
        "{EFFECT}{context}export const App = () => {{ createEffect(run); return <p />; }};\n"
    );
    assert_eq!(reported(&source), ["createEffect(run)"]);
    silent(
        &Run::default(),
        &format!(
            "{EFFECT}{context}export const S = Symbol;\nexport const App = () => {{ createEffect(run); return <p />; }};\n"
        ),
    );
}

/// M14-P2: a `merge` or `omit` of `solid-js` before the call completes (`executes`), given
/// literal sources and the props a render hands the component, so the call after it runs and
/// is reported; beside each, a twin whose `merge`/`omit` throws in Solid 2.0.4 (`$PROXY in`
/// a truthy primitive or `undefined`, a direct call's number for props), silent. The runtime's
/// agreement is `solid_equiv`'s (`tests/executes.rs`, `VIEWS`).
#[test]
fn merge_and_omit_before_the_call() {
    const HEAD: &str = "// @ts-nocheck\nimport { createEffect, merge, omit } from \"solid-js\";\n";
    let run = Run::dialect(SourceType::tsx());
    let site = "createEffect(() => {});";
    for (shape, dead, live) in [
        (
            "merge of defaults and the props",
            "export function App(props) { const p = merge(5, props); @S@ return <p />; }",
            "export function App(props) { const p = merge({ a: 1 }, props); @S@ return <p />; }",
        ),
        (
            "omit of the props",
            "export function App(props) { const p = omit(undefined, \"a\"); @S@ return <p />; }",
            "export function App(props) { const p = omit(props, \"a\"); @S@ return <p />; }",
        ),
        (
            "a local component's props",
            "function row(props) { merge({ a: 1 }, props); @S@ return 1; }\nexport function App() { row(5); return <p />; }",
            "function Row(props) { merge({ a: 1 }, props); @S@ return null; }\nexport function App() { return <div><Row /></div>; }",
        ),
    ] {
        let dead = format!("{HEAD}{}", dead.replace("@S@", site));
        let live = format!("{HEAD}{}", live.replace("@S@", site));
        assert_eq!(run.go(&dead), (vec![], 0), "{shape}: {dead}");
        assert_eq!(run.reported(&live).len(), 1, "{shape}: {live}");
    }
}

/// Fact F1-Q: a call in a timer's or a microtask's callback runs in the client build (entered
/// from the event loop), so it is reported there; its twins (cleared, a module that may not
/// end) are not.
#[test]
fn in_a_timer_callback_f1q() {
    let header = "// @ts-nocheck\nimport { createEffect } from \"solid-js\";\n";
    for (code, expected) in [
        ("setTimeout(() => { createEffect(() => 1); });", 1),
        ("queueMicrotask(() => { createEffect(() => 1); });", 1),
        (
            "export function App() { setTimeout(() => { createEffect(() => 1); }); return <p />; }",
            1,
        ),
        (
            "const id = setTimeout(() => { createEffect(() => 1); });\nclearTimeout(id);",
            0,
        ),
        (
            "setTimeout(() => { createEffect(() => 1); });\nwhile (true) {}",
            0,
        ),
        ("setTimeout(() => { null.x; createEffect(() => 1); });", 0),
        ("setTimeout(() => { createEffect(() => 1); });\nclose();", 0),
    ] {
        let source = format!("{header}{code}\n");
        let (found, _) = Run::dialect(SourceType::jsx()).go(&source);
        assert_eq!(found.len(), expected, "{code}: {found:?}");
    }
}

/// The scheduler runs while evaluating the enclosing call's arguments. The callee's
/// reference is written before the registration, but its body runs after it.
#[test]
fn a_call_holding_a_registration_can_starve_it() {
    for schedule in ["setTimeout", "queueMicrotask", "Promise.resolve().then"] {
        for invocation in [
            format!("const id = finish({schedule}(() => {{ createEffect(() => 1); }}));"),
            format!("finish`x${{{schedule}(() => {{ createEffect(() => 1); }})}}`;"),
        ] {
            let setup = "import { createEffect } from \"solid-js\";";
            silent(
                &Run::default(),
                &format!(
                    "{setup}\nfunction finish() {{ while (Date.now() > 0) {{}} }}\n{invocation}"
                ),
            );
            let control = format!("{setup}\nfunction finish() {{}}\n{invocation}");
            assert_eq!(reported(&control).len(), 1, "{control}");
        }
    }
}

#[test]
fn a_dead_loop_in_the_registration_statement_does_not_starve_it() {
    let source = "import { createEffect } from \"solid-js\";\nif (true) {\n  if (false) { while (Date.now() > 0) {} }\n  setTimeout(() => { createEffect(() => 1); });\n}";
    assert_eq!(reported(source).len(), 1, "{source}");
}

/// Fact M6, piece P4: a component an insert container of the client build's template renders
/// runs there (the client half of `!isServer ? <C /> : null`), once what the template runs
/// before the insert completes; its dynamic attributes are computed after the inserts where
/// the host attests the effect wrapper. Runtime twins: `solid_equiv`'s `inserts`.
#[test]
fn in_an_insert_container_of_the_client_build() {
    const HEAD: &str = "// @ts-nocheck\nimport { createEffect, createSignal } from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\nconst [cond] = createSignal(false);\nfunction C() { createEffect(() => {}); return null; }\n";
    let dom = |effect_wrapper: Known<bool>| Run {
        source_type: SourceType::tsx(),
        render: RenderConfig {
            build: Ok(Build::Client),
            generate: Known::Known(OutputMode::Dom),
            effect_wrapper,
            ..RenderConfig::UNKNOWN
        },
        ..Run::default()
    };
    let app = |jsx: &str| format!("{HEAD}export function App() {{ return {jsx}; }}\n");
    let on = dom(Known::Known(true));
    for jsx in [
        "<div>{!isServer ? <C /> : null}</div>",
        "<div>{!isServer && <C />}</div>",
        "<div title={null.x}>{!isServer ? <C /> : null}</div>",
        "<div>{\"t\"}<i />{!isServer ? <C /> : null}{null.x}</div>",
    ] {
        assert_eq!(on.reported(&app(jsx)), ["createEffect(() => {})"], "{jsx}");
    }
    for jsx in [
        "<div>{null.x}{!isServer ? <C /> : null}</div>",
        "<div onClick={null.x}>{!isServer ? <C /> : null}</div>",
        "<div data-x={/*@static*/ null.x}>{!isServer ? <C /> : null}</div>",
        "<div><span {...cond} />{!isServer ? <C /> : null}</div>",
        "<div>{isServer ? <C /> : null}</div>",
        "<div>{cond() && <C />}</div>",
        "<div>{() => <C />}</div>",
    ] {
        silent(&on, &app(jsx));
    }
    // Without the effect wrapper attested, a dynamic attribute may be set before the insert.
    silent(
        &dom(Known::Unknown),
        &app("<div title={null.x}>{!isServer ? <C /> : null}</div>"),
    );
    assert_eq!(
        dom(Known::Unknown).reported(&app("<div>{!isServer ? <C /> : null}</div>")),
        ["createEffect(() => {})"]
    );
    // Without the DOM output attested: silent.
    silent(
        &Run::dialect(SourceType::tsx()),
        &app("<div>{!isServer ? <C /> : null}</div>"),
    );
}

/// Ruling Mount (adviser rulings §7, `Entries::mount`) is opt-in, one reader at a time (its own
/// PR, with the J delta gate): this rule does not take it yet. A call in a thunk or a `<For>`
/// row of an exported component's returned value runs where an importer reads it
/// (`executes`' Mount-tagged answer: `tests/executes.rs`, `MOUNTS`, `FORS`), but the rule asks
/// the shared answer: silent there, while the same call in the body is reported.
#[test]
fn does_not_take_ruling_mount_yet() {
    let header = "import { createEffect, For } from \"solid-js\";\nfunction run() {}\n";
    assert_eq!(
        reported(&format!(
            "{header}export function App() {{ createEffect(run); return <p />; }}\n"
        )),
        ["createEffect(run)"]
    );
    silent(
        &Run::default(),
        &format!(
            "{header}export function App() {{ return [<p />, () => {{ createEffect(run); return 1; }}]; }}\n"
        ),
    );
    silent(
        &Run::default(),
        &format!(
            "{header}export function App() {{ return <For each={{[1]}}>{{(i) => {{ createEffect(run); return null; }}}}</For>; }}\n"
        ),
    );
}

/// Re-review of lane B, blocker 1 (twin `rereview-b/observe-cross-effect.jsx`): a store write
/// in the module body warns, and a diagnostics listener another module subscribed may throw
/// there, so the one-argument `createEffect` after it is reached only where no host read a
/// module that reaches such a hook (`RenderConfig::uninstrumented`: the project host reads
/// `subscribe.js`'s listener and refutes the premise; with no host's reading, an ordinary
/// program's premise holds, the owner's ruling of 2026-12-10).
#[test]
fn an_effect_after_a_store_write_needs_no_instrumentation_rereview_b() {
    let code = "import \"./support/subscribe.js\";\nimport { createEffect, createStore } from \"solid-js\";\nconst [state] = createStore({ first: 0 });\nstate.first = 1;\ncreateEffect(() => 1);\n";
    let refuted = Run::render(RenderConfig {
        uninstrumented: solid_semantic::host::Uninstrumented::REFUTED,
        ..client()
    });
    assert_eq!(refuted.reported(code), Vec::<String>::new(), "{code}");
    assert_eq!(reported(code), ["createEffect(() => 1)"], "{code}");
    let attested = Run::render(RenderConfig {
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..client()
    });
    assert_eq!(attested.reported(code), ["createEffect(() => 1)"], "{code}");
}
