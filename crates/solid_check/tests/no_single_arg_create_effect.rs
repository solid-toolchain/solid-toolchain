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

const EFFECT: &str = "import { createEffect } from \"solid-js\";\n";
const SIGNALS: &str = "import { createEffect } from \"@solidjs/signals\";\n";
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

#[test]
fn one_function() {
    let source = r#"import { createEffect, createRenderEffect } from "solid-js";
createEffect(() => console.log(count()));
createRenderEffect(() => update(count()));
createEffect(() => count(), value => console.log(value));
createRenderEffect(count, update, { name: "x" });
"#;
    assert_eq!(
        reported(source),
        [
            "createEffect(() => console.log(count()))",
            "createRenderEffect(() => update(count()))"
        ]
    );
}

#[test]
fn messages_and_severity() {
    let source = r#"// @ts-nocheck
import { createEffect, createRenderEffect } from "solid-js";
createEffect(f);
createRenderEffect(f);
"#;
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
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
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    );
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
    let source = r#"import { createEffect as effect } from "solid-js";
import * as S from "solid-js";
import { createRenderEffect } from "@solidjs/signals";
import * as Signals from "@solidjs/signals";
import { createEffect as other } from "./effects";
import * as Web from "@solidjs/web";
effect(run);
(effect)(run);
S.createEffect(run);
S.createRenderEffect(run);
createRenderEffect(run);
Signals.createEffect(run);
effect?.(run);
effect();
S.createRenderEffect();
other(run);
Web.createEffect(run);
S.createTrackedEffect(run);
S.createMemo(run);
S["createEffect"](run);
function inner(effect) { effect(run); }
inner(run);
{ const effect = (f) => f(); effect(run); }
"#;
    assert_eq!(
        reported(source),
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
    let source = r#"import { createEffect, createMemo } from "solid-js";
const effect = createEffect;
const chained = (effect);
const rest = [];
effect(run);
chained(run);
export const App = () => { effect(run); };
createEffect(...[run]);
createEffect(...[...[run]], ...[]);
effect(...[run]);
createEffect(...[run, done]);
createEffect(...[run], ...rest);
createEffect(...[, run]);
createEffect(...rest);
{ const effect = createMemo; effect(run); }
const pick = globalThis.flag ? createEffect : createMemo;
pick(run);
let later = createEffect;
later(run);
export function Hoisted() { effect(run); }
export const early = () => tooLate(run);
const tooLate = createEffect;
"#;
    assert_eq!(
        reported(source),
        [
            "effect(run)",
            "chained(run)",
            "effect(run)",
            "createEffect(...[run])",
            "createEffect(...[...[run]], ...[])",
            "effect(...[run])",
        ]
    );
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
    let source = format!("{EFFECT}export function compute() {{ createEffect(run); }}\n");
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
        Run::render(build(Build::Server)).reported(&server),
        ["createEffect(run)"]
    );
    silent(&Run::default(), &server);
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
        format!("{IS_SERVER}export function f() {{ if (isServer) return; createEffect(run); }}\n"),
        "if (true) createEffect(run);\n".to_owned(),
        // A function: when it runs is not this rule's question.
        "export function App() { createEffect(run); return null; }\n".to_owned(),
        "const handler = () => createEffect(run);\nexport { handler };\n".to_owned(),
    ] {
        assert_eq!(
            run.reported(&format!("{EFFECT}{body}")),
            ["createEffect(run)"],
            "{body}"
        );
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
        "import * as S from \"solid-js\";\nS.createEffect(run);\n".to_owned(),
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
    // `@solidjs/signals` behind `isServer`: the server build's.
    let signals = format!(
        "{SIGNALS}{IS_SERVER}export const App = () => {{ if (isServer) createEffect(() => 1); return <p />; }};"
    );
    assert_eq!(
        asked(&server_render, TypeScope::Unchecked, false, &signals),
        (vec![], vec![vec![Ask::Loaded(Build::Server)]])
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
