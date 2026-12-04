//! `solid/removed-api` against Solid 2.0.4: every shape the rule reports and the important ones
//! it leaves alone, checked by the project host over the **installed** packages (`solid-js`,
//! `@solidjs/web`, `@solidjs/signals`, `@solidjs/universal` 2.0.4 from `pnpm install`,
//! resolved and summarized as `solid-check` does it), then run:
//!
//! - **The API part**, by Node as ES modules under the browser conditions and the node ones (the
//!   server build), and by Vite 8 (the browser build in production and development, the server
//!   build with the packages bundled): a reported import fails to link or to resolve (`does not
//!   provide an export named`, `ERR_PACKAGE_PATH_NOT_EXPORTED`, Vite's `Missing "./web"
//!   specifier` / `MISSING_EXPORT`); its fix links, to `solid-js`'s own `isEqual`, which behaves
//!   as 1.x's `equalFn` (`a === b`) on every pair probed; a silent probe links (gate-pr32 4:
//!   `mergeProps` from `@solidjs/web`).
//! - **The JSX part**: a reported attribute is the configured compile's refusal (each probe's
//!   compile fails with `solid/removed-attribute` at the reported span); a silent one compiles
//!   and runs: the SSR backend renders `<div>ok</div>` for JSX it drops (gate-pr32 3), and a
//!   universal renderer built with `@solidjs/universal` receives the 1.x props as written and
//!   gives them meaning (gate-pr32 1: `<view class="active">`, a listener that runs).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use std::path::{Path, PathBuf};

use solid_kernel::Diagnostic;
use solid_project::{Checks, Project};
use solid_resolve::{NodeResolver, Packages, Platform, ResolveOptions, Source};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

const RULE: &str = "solid/removed-api";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Reported this many times, each fixed.
    Fixed(usize),
    /// Reported this many times, no fix.
    Reported(usize),
    Silent,
}

struct Probe {
    source: &'static str,
    verdict: Verdict,
}

/// Every module exports `used`, so the imports are read.
const PROBES: &[Probe] = &[
    // Removed and replaced names: they do not link.
    Probe {
        source: "import { createResource } from \"solid-js\";\nexport const used = { createResource };\n",
        verdict: Verdict::Reported(1),
    },
    Probe {
        source: "import { onMount, Suspense, createSignal } from \"solid-js\";\nexport const used = { onMount, Suspense, createSignal };\n",
        verdict: Verdict::Reported(2),
    },
    Probe {
        source: "import { batch, mergeProps, unwrap } from \"solid-js\";\nexport const used = { batch, mergeProps, unwrap };\n",
        verdict: Verdict::Reported(3),
    },
    Probe {
        source: "import { getListener } from \"solid-js\";\nexport const used = { getListener };\n",
        verdict: Verdict::Reported(1),
    },
    Probe {
        source: "import { renderToStringAsync, render } from \"@solidjs/web\";\nexport const used = { renderToStringAsync, render };\n",
        verdict: Verdict::Reported(1),
    },
    Probe {
        source: "import { equalFn } from \"@solidjs/web\";\nexport const used = { equalFn };\n",
        verdict: Verdict::Reported(1),
    },
    // The one rename: fixed.
    Probe {
        source: "import { equalFn } from \"solid-js\";\nexport const used = { equalFn };\n",
        verdict: Verdict::Fixed(1),
    },
    Probe {
        source: "import { createSignal, equalFn as eq } from \"solid-js\";\nexport const used = { createSignal, equalFn: eq };\n",
        verdict: Verdict::Fixed(1),
    },
    Probe {
        source: "import { \"equalFn\" as eq } from \"solid-js\";\nexport const used = { equalFn: eq };\n",
        verdict: Verdict::Fixed(1),
    },
    // 1.x subpaths: one report at the module, in every import form (gate2-pr32 3).
    Probe {
        source: "import { render, createDynamic, renderToStringAsync } from \"solid-js/web\";\nexport const used = { render, createDynamic, renderToStringAsync };\n",
        verdict: Verdict::Reported(1),
    },
    Probe {
        source: "import * as Web from \"solid-js/web\";\nexport const used = { Web };\n",
        verdict: Verdict::Reported(1),
    },
    Probe {
        source: "import { createStore, reconcile } from \"solid-js/store\";\nexport const used = { createStore, reconcile };\n",
        verdict: Verdict::Reported(1),
    },
    Probe {
        source: "import \"solid-js/store\";\nexport const used = {};\n",
        verdict: Verdict::Reported(1),
    },
    Probe {
        source: "import h from \"solid-js/h\";\nexport const used = { h };\n",
        verdict: Verdict::Reported(1),
    },
    Probe {
        source: "import { createRenderer } from \"solid-js/universal\";\nexport const used = { createRenderer };\n",
        verdict: Verdict::Reported(1),
    },
    // Still exported: silent, and it links (gate-pr32 4).
    Probe {
        source: "import { mergeProps } from \"@solidjs/web\";\nexport const used = { mergeProps, value: mergeProps({ a: 1 }, { a: 2 }).a };\n",
        verdict: Verdict::Silent,
    },
    Probe {
        source: "import { isEqual, merge, flush, onSettled, createDeferred, from } from \"solid-js\";\nexport const used = { isEqual, merge, flush, onSettled, createDeferred, from };\n",
        verdict: Verdict::Silent,
    },
    Probe {
        source: "import { createSignal } from \"solid-js\";\nexport const used = { createSignal };\n",
        verdict: Verdict::Silent,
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

/// A project with links to the installed packages.
fn project_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("solid-equiv-removed-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
    // A repository of its own: the search of its configs is complete, so its JavaScript is
    // known to run as written and to be unchecked.
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    for name in [
        "solid-js",
        "@solidjs/web",
        "@solidjs/signals",
        "@solidjs/universal",
    ] {
        std::os::unix::fs::symlink(package(name), dir.join("node_modules").join(name)).unwrap();
    }
    std::fs::canonicalize(dir).unwrap()
}

/// The rule's diagnostics on each of `texts` (as `src/<tag><index>.jsx`), the project host over
/// the installed packages, as `solid-check` loads them, compiled for `render`.
fn check(
    dir: &Path,
    platform: Platform,
    render: &RenderConfig,
    tag: &str,
    texts: &[String],
) -> Vec<Vec<Diagnostic>> {
    let options = ResolveOptions {
        platform,
        lazy: true,
        ..ResolveOptions::default()
    };
    let rule = solid_check::rule(RULE).unwrap();
    let checks = Checks {
        render: render.clone().over(Checks::default_render()),
        rules: vec![solid_check::RuleSetting::new(
            rule,
            solid_kernel::Severity::Warning,
        )],
        project_rules: Vec::new(),
        ..Checks::default()
    };
    let resolver = NodeResolver::new(options).with_workspace(vec![dir.to_owned()]);
    let mut project = Project::with_checks(resolver, checks);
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
                .filter(|diagnostic| diagnostic.code == RULE)
                .map(|diagnostic| (*diagnostic).clone())
                .collect()
        })
        .collect()
}

fn source(probe: &Probe) -> String {
    format!("// @ts-nocheck\n{}", probe.source)
}

/// What a run of a module gives: its `used` bindings' check, or the error.
type Ran = Result<serde_json::Value, String>;

/// Runs each module in Node (`browser`: under `--conditions=browser`), evaluating `probe` (a
/// JavaScript expression over the module `m` and `solid`, `solid-js` itself) after it loads.
fn run(dir: &Path, modules: &[String], probe: &str, browser: bool) -> Vec<Ran> {
    let runner = dir.join("run.mjs");
    let mut script = String::from("const out = [];\nconst solid = await import(\"solid-js\");\n");
    for (index, module) in modules.iter().enumerate() {
        let path = dir.join(format!("src/run{index}.mjs"));
        std::fs::write(&path, module).unwrap();
        script.push_str(&format!(
            "try {{ const m = await import({:?}); out.push({{ ok: {probe} }}); }} catch (e) {{ out.push({{ err: String(e.code ?? \"\") + \" \" + String(e) }}); }}\n",
            path.display().to_string(),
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
            Some(ok) => Ok(ok.clone()),
            None => Err(entry["err"].as_str().unwrap().to_owned()),
        })
        .collect()
}

/// Whether `error` is a link or resolution failure of a missing name or subpath.
fn link_error(error: &str) -> bool {
    (error.contains("SyntaxError") && error.contains("does not provide an export named"))
        || error.contains("ERR_PACKAGE_PATH_NOT_EXPORTED")
}

/// The pairs 1.x's `equalFn` (`(a, b) => a === b`) and the fixed binding must agree on.
const SAME_AS_STRICT_EQUALITY: &str = "(() => { const o = {}; const pairs = [[1, 1], [1, 2], [0, -0], [NaN, NaN], [o, o], [{}, {}], [\"a\", \"a\"], [null, undefined], [undefined, undefined]]; return m.used.equalFn === solid.isEqual && pairs.every(([a, b]) => m.used.equalFn(a, b) === (a === b)); })()";

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn api_reports_only_imports_that_do_not_link_and_the_fix_links_to_the_same_function() {
    let dir = project_dir("node");
    let render = RenderConfig::UNKNOWN;
    for (platform, browser) in [(Platform::Browser, true), (Platform::Node, false)] {
        let texts: Vec<String> = PROBES.iter().map(source).collect();
        let found = check(&dir, platform, &render, "p", &texts);
        let mut fixed = Vec::new();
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
                    assert_eq!(n, f, "probe {index}\n{text}");
                    Verdict::Fixed(n)
                }
            };
            assert_eq!(
                verdict, probe.verdict,
                "probe {index} ({platform:?})\n{text}\n{diagnostics:#?}"
            );
            for fix in fixes {
                fixed.push((index, fix.apply(&text)));
            }
        }
        let ran = run(&dir, &texts, "true", browser);
        for ((index, probe), result) in PROBES.iter().enumerate().zip(&ran) {
            match probe.verdict {
                Verdict::Silent => assert!(result.is_ok(), "probe {index}: {result:?}"),
                _ => {
                    let error = result
                        .as_ref()
                        .expect_err(&format!("probe {index} links ({platform:?})"));
                    assert!(link_error(error), "probe {index}: {error}");
                }
            }
        }
        // Each fix: reported no more, and it links to `solid-js`'s own `isEqual`, which is
        // `a === b` on every pair.
        let texts: Vec<String> = fixed.iter().map(|(_, text)| text.clone()).collect();
        assert_eq!(texts.len(), 3);
        for (again, text) in check(&dir, platform, &render, "f", &texts)
            .iter()
            .zip(&texts)
        {
            assert!(again.is_empty(), "{text}\n{again:#?}");
        }
        for (result, text) in run(&dir, &texts, SAME_AS_STRICT_EQUALITY, browser)
            .iter()
            .zip(&texts)
        {
            assert_eq!(
                result.as_ref().ok(),
                Some(&serde_json::Value::Bool(true)),
                "{text}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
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

/// Whether each of `modules` builds with Vite: for the browser in production and in
/// development mode, and for the server with its dependencies bundled. A build that fails must
/// fail on the missing export or subpath.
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
      if (!/not exported|MISSING_EXPORT|does not provide an export|Missing ".*" specifier/.test(text)) throw error;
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

/// The same promise under Vite 8: every reported probe fails to build on the missing export or
/// subpath, every fix builds, every silent probe builds.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn api_reports_fail_a_vite_build_and_fixes_build() {
    let dir = project_dir("vite");
    let texts: Vec<String> = PROBES.iter().map(source).collect();
    let found = check(&dir, Platform::Browser, &RenderConfig::UNKNOWN, "v", &texts);
    let mut modules: Vec<PathBuf> = Vec::new();
    let mut expected: Vec<(usize, bool)> = Vec::new();
    for (index, (probe, diagnostics)) in PROBES.iter().zip(&found).enumerate() {
        let text = source(probe);
        let path = dir.join(format!("src/vite{index}.js"));
        std::fs::write(&path, &text).unwrap();
        modules.push(path);
        expected.push((index, probe.verdict == Verdict::Silent));
        if let Some(fix) = diagnostics.iter().find_map(|d| d.suggestions.first()) {
            let path = dir.join(format!("src/vite{index}-fixed.js"));
            std::fs::write(&path, fix.apply(&text)).unwrap();
            modules.push(path);
            expected.push((index, true));
        }
    }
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

/// sol-pr32 1: a module's import of a 1.x name and what a build that leaves Solid external
/// makes of it: `true` where the module keeps a use of the binding that runs on the server.
const RETENTION: &[(&str, bool)] = &[
    // Kept: the build's output still imports the name, and Node fails to link it.
    (
        "import { equalFn } from \"solid-js\";\nconsole.log(equalFn(1, 1));\n",
        true,
    ),
    (
        "import { equalFn } from \"solid-js\";\nexport function same(a, b) { return equalFn(a, b); }\n",
        true,
    ),
    (
        "import { equalFn, createSignal } from \"solid-js\";\nexport const s = createSignal(0, { equals: equalFn });\n",
        true,
    ),
    (
        "import { equalFn } from \"solid-js\";\nexport { equalFn };\n",
        true,
    ),
    (
        "import { equalFn } from \"solid-js\";\nfunction same(a, b) { return equalFn(a, b); }\nexport const run = () => same(1, 1);\n",
        true,
    ),
    // Dropped: the output has no such import, and runs.
    (
        "import { equalFn } from \"solid-js\";\nconsole.log(\"ok\");\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\nif (!import.meta.env.SSR) equalFn(1, 1);\nconsole.log(\"ok\");\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\n/** @type {typeof equalFn} */\nexport const same = (a, b) => a === b;\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\nfunction never() { return equalFn(1, 1); }\nconsole.log(\"ok\");\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\nfunction a() { return equalFn(1, 1); }\nfunction b() { return a(); }\nconsole.log(\"ok\");\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\nconst same = () => equalFn(1, 1);\nclass K { m() { return equalFn(1, 1); } }\nconsole.log(\"ok\");\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\nconst x = equalFn;\nconst o = { eq: equalFn }, list = [equalFn];\nconsole.log(\"ok\");\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\nlet y;\ny = equalFn;\nconsole.log(\"ok\");\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\n/*#__PURE__*/ equalFn(1, 1);\nconst z = /*#__PURE__*/ equalFn(1, 2);\nconsole.log(\"ok\");\n",
        false,
    ),
    (
        "import { equalFn } from \"solid-js\";\nfunction id(x) { return x; }\nid(equalFn);\nconsole.log(\"ok\");\n",
        false,
    ),
];

/// A 1.x subpath in every import form, used or not: the build does not drop the module.
const RETAINED_MODULES: &[&str] = &[
    "import { render } from \"solid-js/web\";\nconsole.log(\"ok\");\n",
    "import * as Web from \"solid-js/web\";\nconsole.log(\"ok\");\n",
    "import \"solid-js/store\";\nconsole.log(\"ok\");\n",
    "import { render } from \"solid-js/web\";\nif (!import.meta.env.SSR) render();\nconsole.log(\"ok\");\n",
];

/// What Vite's server build with its default externalization (Solid's packages stay imports of
/// the output) makes of each of `modules`, built from `root` with `config` (a JavaScript object
/// literal merged into the build's): `Ok(true)` when the output loads in Node, `Ok(false)` when
/// the build or the load fails on the missing export or subpath, `Err` for any other failure.
fn vite_server_runs(dir: &Path, root: &Path, config: &str, modules: &[PathBuf]) -> Vec<bool> {
    let script = format!(
        r#"import {{ build }} from {vite:?};
import {{ readdirSync }} from "node:fs";
import {{ pathToFileURL }} from "node:url";
const missing = /not exported|MISSING_EXPORT|does not provide an export|Missing ".*" specifier|ERR_PACKAGE_PATH_NOT_EXPORTED/;
const out = [];
const log = console.log;
console.log = () => {{}};
let index = 0;
for (const input of {inputs}) {{
  const outDir = {root:?} + "/out-ssr/" + index++;
  try {{
    await build({{
      root: {root:?}, configFile: false, logLevel: "silent", ...({config}),
      build: {{ ssr: input, outDir, minify: false, emptyOutDir: true }},
    }});
    const [file] = readdirSync(outDir).filter(name => /\.m?js$/.test(name));
    await import(pathToFileURL(outDir + "/" + file).href);
    out.push(true);
  }} catch (error) {{
    const text = String(error.code ?? "") + " " + String(error.message ?? error);
    if (!missing.test(text)) throw error;
    out.push(false);
  }}
}}
log(JSON.stringify(out));
"#,
        vite = vite(),
        inputs = serde_json::to_string(
            &modules
                .iter()
                .map(|module| module.display().to_string())
                .collect::<Vec<_>>()
        )
        .unwrap(),
        root = root.display().to_string(),
    );
    let runner = dir.join("vite-ssr-run.mjs");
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

/// sol-pr32 1, against Vite 8's server build with Solid external (its default) and Node: a
/// reported name is one the build keeps, so the build's output fails to link; a silent one is
/// dropped, and the output runs. A 1.x subpath fails in every form (Vite resolves the module
/// before it drops anything). In every output mode the host may name.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn api_reports_only_imports_an_externalized_server_build_keeps() {
    let dir = project_dir("retention");
    let mut texts: Vec<String> = RETENTION
        .iter()
        .map(|(source, _)| format!("// @ts-nocheck\n{source}"))
        .collect();
    texts.extend(
        RETAINED_MODULES
            .iter()
            .map(|source| format!("// @ts-nocheck\n{source}")),
    );
    let expected: Vec<bool> = RETENTION
        .iter()
        .map(|(_, kept)| *kept)
        .chain(RETAINED_MODULES.iter().map(|_| true))
        .collect();
    for render in [
        render_of(OutputMode::Ssr),
        RenderConfig::UNKNOWN,
        RenderConfig {
            generate: Known::Known(OutputMode::Ssr),
            ..RenderConfig::UNKNOWN
        },
    ] {
        let found = check(&dir, Platform::Node, &render, "r", &texts);
        for ((text, reported), kept) in texts.iter().zip(&found).zip(&expected) {
            assert_eq!(reported.len(), usize::from(*kept), "{text}\n{reported:#?}");
        }
    }
    let modules: Vec<PathBuf> = texts
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let path = dir.join(format!("src/ssr{index}.js"));
            std::fs::write(&path, text).unwrap();
            path
        })
        .collect();
    for ((text, runs), kept) in texts
        .iter()
        .zip(vite_server_runs(&dir, &dir, "{}", &modules))
        .zip(&expected)
    {
        assert_eq!(runs, !kept, "the server build's output runs\n{text}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// sol-pr32 2: a workspace whose app holds its own copy of `solid-js` (one that still has
/// `./web`), and a shared package the app imports. Vite rooted in the app with `resolve.dedupe`
/// resolves the shared file's `solid-js/web` from the app's copy: the build's output runs.
/// The hoisted 2.0.4 alone has no such subpath: the build fails. The checker reports the shared
/// file's import only in the second workspace.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_copy_the_apps_root_holds_decides_a_shared_packages_import() {
    const SHARED: &str = "// @ts-nocheck\nimport { renderToString } from \"solid-js/web\";\nconsole.log(typeof renderToString);\n";
    for local_copy in [true, false] {
        let dir = project_dir(if local_copy {
            "roots-local"
        } else {
            "roots-hoisted"
        });
        let write = |path: &str, text: &str| {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("apps/web/package.json", "{ \"type\": \"module\" }\n");
        write(
            "apps/web/entry.js",
            "import \"../../packages/shared/shared.js\";\n",
        );
        write("packages/shared/package.json", "{ \"type\": \"module\" }\n");
        write("packages/shared/shared.js", SHARED);
        if local_copy {
            write(
                "apps/web/node_modules/solid-js/package.json",
                "{ \"name\": \"solid-js\", \"type\": \"module\", \"exports\": { \"./web\": \"./web.js\" } }\n",
            );
            write(
                "apps/web/node_modules/solid-js/web.js",
                "export { renderToString } from \"@solidjs/web\";\n",
            );
        }
        let shared = dir.join("packages/shared/shared.js").display().to_string();
        let rule = solid_check::rule(RULE).unwrap();
        let checks = Checks {
            rules: vec![solid_check::RuleSetting::new(
                rule,
                solid_kernel::Severity::Warning,
            )],
            project_rules: Vec::new(),
            ..Checks::default()
        };
        let resolver = NodeResolver::new(ResolveOptions {
            platform: Platform::Node,
            lazy: true,
            ..ResolveOptions::default()
        })
        .with_workspace(vec![dir.clone()]);
        let mut project = Project::with_checks(resolver, checks);
        project.update_many([(shared.as_str(), SHARED)]);
        let files: Vec<_> = project.graph().files().collect();
        Packages::new().load_lazy(&mut project, files, |_| Source::Library);
        let file = project.graph().file(&shared).unwrap();
        let reported = project
            .diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code == RULE)
            .count();
        assert_eq!(
            reported,
            usize::from(!local_copy),
            "local copy: {local_copy}"
        );
        let runs = vite_server_runs(
            &dir,
            &dir.join("apps/web"),
            "{ resolve: { dedupe: [\"solid-js\"] } }",
            &[dir.join("apps/web/entry.js")],
        );
        assert_eq!(runs, [local_copy], "local copy: {local_copy}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---------------------------------------------------------------------------------------------
// The JSX part.

fn compile_options(generate: solidjs_compiler::Generate) -> solidjs_compiler::CompileOptions {
    solidjs_compiler::CompileOptions {
        filename: Some("app.jsx".to_owned()),
        generate,
        module_name: match generate {
            solidjs_compiler::Generate::Universal => "./renderer.mjs".to_owned(),
            _ => "@solidjs/web".to_owned(),
        },
        ..solidjs_compiler::CompileOptions::default()
    }
}

fn render_of(mode: OutputMode) -> RenderConfig {
    RenderConfig {
        generate: Known::Known(mode),
        hydratable: Known::Known(false),
        ..RenderConfig::UNKNOWN
    }
}

/// A reported attribute is the configured compile's own refusal, at the reported span; the
/// silent shapes compile and run with what the 1.x form means there.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn jsx_reports_the_compiles_refusal_and_the_silent_shapes_run() {
    use solidjs_compiler::{Generate, compile};
    let dir = project_dir("jsx");
    // Reported: each compile refuses at the first report.
    for (mode, generate, source, reported) in [
        (
            OutputMode::Dom,
            Generate::Dom,
            "export const App = () => <div classList={{ a: true }} on:click={() => 1} />;\n",
            2,
        ),
        (
            OutputMode::Ssr,
            Generate::Ssr,
            "export const App = () => <main><b attr:title=\"t\" /><i use:tip /></main>;\n",
            2,
        ),
        (
            OutputMode::Dom,
            Generate::Dom,
            "export const App = () => <div on:unit-event={() => 1} />;\n",
            1,
        ),
    ] {
        let text = format!("// @ts-nocheck\n{source}");
        let found = &check(
            &dir,
            Platform::Browser,
            &render_of(mode.clone()),
            "r",
            std::slice::from_ref(&text),
        )[0];
        assert_eq!(found.len(), reported, "{source}\n{found:#?}");
        let error = compile(&text, &compile_options(generate))
            .err()
            .unwrap_or_else(|| panic!("compiles: {source}"));
        let diagnostic = error.diagnostic().expect("a diagnostic");
        assert_eq!(diagnostic.code, "solid/removed-attribute");
        assert_eq!(diagnostic.start, found[0].span.start, "{source}");
    }
    // Silent under SSR: the JSX the server drops; it renders `<div>ok</div>`.
    let dropped = "// @ts-nocheck\nexport const App = () => <div children={<span classList={{ active: true }} />}>ok</div>;\n";
    assert!(
        check(
            &dir,
            Platform::Node,
            &render_of(OutputMode::Ssr),
            "s",
            &[dropped.to_owned()]
        )[0]
        .is_empty()
    );
    let code = compile(dropped, &compile_options(Generate::Ssr))
        .unwrap_or_else(|error| panic!("{error:?}"))
        .code;
    std::fs::write(dir.join("src/ssr-app.mjs"), code).unwrap();
    std::fs::write(
        dir.join("src/ssr.mjs"),
        "import { renderToString } from \"@solidjs/web\";\nimport { App } from \"./ssr-app.mjs\";\nconsole.log(renderToString(App));\n",
    )
    .unwrap();
    let output = std::process::Command::new("node")
        .arg(dir.join("src/ssr.mjs"))
        .current_dir(&dir)
        .output()
        .expect("node");
    let html = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        html.trim(),
        "<div>ok</div>",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // Silent under a universal renderer: it receives `classList` and `on:click` as written and
    // gives them meaning.
    let universal = "// @ts-nocheck\nexport const App = () => (\n  <view classList={{ active: true }}>\n    <circle classList={{ round: true }} />\n    <text on:click={() => \"click\"}>caption</text>\n  </view>\n);\n";
    assert!(
        check(
            &dir,
            Platform::Browser,
            &render_of(OutputMode::Universal),
            "u",
            &[universal.to_owned()]
        )[0]
        .is_empty()
    );
    let code = compile(universal, &compile_options(Generate::Universal))
        .unwrap_or_else(|error| panic!("{error:?}"))
        .code;
    std::fs::write(dir.join("src/app.mjs"), code).unwrap();
    std::fs::write(
        dir.join("src/renderer.mjs"),
        r#"import { createRenderer } from "@solidjs/universal";
const node = (tag) => ({ tag, attrs: {}, children: [], parent: null, listeners: {} });
function set(n, name, value) {
  if (name === "classList") n.attrs.class = Object.keys(value).filter((k) => value[k]).join(" ");
  else if (name.startsWith("on:")) n.listeners[name.slice(3)] = value;
  else n.attrs[name] = value;
}
export const {
  render, effect, memo, createComponent, createElement, createTextNode, insertNode, insert,
  spread, setProp, mergeProps, applyRef, ref,
} = createRenderer({
  // The compile passes an element's static props here, as written.
  createElement(tag, props) {
    const n = node(tag);
    for (const name in props ?? {}) set(n, name, props[name]);
    return n;
  },
  createTextNode: (value) => ({ text: value, parent: null }),
  replaceText: (text, value) => { text.text = value; },
  isTextNode: (n) => "text" in n,
  setProperty: set,
  insertNode(parent, child, anchor) {
    child.parent = parent;
    const at = anchor ? parent.children.indexOf(anchor) : -1;
    if (at < 0) parent.children.push(child); else parent.children.splice(at, 0, child);
  },
  removeNode(parent, child) { parent.children.splice(parent.children.indexOf(child), 1); child.parent = null; },
  getParentNode: (n) => n.parent,
  getFirstChild: (n) => n.children?.[0],
  getNextSibling: (n) => { const s = n.parent?.children; return s ? s[s.indexOf(n) + 1] : undefined; },
});
export const serialize = (n) => "text" in n ? n.text : `<${n.tag}${Object.entries(n.attrs).map(([k, v]) => ` ${k}="${v}"`).join("")}>${n.children.map(serialize).join("")}</${n.tag}>`;
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("src/universal.mjs"),
        r#"import { render, serialize } from "./renderer.mjs";
import { App } from "./app.mjs";
const root = { tag: "root", attrs: {}, children: [], parent: null, listeners: {} };
render(App, root);
const text = root.children[0].children.find((c) => c.tag === "text");
console.log(serialize(root.children[0]) + " " + text.listeners.click());
"#,
    )
    .unwrap();
    let output = std::process::Command::new("node")
        .arg(dir.join("src/universal.mjs"))
        .current_dir(&dir)
        .output()
        .expect("node");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "<view class=\"active\"><circle class=\"round\"></circle><text>caption</text></view> click",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
