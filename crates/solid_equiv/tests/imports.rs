//! `solid/imports` against Solid 2.0.4: every shape the rule reports and the important ones it
//! leaves alone, checked by the project host over the **installed** packages (`solid-js`,
//! `@solidjs/web`, `@solidjs/signals` 2.0.4 from `pnpm install`, resolved and summarized as
//! `solid-check` does it, the packages loaded on demand), then run by Node as ES modules:
//!
//! - a reported import must fail to link before the fix (`SyntaxError: … does not provide an
//!   export named …`): the import is broken, not a style;
//! - its fix (when offered) must link, and each binding it moved must be the preferred module's
//!   own export (`===` the export of `solid-js` or `@solidjs/web` imported by name);
//! - a silent probe (a name `@solidjs/web` re-exports from `solid-js`, gate-pr34 A) must link,
//!   and the binding it imports must be the other module's same export.
//!
//! Each probe runs under the browser conditions (the checker's default platform, Node with
//! `--conditions=browser`) and the node ones (`--platform node`, plain Node). The probes are
//! JavaScript under `// @ts-nocheck` (TypeScript does not check them; the coverage fact's other
//! answers are `solid_check_cli`'s tests). Needs Node and `pnpm install`, like the harness's
//! other tests.
#![cfg(feature = "harness")]

use std::path::{Path, PathBuf};

use solid_kernel::Diagnostic;
use solid_project::{Checks, Project};
use solid_resolve::{NodeResolver, Packages, Platform, ResolveOptions, Source};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Reported with this many fixes moving a name, each applied.
    Fixed(usize),
    /// Reported, no fix.
    Reported(usize),
    Silent,
}

/// A probe: the module (after `// @ts-nocheck`), the rule's verdict, and the bindings to compare
/// as `(local, module, imported)`: after the fix (or as written, silent) the local is that
/// module's export of that name.
struct Probe {
    source: &'static str,
    verdict: Verdict,
    same: Same,
}

const PROBES: &[Probe] = &[
    // The plugin's `v2` suite: a name only the other module exports, no import of it to move
    // into: reported, no fix.
    Probe {
        source: "import { render } from \"solid-js\";\nexport const used = { render };\n",
        verdict: Verdict::Reported(1),
        same: &[],
    },
    Probe {
        source: "import { createSignal } from \"@solidjs/web\";\nexport const used = { createSignal };\n",
        verdict: Verdict::Reported(1),
        same: &[],
    },
    // Moved into the file's own import of `@solidjs/web` (the headline example).
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { createSignal, useHead } from \"solid-js\";\nexport const used = { Portal, createSignal, useHead };\n",
        verdict: Verdict::Fixed(1),
        same: &[("useHead", "@solidjs/web", "useHead")],
    },
    // A comment inside the declaration the specifier would leave, or inside the one it would
    // join: reported, no move (sol-pr34 5: a comment could change hands or be deleted).
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { createSignal, // this comment needs its newline\n useHead } from \"solid-js\";\nexport const used = { Portal, createSignal, useHead };\n",
        verdict: Verdict::Reported(1),
        same: &[],
    },
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { createSignal, /* keep */ render as r, } from \"solid-js\";\nexport const used = { Portal, createSignal, r };\n",
        verdict: Verdict::Reported(1),
        same: &[],
    },
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { render /* keep: this is the client entry */, createSignal } from \"solid-js\";\nexport const used = { Portal, render, createSignal };\n",
        verdict: Verdict::Reported(1),
        same: &[],
    },
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { render // keep\n, createSignal } from \"solid-js\";\nexport const used = { Portal, render, createSignal };\n",
        verdict: Verdict::Reported(1),
        same: &[],
    },
    Probe {
        source: "import { Portal // Portal only\n} from \"@solidjs/web\";\nimport { render, createSignal } from \"solid-js\";\nexport const used = { Portal, render, createSignal };\n",
        verdict: Verdict::Reported(1),
        same: &[],
    },
    // A trailing comma, an alias; a default import beside the braces; a target with a trailing
    // comma on its own line.
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { createSignal, render as r, } from \"solid-js\";\nexport const used = { Portal, createSignal, r };\n",
        verdict: Verdict::Fixed(1),
        same: &[("r", "@solidjs/web", "render")],
    },
    Probe {
        source: "import {\n  Portal,\n} from \"@solidjs/web\";\nimport {\n  createSignal,\n  render,\n} from \"solid-js\";\nexport const used = { Portal, createSignal, render };\n",
        verdict: Verdict::Fixed(1),
        same: &[("render", "@solidjs/web", "render")],
    },
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { render,createSignal } from \"solid-js\";\nexport const used = { Portal, render, createSignal };\n",
        verdict: Verdict::Fixed(1),
        same: &[("render", "@solidjs/web", "render")],
    },
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { \"useHead\" as h, createSignal } from \"solid-js\";\nexport const used = { Portal, createSignal, h };\n",
        verdict: Verdict::Fixed(1),
        same: &[("h", "@solidjs/web", "useHead")],
    },
    // A declaration of that name alone: its module rewritten.
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { useHead as h } from \"solid-js\";\nexport const used = { Portal, h };\n",
        verdict: Verdict::Fixed(1),
        same: &[("h", "@solidjs/web", "useHead")],
    },
    // The other direction, beside a re-exported name (silent) in the same braces.
    Probe {
        source: "import { createSignal } from \"solid-js\";\nimport { For, createMemo, Portal } from \"@solidjs/web\";\nexport const used = { createSignal, For, createMemo, Portal };\n",
        verdict: Verdict::Fixed(1),
        same: &[
            ("createMemo", "solid-js", "createMemo"),
            ("For", "solid-js", "For"),
        ],
    },
    // The preferred module imported only as a namespace: a declaration of its own.
    Probe {
        source: "import * as Solid from \"solid-js\";\nimport { Portal, onFlush } from \"@solidjs/web\";\nexport const used = { Solid, Portal, onFlush };\n",
        verdict: Verdict::Fixed(1),
        same: &[("onFlush", "solid-js", "onFlush")],
    },
    // A comment before the declaration might apply to the next statement: no new declaration.
    Probe {
        source: "import * as Solid from \"solid-js\";\n// note\nimport { Portal, onFlush } from \"@solidjs/web\";\nexport const used = { Solid, Portal, onFlush };\n",
        verdict: Verdict::Reported(1),
        same: &[],
    },
    // Two broken names in one declaration: both reported, each fix alone.
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { render, useHead } from \"solid-js\";\nexport const used = { Portal, render, useHead };\n",
        verdict: Verdict::Fixed(2),
        same: &[],
    },
    // Silent: `@solidjs/web` re-exports these from `solid-js` (gate-pr34 A: a working import).
    Probe {
        source: "import { createSignal } from \"solid-js\";\nimport { For, Show, untrack, getOwner, Loading, Errored, NoHydration, dynamicComponent } from \"@solidjs/web\";\nexport const used = { createSignal, For, Show, untrack, getOwner, Loading, Errored, NoHydration, dynamicComponent };\n",
        verdict: Verdict::Silent,
        same: &[
            ("For", "solid-js", "For"),
            ("Show", "solid-js", "Show"),
            ("untrack", "solid-js", "untrack"),
            ("getOwner", "solid-js", "getOwner"),
            ("dynamicComponent", "solid-js", "dynamicComponent"),
        ],
    },
    Probe {
        source: "import { For } from \"@solidjs/web\";\nexport const used = { For };\n",
        verdict: Verdict::Silent,
        same: &[("For", "solid-js", "For")],
    },
    // Silent: already the preferred module, or not in the table.
    Probe {
        source: "import { createSignal, For } from \"solid-js\";\nimport { render, Portal, isServer } from \"@solidjs/web\";\nexport const used = { createSignal, For, render, Portal, isServer };\n",
        verdict: Verdict::Silent,
        same: &[],
    },
];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The installed package `name` (`pnpm install`'s store).
fn package(name: &str) -> PathBuf {
    let store = workspace().join("node_modules/.pnpm");
    let prefix = format!("{}@2.0.4", name.replace('/', "+"));
    let entry = std::fs::read_dir(&store)
        .expect("pnpm install")
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .unwrap_or_else(|| panic!("{prefix} in {}", store.display()));
    std::fs::canonicalize(entry.path().join("node_modules").join(name)).unwrap()
}

/// A project with the probes and links to the installed packages.
fn project_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("solid-equiv-imports-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
    // A repository of its own: the search of its configs is complete, so its JavaScript is
    // known to run as written (no TypeScript program can emit it).
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    for name in ["solid-js", "@solidjs/web", "@solidjs/signals"] {
        std::os::unix::fs::symlink(package(name), dir.join("node_modules").join(name)).unwrap();
    }
    std::fs::canonicalize(dir).unwrap()
}

fn source(probe: &Probe) -> String {
    format!("// @ts-nocheck\n{}", probe.source)
}

/// The rule's diagnostics on each of `texts` (as `src/<tag><index>.jsx`), the project host over
/// the installed packages, as `solid-check` loads them.
fn check(dir: &Path, platform: Platform, tag: &str, texts: &[String]) -> Vec<Vec<Diagnostic>> {
    let paths: Vec<PathBuf> = (0..texts.len())
        .map(|index| dir.join(format!("src/{tag}{index}.jsx")))
        .collect();
    check_at(dir, platform, &paths, texts)
}

fn check_at(
    dir: &Path,
    platform: Platform,
    paths: &[PathBuf],
    texts: &[String],
) -> Vec<Vec<Diagnostic>> {
    check_counting(dir, platform, paths, texts).0
}

/// [`check_at`], with the steps the runtime link fact took (`NodeResolver::runtime_work`).
fn check_counting(
    dir: &Path,
    platform: Platform,
    paths: &[PathBuf],
    texts: &[String],
) -> (Vec<Vec<Diagnostic>>, u64) {
    let options = ResolveOptions {
        platform,
        lazy: true,
        ..ResolveOptions::default()
    };
    let rule = solid_check::rule("solid/imports").unwrap();
    let checks = Checks {
        rules: vec![solid_check::RuleSetting::new(
            rule,
            solid_kernel::Severity::Warning,
        )],
        project_rules: Vec::new(),
        ..Checks::default()
    };
    let resolver = NodeResolver::new(options).with_workspace(vec![dir.to_owned()]);
    let mut project = Project::with_checks(resolver, checks);
    let paths: Vec<String> = paths
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    project.update_many(
        paths
            .iter()
            .map(String::as_str)
            .zip(texts.iter().map(String::as_str)),
    );
    let files: Vec<_> = project.graph().files().collect();
    Packages::new().load_lazy(&mut project, files, |_| Source::Library);
    let found = paths
        .iter()
        .map(|path| {
            let file = project.graph().file(path).unwrap();
            project
                .diagnostics(file)
                .iter()
                .filter(|diagnostic| diagnostic.code == "solid/imports")
                .map(|diagnostic| (*diagnostic).clone())
                .collect()
        })
        .collect();
    (found, project.graph().resolver().runtime_work())
}

/// The bindings a run compares: `(local, module, imported)`.
type Same = &'static [(&'static str, &'static str, &'static str)];

/// Runs each module in Node (`browser`: under `--conditions=browser`): `Ok` with, for each
/// `(local, module, imported)` asked, whether the binding is that export; `Err` with the error.
fn run(dir: &Path, modules: &[(String, Same)], browser: bool) -> Vec<Result<Vec<bool>, String>> {
    let runner = dir.join("run.mjs");
    let mut script = String::from("const out = [];\n");
    for (index, (module, same)) in modules.iter().enumerate() {
        let path = dir.join(format!("src/run{index}.mjs"));
        std::fs::write(&path, module).unwrap();
        let checks: Vec<String> = same
            .iter()
            .map(|(local, module, imported)| {
                format!("m.used[{local:?}] === (await import({module:?}))[{imported:?}]")
            })
            .collect();
        script.push_str(&format!(
            "try {{ const m = await import({:?}); out.push({{ ok: [{}] }}); }} catch (e) {{ out.push({{ err: String(e) }}); }}\n",
            path.display().to_string(),
            checks.join(", ")
        ));
    }
    script.push_str("console.log(JSON.stringify(out));\n");
    std::fs::write(&runner, script).unwrap();
    let mut command = std::process::Command::new("node");
    if browser {
        command.arg("--conditions=browser");
    }
    let output = command
        .arg(&runner)
        .current_dir(dir)
        .output()
        .expect("node");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    parsed
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| match entry.get("ok") {
            Some(ok) => Ok(ok
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_bool().unwrap())
                .collect()),
            None => Err(entry["err"].as_str().unwrap().to_owned()),
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reports_only_imports_that_do_not_link_and_fixes_link_to_the_preferred_export() {
    let dir = project_dir("node");
    for (platform, browser) in [(Platform::Browser, true), (Platform::Node, false)] {
        let texts: Vec<String> = PROBES.iter().map(source).collect();
        let found = check(&dir, platform, "p", &texts);
        let mut before = Vec::new();
        let mut after: Vec<(String, Same)> = Vec::new();
        let mut after_of = Vec::new();
        for (index, (probe, diagnostics)) in PROBES.iter().zip(&found).enumerate() {
            let text = source(probe);
            let fixes: Vec<_> = diagnostics
                .iter()
                .filter_map(|diagnostic| diagnostic.suggestions.first())
                .collect();
            let verdict = match (diagnostics.len(), fixes.len()) {
                (0, _) => Verdict::Silent,
                (n, 0) => Verdict::Reported(n),
                (n, f) => {
                    assert_eq!(n, f, "probe {index}: every report fixed or none\n{text}");
                    Verdict::Fixed(n)
                }
            };
            assert_eq!(
                verdict, probe.verdict,
                "probe {index} ({platform:?})\n{text}\n{diagnostics:#?}"
            );
            before.push((text.clone(), probe.same));
            for fix in fixes {
                after.push((fix.apply(&text), probe.same));
                after_of.push(index);
            }
        }
        let ran = run(&dir, &before, browser);
        for ((index, probe), result) in PROBES.iter().enumerate().zip(&ran) {
            match probe.verdict {
                // A report: the import does not link.
                Verdict::Fixed(_) | Verdict::Reported(_) => {
                    let error = result
                        .as_ref()
                        .expect_err(&format!("probe {index} links ({platform:?})"));
                    assert!(
                        error.contains("SyntaxError")
                            && error.contains("does not provide an export named"),
                        "probe {index}: {error}"
                    );
                }
                // Silent: it links, and the names are the other module's same exports.
                Verdict::Silent => {
                    let same = result
                        .as_ref()
                        .unwrap_or_else(|error| panic!("probe {index}: {error}"));
                    assert!(
                        same.iter().all(|same| *same),
                        "probe {index} ({platform:?}): {same:?}"
                    );
                }
            }
        }
        // Each fix alone: checked again, the moved name is not reported (the probe's other
        // broken name is); a probe with one links after its fix, to the preferred module's own
        // export, and the other's other name stays broken.
        let fixed: Vec<String> = after.iter().map(|(text, _)| text.clone()).collect();
        for ((text, again), index) in fixed
            .iter()
            .zip(check(&dir, platform, "f", &fixed))
            .zip(&after_of)
        {
            let left = usize::from(PROBES[*index].verdict == Verdict::Fixed(2));
            assert_eq!(again.len(), left, "probe {index} fixed\n{text}\n{again:#?}");
        }
        let ran = run(&dir, &after, browser);
        for ((fixed, _), (result, index)) in after.iter().zip(ran.iter().zip(&after_of)) {
            match PROBES[*index].verdict {
                Verdict::Fixed(1) => {
                    let same = result
                        .as_ref()
                        .unwrap_or_else(|error| panic!("probe {index} fixed: {error}\n{fixed}"));
                    assert!(
                        same.iter().all(|same| *same),
                        "probe {index} fixed ({platform:?}): {same:?}\n{fixed}"
                    );
                }
                _ => assert!(result.is_err(), "probe {index}: one fix of two\n{fixed}"),
            }
        }
        // Both fixes of the two-name probe, applied in two passes (they share a comma): links.
        let index = PROBES
            .iter()
            .position(|probe| probe.verdict == Verdict::Fixed(2))
            .unwrap();
        let first = found[index][0].suggestions[0].apply(&source(&PROBES[index]));
        let again = check(&dir, platform, "a", std::slice::from_ref(&first)).remove(0);
        assert_eq!(again.len(), 1, "{first}\n{again:#?}");
        let second = again[0].suggestions[0].apply(&first);
        let last = check(&dir, platform, "b", std::slice::from_ref(&second)).remove(0);
        assert!(last.is_empty(), "{second}");
        let ran = run(
            &dir,
            &[(
                second.clone(),
                &[
                    ("render", "@solidjs/web", "render"),
                    ("useHead", "@solidjs/web", "useHead"),
                ][..],
            )],
            browser,
        );
        assert_eq!(
            ran[0].as_ref().map(|same| same.iter().all(|s| *s)),
            Ok(true),
            "{second}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// One project of [`SCENARIOS`]: its files beside the stock packages (a path under
/// `node_modules/<package>/` replaces that package with a real directory), the module checked
/// and run (`src/main.js`, after `// @ts-nocheck`), and the rule's verdict.
struct Scenario {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
    main: &'static str,
    verdict: Verdict,
    /// Whether the module as written links, under plain Node, `--conditions=browser` and
    /// `--conditions=development`: what the scenario is about (asserted, so a scenario cannot
    /// rot into one that proves nothing).
    links: [bool; 3],
}

const RENDER: &str = "import { render } from \"solid-js\";\nconsole.log(typeof render);\n";
const ESM: &str =
    r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": "./index.js" }"#;

/// sol-pr34's reproducers and the shapes that share their causes: wherever a loader could load
/// another file than the one the checker read, or run another module than the one written, the
/// rule is silent; where every loader agrees, it reports, and the import fails to link.
const SCENARIOS: &[Scenario] = &[
    // Blocker 1: TypeScript's `paths` send the specifier to a shim only TypeScript reads.
    Scenario {
        name: "paths-shim",
        files: &[
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "paths": { "@solidjs/web": ["./type-shim.ts"] } } }"#,
            ),
            ("type-shim.ts", "export declare const Portal: unknown;\n"),
        ],
        main: "import { For } from \"@solidjs/web\";\nconsole.log(typeof For);\n",
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    // The same mapping in a config the nearest one references (Vite's template layout), for a
    // name that is missing: a build applying it would load the shim.
    Scenario {
        name: "paths-referenced",
        files: &[
            (
                "tsconfig.json",
                r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }"#,
            ),
            (
                "tsconfig.app.json",
                r#"{ "compilerOptions": { "composite": true, "paths": { "solid-js": ["./shim.js"] } }, "include": ["src"] }"#,
            ),
            ("shim.js", "export function render() {}\n"),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    Scenario {
        name: "base-url",
        files: &[
            (
                "jsconfig.json",
                r#"{ "compilerOptions": { "baseUrl": "./vendor" } }"#,
            ),
            ("vendor/solid-js/index.js", "export function render() {}\n"),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    // A `paths` pattern that does not match the specifier changes nothing.
    Scenario {
        name: "paths-elsewhere",
        files: &[(
            "jsconfig.json",
            r#"{ "compilerOptions": { "paths": { "~/*": ["./src/*"] } } }"#,
        )],
        main: RENDER,
        verdict: Verdict::Reported(1),
        links: [false, false, false],
    },
    // A re-export written `./leaf.js` beside a `leaf.ts`: the loaders read `leaf.js`.
    Scenario {
        name: "ts-sibling-hides",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./leaf.js\";\n",
            ),
            (
                "node_modules/solid-js/leaf.js",
                "export function render() {}\n",
            ),
            (
                "node_modules/solid-js/leaf.ts",
                "export const unrelated = 1;\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    Scenario {
        name: "ts-sibling-provides",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./leaf.js\";\n",
            ),
            (
                "node_modules/solid-js/leaf.js",
                "export const unrelated = 1;\n",
            ),
            (
                "node_modules/solid-js/leaf.ts",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Reported(1),
        links: [false, false, false],
    },
    // The wrong fix: a workspace `@solidjs/web` whose source would export `render` and whose
    // built file does not. Its files are the workspace's own: nothing is proven of them, so
    // the broken `solid-js` import is reported with no move into it.
    Scenario {
        name: "workspace-web",
        files: &[
            (
                "packages/web/package.json",
                r#"{ "name": "@solidjs/web", "version": "2.0.4", "type": "module", "exports": "./index.js" }"#,
            ),
            ("packages/web/index.js", "export * from \"./leaf.js\";\n"),
            ("packages/web/leaf.js", "export function Portal() {}\n"),
            (
                "packages/web/leaf.ts",
                "export function Portal() {}\nexport function render() {}\n",
            ),
            ("node_modules/@solidjs/web", "-> packages/web"),
        ],
        main: "import { Portal } from \"@solidjs/web\";\nimport { createSignal, render } from \"solid-js\";\nconsole.log(typeof Portal, typeof createSignal, typeof render);\n",
        verdict: Verdict::Reported(1),
        links: [false, false, false],
    },
    // Blocker 2: an ES entry that stars a CommonJS module, directly and through a barrel.
    Scenario {
        name: "commonjs-star",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./legacy.cjs\";\n",
            ),
            (
                "node_modules/solid-js/legacy.cjs",
                "exports.render = function render() {};\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    Scenario {
        name: "commonjs-star-nested",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./barrel.js\";\nexport const createSignal = 1;\n",
            ),
            (
                "node_modules/solid-js/barrel.js",
                "export * from \"./legacy.cjs\";\n",
            ),
            (
                "node_modules/solid-js/legacy.cjs",
                "exports.render = function render() {};\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    // The same boundary by name, by a `.js` file of a package that is not `"type": "module"`
    // (CommonJS by Node's rule), and by a CommonJS dependency.
    Scenario {
        name: "commonjs-named",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export { render } from \"./legacy.cjs\";\n",
            ),
            (
                "node_modules/solid-js/legacy.cjs",
                "exports.render = function render() {};\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    Scenario {
        name: "commonjs-package",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"legacy\";\n",
            ),
            (
                "node_modules/legacy/package.json",
                r#"{ "name": "legacy", "version": "1.0.0", "exports": "./index.js" }"#,
            ),
            (
                "node_modules/legacy/index.js",
                "exports.render = function render() {};\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    // An ES leaf: silent when it exports the name, reported when it does not.
    Scenario {
        name: "esm-star-hit",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./leaf.js\";\n",
            ),
            (
                "node_modules/solid-js/leaf.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    Scenario {
        name: "esm-star-miss",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./leaf.js\";\n",
            ),
            (
                "node_modules/solid-js/leaf.js",
                "export const createSignal = 1;\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Reported(1),
        links: [false, false, false],
    },
    // `export *` never forwards `default`; two stars with the name are an error or one
    // binding, which is not told apart.
    Scenario {
        name: "star-ambiguous",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./a.js\";\nexport * from \"./b.js\";\n",
            ),
            (
                "node_modules/solid-js/a.js",
                "export function render() {}\n",
            ),
            (
                "node_modules/solid-js/b.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    Scenario {
        name: "star-same-binding",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./a.js\";\nexport * from \"./b.js\";\n",
            ),
            (
                "node_modules/solid-js/a.js",
                "export { render } from \"./c.js\";\n",
            ),
            (
                "node_modules/solid-js/b.js",
                "export { render } from \"./c.js\";\n",
            ),
            (
                "node_modules/solid-js/c.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    Scenario {
        name: "star-cycle",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "export * from \"./a.js\";\n",
            ),
            (
                "node_modules/solid-js/a.js",
                "export * from \"./index.js\";\nexport const createSignal = 1;\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    // Every way an ES module exports a name the summary must read (a miss here would be a
    // false report).
    Scenario {
        name: "export-forms",
        files: &[
            ("node_modules/solid-js/package.json", ESM),
            (
                "node_modules/solid-js/index.js",
                "const o = { render() {}, hydrate() {} };\nexport var { render } = o;\nexport const [isServer] = [false];\nlet d = 1;\nexport { d as Dynamic };\nexport * as Portal from \"./ns.js\";\nexport { default as useHead } from \"./ns.js\";\nimport * as all from \"./ns.js\";\nexport { all as redirect };\nexport function* reload() {}\nexport async function respond() {}\nexport class HydrationScript {}\nexport { x as \"hydrate\" } from \"./ns.js\";\nimport { x } from \"./ns.js\";\nexport { x as dynamic };\n",
            ),
            (
                "node_modules/solid-js/ns.js",
                "export default function () {}\nexport const x = 1;\n",
            ),
        ],
        main: "import { render, isServer, Dynamic, Portal, useHead, redirect, reload, respond, HydrationScript, hydrate, dynamic } from \"solid-js\";\nconsole.log(typeof render);\n",
        verdict: Verdict::Silent,
        links: [true, true, true],
    },
    // Conditions: a build only some set selects exports the name.
    Scenario {
        name: "condition-development",
        files: &[
            (
                "node_modules/solid-js/package.json",
                r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": { ".": { "development": "./dev.js", "default": "./index.js" } } }"#,
            ),
            (
                "node_modules/solid-js/index.js",
                "export const createSignal = 1;\n",
            ),
            (
                "node_modules/solid-js/dev.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, true],
    },
    Scenario {
        name: "condition-browser",
        files: &[
            (
                "node_modules/solid-js/package.json",
                r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": { "browser": "./browser.js", "default": "./index.js" } }"#,
            ),
            (
                "node_modules/solid-js/index.js",
                "export const createSignal = 1;\n",
            ),
            (
                "node_modules/solid-js/browser.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, true, false],
    },
    // Every build misses it; `types` and `require` are no `import`'s.
    Scenario {
        name: "condition-all-miss",
        files: &[
            (
                "node_modules/solid-js/package.json",
                r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": { ".": { "types": "./index.d.ts", "require": "./index.cjs", "browser": { "development": "./dev.js", "default": "./index.js" }, "default": "./index.js" } } }"#,
            ),
            (
                "node_modules/solid-js/index.js",
                "export const createSignal = 1;\n",
            ),
            (
                "node_modules/solid-js/dev.js",
                "export const createSignal = 2;\n",
            ),
            ("node_modules/solid-js/index.cjs", "exports.render = 1;\n"),
            (
                "node_modules/solid-js/index.d.ts",
                "export declare function render(): void;\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Reported(1),
        links: [false, false, false],
    },
    // What only some loaders read: no `exports` (`main`, `module`), an `exports` pattern, a
    // `browser` field object (the package's, the project's), a package `imports` map.
    Scenario {
        name: "main-only",
        files: &[
            (
                "node_modules/solid-js/package.json",
                r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "main": "./index.js", "module": "./module.js" }"#,
            ),
            (
                "node_modules/solid-js/index.js",
                "export const createSignal = 1;\n",
            ),
            (
                "node_modules/solid-js/module.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    Scenario {
        name: "browser-field",
        files: &[
            (
                "node_modules/solid-js/package.json",
                r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": "./index.js", "browser": { "./index.js": "./browser.js" } }"#,
            ),
            (
                "node_modules/solid-js/index.js",
                "export const createSignal = 1;\n",
            ),
            (
                "node_modules/solid-js/browser.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    Scenario {
        name: "browser-field-project",
        files: &[
            (
                "package.json",
                r#"{ "type": "module", "browser": { "solid-js": "./shim.js" } }"#,
            ),
            ("shim.js", "export function render() {}\n"),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    Scenario {
        name: "imports-map",
        files: &[
            (
                "node_modules/solid-js/package.json",
                r##"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": "./index.js", "imports": { "#core": { "development": "./dev.js", "default": "./core.js" } } }"##,
            ),
            (
                "node_modules/solid-js/index.js",
                "export * from \"#core\";\n",
            ),
            (
                "node_modules/solid-js/core.js",
                "export const createSignal = 1;\n",
            ),
            (
                "node_modules/solid-js/dev.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, true],
    },
    // Two installed copies an ancestor's `node_modules` holds (the scenario's project is the
    // `app` directory of a repository): Node loads the nearest, a build that dedupes the root's.
    Scenario {
        name: "two-copies",
        files: &[
            ("../node_modules/solid-js/package.json", ESM),
            (
                "../node_modules/solid-js/index.js",
                "export function render() {}\n",
            ),
        ],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    // Blocker 4: a TypeScript program that holds JavaScript may emit it as CommonJS, where a
    // missing name is `undefined`; one that cannot is no reason for silence.
    Scenario {
        name: "allow-js",
        files: &[(
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "module": "commonjs", "outDir": "out" } }"#,
        )],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    Scenario {
        name: "allow-js-script",
        files: &[(
            "package.json",
            r#"{ "type": "module", "scripts": { "build": "tsc --allowJs --module commonjs src/main.js" } }"#,
        )],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    Scenario {
        name: "jsconfig-emits",
        files: &[(
            "jsconfig.json",
            r#"{ "compilerOptions": { "noEmit": false, "module": "commonjs", "outDir": "out" } }"#,
        )],
        main: RENDER,
        verdict: Verdict::Silent,
        links: [false, false, false],
    },
    Scenario {
        name: "jsconfig-no-emit",
        files: &[(
            "jsconfig.json",
            r#"{ "compilerOptions": { "noEmit": true, "checkJs": false, "module": "ESNext" } }"#,
        )],
        main: RENDER,
        verdict: Verdict::Reported(1),
        links: [false, false, false],
    },
    // A package that is not `"type": "module"`: the file still has an `import`, which every
    // loader links as an ES module's or refuses.
    Scenario {
        name: "untyped-project",
        files: &[("package.json", "{}\n")],
        main: RENDER,
        verdict: Verdict::Reported(1),
        links: [false, false, false],
    },
];

/// The scenario's project: a repository of its own (`<dir>/<name>/app`, so a scenario can put
/// files beside it), the stock packages linked in unless the scenario writes one.
fn scenario_dir(scenario: &Scenario) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "solid-equiv-imports-{}-{}",
        std::process::id(),
        scenario.name
    ));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("app");
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
    for (path, text) in scenario.files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        match text.strip_prefix("-> ") {
            Some(target) => std::os::unix::fs::symlink(dir.join(target), &path).unwrap(),
            None => std::fs::write(&path, text).unwrap(),
        }
    }
    for name in ["solid-js", "@solidjs/web", "@solidjs/signals"] {
        let link = dir.join("node_modules").join(name);
        if !link.exists() {
            std::os::unix::fs::symlink(package(name), link).unwrap();
        }
    }
    std::fs::canonicalize(dir).unwrap()
}

/// Whether `text`, as `src/main.js`, links: plain Node, `--conditions=browser`,
/// `--conditions=development`.
fn links(dir: &Path, text: &str) -> [bool; 3] {
    let main = dir.join("src/main.js");
    std::fs::write(&main, text).unwrap();
    [
        None,
        Some("--conditions=browser"),
        Some("--conditions=development"),
    ]
    .map(|conditions| {
        let output = std::process::Command::new("node")
            .args(conditions)
            .arg(&main)
            .current_dir(dir)
            .output()
            .expect("node");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success()
                || error.contains("does not provide an export named")
                || error.contains("conflicting star exports")
                || error.contains("contains conflicting star exports"),
            "{}: {error}",
            dir.display()
        );
        output.status.success()
    })
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn silent_wherever_a_loader_could_load_or_run_something_else() {
    for scenario in SCENARIOS {
        let dir = scenario_dir(scenario);
        let text = format!("// @ts-nocheck\n{}", scenario.main);
        std::fs::write(dir.join("src/main.js"), &text).unwrap();
        let mut verdicts = Vec::new();
        for platform in [Platform::Browser, Platform::Node] {
            let found = check_at(
                &dir,
                platform,
                &[dir.join("src/main.js")],
                std::slice::from_ref(&text),
            )
            .remove(0);
            let fixes: Vec<_> = found
                .iter()
                .filter_map(|diagnostic| diagnostic.suggestions.first().cloned())
                .collect();
            let verdict = match (found.len(), fixes.len()) {
                (0, _) => Verdict::Silent,
                (n, 0) => Verdict::Reported(n),
                (n, _) => Verdict::Fixed(n),
            };
            assert_eq!(
                verdict, scenario.verdict,
                "{} ({platform:?})\n{found:#?}",
                scenario.name
            );
            verdicts.push((verdict, fixes));
        }
        let linked = links(&dir, &text);
        assert_eq!(
            linked, scenario.links,
            "{}: plain, browser, development",
            scenario.name
        );
        // The rule's promise, whatever the scenario says: a report never links, anywhere, and
        // a fix links everywhere.
        let (verdict, fixes) = &verdicts[0];
        if *verdict != Verdict::Silent {
            assert_eq!(
                linked, [false; 3],
                "{}: reported, and it links",
                scenario.name
            );
        }
        for fix in fixes {
            assert_eq!(
                links(&dir, &fix.apply(&text)),
                [true; 3],
                "{}: fixed",
                scenario.name
            );
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// sol-pr34 3: a name missing behind `export *` shared at every level (each of two modules of a
/// level stars both of the next: 2^levels paths, 2·levels modules). Each module is answered
/// once: the steps the answer takes grow with the modules (the same per level at 16, 32 and 64
/// levels), and the import is reported, as Node refuses it.
#[test]
fn a_shared_star_graph_is_answered_once_per_module() {
    let ladder = |levels: usize| -> (PathBuf, String) {
        let root = std::env::temp_dir().join(format!(
            "solid-equiv-imports-{}-ladder-{levels}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let package = root.join("node_modules/solid-js");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
        std::fs::write(package.join("package.json"), ESM).unwrap();
        let both = |level: usize| {
            format!("export * from \"./{level}a.js\";\nexport * from \"./{level}b.js\";\n")
        };
        std::fs::write(package.join("index.js"), both(0)).unwrap();
        for level in 0..levels {
            let text = if level + 1 == levels {
                "export const unrelated = 1;\n".to_owned()
            } else {
                both(level + 1)
            };
            for side in ["a", "b"] {
                std::fs::write(package.join(format!("{level}{side}.js")), &text).unwrap();
            }
        }
        (
            std::fs::canonicalize(root).unwrap(),
            format!("// @ts-nocheck\n{RENDER}"),
        )
    };
    let steps = |levels: usize| -> u64 {
        let (dir, text) = ladder(levels);
        let main = dir.join("src/main.js");
        let (found, work) = check_counting(
            &dir,
            Platform::Browser,
            &[main],
            std::slice::from_ref(&text),
        );
        assert_eq!(found[0].len(), 1, "{levels} levels");
        if levels == 16 {
            assert_eq!(links(&dir, &text), [false; 3]);
        }
        let _ = std::fs::remove_dir_all(&dir);
        work
    };
    let (small, medium, large) = (steps(16), steps(32), steps(64));
    assert_eq!(
        large - medium,
        2 * (medium - small),
        "{small}, {medium}, {large}"
    );
}

/// The installed Vite (`pnpm install`'s store), as a module URL.
fn vite() -> String {
    let store = workspace().join("node_modules/.pnpm");
    let entry = std::fs::read_dir(&store)
        .expect("pnpm install")
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with("vite@"))
        .unwrap_or_else(|| panic!("vite in {}", store.display()));
    let package = std::fs::canonicalize(entry.path().join("node_modules/vite")).unwrap();
    format!("file://{}/dist/node/index.js", package.display())
}

/// Whether each of `modules` (files of `dir`) builds with Vite: for the browser in production
/// and in development mode, and for the server with its dependencies bundled (the `node`
/// conditions). A build that fails must fail on the missing export.
fn vite_builds(dir: &Path, modules: &[PathBuf]) -> Vec<[bool; 3]> {
    let script = format!(
        r#"import {{ build }} from {vite:?};
const out = [];
for (const input of {inputs}) {{
  const row = [];
  for (const extra of [{{}}, {{ mode: "development" }}, {{ ssr: {{ noExternal: true }}, build: {{ ssr: true }} }}]) {{
    try {{
      await build({{
        root: {root:?}, configFile: false, logLevel: "silent", ...extra,
        build: {{ write: false, rollupOptions: {{ input }}, ...(extra.build ?? {{}}) }},
      }});
      row.push(true);
    }} catch (error) {{
      const text = String(error.message ?? error);
      if (!/not exported|MISSING_EXPORT|does not provide an export/.test(text)) throw error;
      row.push(false);
    }}
  }}
  out.push(row);
}}
console.log(JSON.stringify(out));
"#,
        vite = vite(),
        inputs = serde_json::to_string(
            &modules
                .iter()
                .map(|module| module.display().to_string())
                .collect::<Vec<_>>()
        )
        .unwrap(),
        root = dir.display().to_string(),
    );
    let runner = dir.join("vite-run.mjs");
    std::fs::write(&runner, script).unwrap();
    let output = std::process::Command::new("node")
        .arg(&runner)
        .current_dir(dir)
        .output()
        .expect("node");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let line = stdout.lines().last().unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|_| panic!("{stdout}"))
}

/// The same promise under Vite 8 (the browser build in production and development, the server
/// build with the packages bundled): every reported probe fails to build on the missing export,
/// every fix builds, every silent probe builds.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reports_fail_a_vite_build_and_fixes_build() {
    let dir = project_dir("vite");
    let texts: Vec<String> = PROBES.iter().map(source).collect();
    let found = check(&dir, Platform::Browser, "v", &texts);
    let mut modules: Vec<PathBuf> = Vec::new();
    let mut expected: Vec<(usize, bool)> = Vec::new();
    for (index, (probe, diagnostics)) in PROBES.iter().zip(&found).enumerate() {
        let text = source(probe);
        let path = dir.join(format!("src/vite{index}.js"));
        std::fs::write(&path, &text).unwrap();
        modules.push(path);
        expected.push((index, probe.verdict == Verdict::Silent));
        // One fix alone links only when the probe has one report.
        if let (Verdict::Fixed(1), Some(fix)) = (
            probe.verdict,
            diagnostics.iter().find_map(|d| d.suggestions.first()),
        ) {
            let path = dir.join(format!("src/vite{index}-fixed.js"));
            std::fs::write(&path, fix.apply(&text)).unwrap();
            modules.push(path);
            expected.push((index, true));
        }
    }
    assert!(expected.iter().filter(|(_, builds)| *builds).count() >= 8);
    assert!(expected.iter().filter(|(_, builds)| !*builds).count() >= 8);
    for ((index, builds), built) in expected.iter().zip(vite_builds(&dir, &modules)) {
        assert_eq!(
            built,
            [*builds; 3],
            "probe {index}: browser, browser development, server\n{}",
            source(&PROBES[*index])
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
