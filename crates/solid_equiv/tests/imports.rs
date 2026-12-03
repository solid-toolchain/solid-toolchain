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
    // gate-pr34 C: the last specifier after a line comment keeps the comment's line break.
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { createSignal, // this comment needs its newline\n useHead } from \"solid-js\";\nexport const used = { Portal, createSignal, useHead };\n",
        verdict: Verdict::Fixed(1),
        same: &[("useHead", "@solidjs/web", "useHead")],
    },
    // A block comment, a trailing comma, an alias, a string name.
    Probe {
        source: "import { Portal } from \"@solidjs/web\";\nimport { createSignal, /* keep */ render as r, } from \"solid-js\";\nexport const used = { Portal, createSignal, r };\n",
        verdict: Verdict::Fixed(1),
        same: &[("r", "@solidjs/web", "render")],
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
fn project_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("solid-equiv-imports-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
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
    let mut project = Project::with_checks(NodeResolver::new(options), checks);
    let paths: Vec<String> = (0..texts.len())
        .map(|index| {
            dir.join(format!("src/{tag}{index}.jsx"))
                .display()
                .to_string()
        })
        .collect();
    project.update_many(
        paths
            .iter()
            .map(String::as_str)
            .zip(texts.iter().map(String::as_str)),
    );
    let files: Vec<_> = project.graph().files().collect();
    Packages::new().load_lazy(&mut project, files, |_| Source::Library);
    paths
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
        .collect()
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
fn reports_only_imports_that_do_not_link_and_fixes_link_to_the_preferred_export() {
    let dir = project_dir();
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
