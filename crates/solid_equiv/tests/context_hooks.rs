//! Ruling UC at run time (`CheckCx::executes_under_provider`): a plain call of an imported
//! context hook the project host summarizes completes on a component's render path beneath its
//! providers, under real bundling. The premise is the documented one: a component rendered
//! outside every provider throws the hook's own error, and the node after the call never runs.
//!
//! Each probe is a small Vite app, as `imports_initialized`'s (Solid's plugin
//! `@solidjs/vite-plugin` 3.0.1, Vite 8): `src/dialog.jsx` declares the context and its hook,
//! `src/provider.jsx` renders the context's provider around its children, `src/i.jsx`
//! default-exports `App`, which calls the hook and then writes a marker (`__s_a = 1`), and
//! `src/entry.jsx` renders `App` (inside `<Dialog>`, or not). The facts: the project host checks
//! `src/i.jsx` under the configuration it reads off `vite.config.js`, and
//! `CheckCx::executes_under_provider` answers at the marker, per build. The runs: Vite's dev
//! server (`ssrLoadModule`), `vite build --ssr` (bundled, and as native ES modules), `vite
//! build` (bundled, and native, under jsdom), and the dev server's client modules linked
//! natively under jsdom.
//!
//! Wherever the fact says `Proven` in a build, every run of that build that entered `App`
//! wrote the marker with no render error; for the premise twins (`App` outside the provider),
//! every error is the hook's own and the marker is never written. An `Unknown` is never
//! wrong; the twins show what each condition guards.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use std::path::{Path, PathBuf};

use solid_check::{Check, CheckCx};
use solid_kernel::Span;
use solid_project::{Checks, Project};
use solid_resolve::{NodeResolver, Packages, ResolveOptions, Source};
use solid_semantic::executes::Exec;
use solid_semantic::host::Build;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The installed package `name` at a version starting `version` (`pnpm install`'s store).
fn package(name: &str, version: &str) -> PathBuf {
    let store = workspace().join("node_modules/.pnpm");
    let prefix = format!("{}@{version}", name.replace('/', "+"));
    let entry = std::fs::read_dir(&store)
        .expect("pnpm install")
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .unwrap_or_else(|| panic!("{prefix} in {}", store.display()));
    std::fs::canonicalize(entry.path().join("node_modules").join(name)).unwrap()
}

const CONFIG: &str =
    "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };\n";

/// The hook's own error: the only one a premise twin may throw.
const OUTSIDE: &str = "must be used within a `Dialog`";

/// `src/dialog.jsx` as kobalte's `dialog-context.tsx` is written.
fn kobalte_hook() -> String {
    format!(
        "import {{ createContext, useContext }} from \"solid-js\";\nexport const DialogContext = createContext();\nexport function useDialog() {{\n  const context = useContext(DialogContext);\n  if (context === undefined) {{\n    throw new Error(\"[kobalte]: `useDialog` {OUTSIDE} component\");\n  }}\n  return context;\n}}\n"
    )
}

/// `src/provider.jsx`: `Dialog` renders the context's provider with `value`.
fn provider(value: &str) -> String {
    format!(
        "import {{ DialogContext }} from \"./dialog.jsx\";\nexport function Dialog(props) {{\n  return <DialogContext value={{{value}}}>{{props.children}}</DialogContext>;\n}}\n"
    )
}

/// `src/i.jsx`: `App` calls `call` (the hook imported by `imports`), then writes the marker.
fn importer(imports: &str, call: &str) -> String {
    format!(
        "{imports}let __s_a = 0;\nexport function read() {{ return __s_a; }}\nexport default function App() {{\n  const v = {call};\n  __s_a = 1;\n  return <p>{{typeof v}}</p>;\n}}\n"
    )
}

fn plain() -> String {
    importer(
        "import { useDialog } from \"./dialog.jsx\";\n",
        "useDialog()",
    )
}

/// `src/entry.jsx`: renders `App` inside `<Dialog>` (`inside`) or alone.
fn entry(inside: bool) -> String {
    let root = if inside {
        "function Root() { return <Dialog><App /></Dialog>; }\n"
    } else {
        "function Root() { return <App />; }\n"
    };
    format!(
        "import \"./setup.jsx\";\nimport {{ Dialog }} from \"./provider.jsx\";\nimport App, {{ read }} from \"./i.jsx\";\n{root}globalThis.__render(Root);\nexport {{ App, Dialog, read }};\n"
    )
}

/// A probe: its name, the files besides `src/setup.jsx`, the answers at the marker (client
/// then server, `P`: proven), and whether it is a premise twin (expected to throw the hook's
/// own error).
struct Probe {
    name: &'static str,
    files: Vec<(&'static str, String)>,
    answers: &'static str,
    premise: bool,
}

fn app(
    name: &'static str,
    hook: String,
    provided: String,
    i: String,
    inside: bool,
    answers: &'static str,
) -> Probe {
    Probe {
        name,
        files: vec![
            ("src/entry.jsx", entry(inside)),
            ("src/dialog.jsx", hook),
            ("src/provider.jsx", provided),
            ("src/i.jsx", i),
        ],
        answers,
        premise: false,
    }
}

fn probes() -> Vec<Probe> {
    let object = "{ open: true }";
    let mut probes = vec![
        // Proven: kobalte's `DialogContent` under `<Dialog>`.
        app("dialog", kobalte_hook(), provider(object), plain(), true, "P P"),
        // The null-default chain (kobalte's menu): `useContext(C) ?? undefined` in a wrapper.
        app(
            "menu null chain",
            format!(
                "import {{ createContext, useContext }} from \"solid-js\";\nexport const DialogContext = createContext(null);\nexport function useOptionalDialog() {{ return useContext(DialogContext) ?? undefined; }}\nexport function useDialog() {{\n  const context = useOptionalDialog();\n  if (context === undefined) throw new Error(\"`useDialog` {OUTSIDE}\");\n  return context;\n}}\n"
            ),
            provider(object),
            plain(),
            true,
            "P P",
        ),
        // A local component an exported one renders.
        app(
            "local inner",
            kobalte_hook(),
            provider(object),
            "import { useDialog } from \"./dialog.jsx\";\nlet __s_a = 0;\nexport function read() { return __s_a; }\nfunction Inner() {\n  const v = useDialog();\n  __s_a = 1;\n  return <p>{typeof v}</p>;\n}\nexport default function App() { return <Inner />; }\n".into(),
            true,
            "P P",
        ),
        // Twins that stay unproven.
        app(
            "provider value undefined",
            kobalte_hook(),
            provider("undefined"),
            plain(),
            true,
            "U U",
        ),
        app(
            "no provider anywhere",
            kobalte_hook(),
            "export function Dialog(props) { return props.children; }\n".into(),
            plain(),
            true,
            "U U",
        ),
        // `!ctx` guards a falsy value too: a provider of `0` throws.
        app(
            "falsy guard",
            format!(
                "import {{ createContext, useContext }} from \"solid-js\";\nexport const DialogContext = createContext();\nexport function useDialog() {{\n  const context = useContext(DialogContext);\n  if (!context) throw new Error(\"`useDialog` {OUTSIDE}\");\n  return context;\n}}\n"
            ),
            provider("0"),
            plain(),
            true,
            "U U",
        ),
        // The hook reads a member of the value: a getter may throw.
        app(
            "getter",
            format!(
                "import {{ createContext, useContext }} from \"solid-js\";\nexport const DialogContext = createContext();\nexport function useDialog() {{\n  const context = useContext(DialogContext);\n  if (context === undefined) throw new Error(\"`useDialog` {OUTSIDE}\");\n  return context.state;\n}}\n"
            ),
            provider("{ get state() { throw new Error(\"getter ran\"); } }"),
            plain(),
            true,
            "U U",
        ),
        // A factory's hook (Ark/zag's `createContext({ strict })`).
        app(
            "factory hook",
            format!(
                "import {{ createContext as create, useContext }} from \"solid-js\";\nfunction createContext() {{\n  const C = create();\n  const use = () => {{ const c = useContext(C); if (c === undefined) throw new Error(\"`useDialog` {OUTSIDE}\"); return c; }};\n  return [C, use];\n}}\nexport const [DialogContext, useDialog] = createContext();\n"
            ),
            provider(object),
            plain(),
            true,
            "U U",
        ),
        // The hook's module in the importer's import cycle.
        app(
            "hook in the importer's cycle",
            format!("import \"./i.jsx\";\n{}", kobalte_hook()),
            provider(object),
            plain(),
            true,
            "U U",
        ),
        // A hook with a parameter.
        app(
            "argument",
            format!(
                "import {{ createContext, useContext }} from \"solid-js\";\nexport const DialogContext = createContext();\nexport function useDialog(strict) {{\n  const context = useContext(DialogContext);\n  if (strict && context === undefined) throw new Error(\"`useDialog` {OUTSIDE}\");\n  return context;\n}}\n"
            ),
            provider(object),
            importer("import { useDialog } from \"./dialog.jsx\";\n", "useDialog(true)"),
            true,
            "U U",
        ),
        // A hook that calls another module's hook (a foreign call).
        {
            let mut probe = app(
                "hook calling another module's",
                format!(
                    "import {{ createContext, useContext }} from \"solid-js\";\nimport {{ useBase }} from \"./base.jsx\";\nexport const DialogContext = createContext();\nexport function useDialog() {{\n  useBase();\n  const context = useContext(DialogContext);\n  if (context === undefined) throw new Error(\"`useDialog` {OUTSIDE}\");\n  return context;\n}}\n"
                ),
                provider(object),
                plain(),
                true,
                "U U",
            );
            probe
                .files
                .push(("src/base.jsx", "export function useBase() { return 1; }\n".into()));
            probe
        },
        // A module that also writes `module.exports`: no ES-module answer.
        app(
            "commonjs hook",
            format!("{}module.exports.x = 1;\n", kobalte_hook()),
            provider(object),
            plain(),
            true,
            "U U",
        ),
    ];
    // The documented premise twin: `App` outside `<Dialog>`. Proven all the same; the hook
    // throws its own error and the marker is never written.
    let mut outside = app(
        "outside the provider",
        kobalte_hook(),
        provider(object),
        plain(),
        false,
        "P P",
    );
    outside.premise = true;
    probes.push(outside);
    probes
}

/// The probe rule: ruling UC's answer at each `__s_a = 1`, as `client server`.
struct Ask;

impl Check for Ask {
    fn rule(&self) -> &'static str {
        "test/context-hooks"
    }
    fn description(&self) -> &'static str {
        "the fact at each marker"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(offset) = source[at..].find("__s_a = 1") {
            let start = at + offset;
            let span = Span::new(start as u32, (start + "__s_a = 1".len()) as u32);
            let answer = |build| {
                if cx.executes_under_provider(span, build) == Exec::Proven {
                    "P"
                } else {
                    "U"
                }
            };
            found.push(format!(
                "{} {}",
                answer(Build::Client),
                answer(Build::Server)
            ));
            at = start + 1;
        }
        for message in found {
            cx.report(Span::new(0, 0), message, Vec::new());
        }
    }
}

static ASK: Ask = Ask;

const SETUP: &str = "import { isServer, render, renderToString } from \"@solidjs/web\";\nimport { createComponent } from \"solid-js\";\nglobalThis.__render = (App) => {\n  globalThis.__entered += 1;\n  try {\n    if (isServer) renderToString(() => createComponent(App, {}));\n    else render(() => createComponent(App, {}), document.body.appendChild(document.createElement(\"div\")));\n  } catch (e) {\n    globalThis.__errors.push(String(e && e.message || e));\n  }\n};\n";

/// Writes the probe's app at `dir`.
fn write(dir: &Path, probe: &Probe) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    // A repository's root: the config reader reads only the root's.
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
    for (name, version) in [
        ("@solidjs/vite-plugin", "3.0.1"),
        ("solid-js", "2.0.4"),
        ("@solidjs/web", "2.0.4"),
        ("@solidjs/signals", "2.0.4"),
        ("vite", "8."),
        ("jsdom", "25."),
    ] {
        std::os::unix::fs::symlink(package(name, version), dir.join("node_modules").join(name))
            .unwrap();
    }
    std::fs::write(dir.join("vite.config.js"), CONFIG).unwrap();
    std::fs::write(dir.join("src/setup.jsx"), SETUP).unwrap();
    for (path, text) in &probe.files {
        std::fs::write(dir.join(path), text).unwrap();
    }
}

/// The project host over the probe's app at `dir`, and `src/i.jsx`'s id.
fn project(dir: &Path, probe: &Probe) -> (Project<NodeResolver>, solid_project::FileId) {
    let read = solid_project::builds::compile::compile("/vite.config.js", CONFIG)
        .expect("a config the reader reads");
    let checks = Checks {
        rules: vec![solid_check::RuleSetting::new(
            &ASK,
            solid_kernel::Severity::Warning,
        )],
        project_rules: Vec::new(),
        render: read.render,
        ..Checks::default()
    };
    let options = ResolveOptions {
        lazy: true,
        ..ResolveOptions::default()
    };
    let resolver = NodeResolver::new(options).with_workspace(vec![dir.to_owned()]);
    let mut project = Project::with_checks(resolver, checks);
    let texts: Vec<(String, String)> = std::iter::once(("src/setup.jsx", SETUP.to_owned()))
        .chain(probe.files.iter().map(|(path, text)| (*path, text.clone())))
        .map(|(path, text)| (dir.join(path).display().to_string(), text))
        .collect();
    project.update_many(
        texts
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let files: Vec<_> = project.graph().files().collect();
    Packages::new().load_lazy(&mut project, files, |_| Source::Library);
    let importer = project
        .graph()
        .file(&dir.join("src/i.jsx").display().to_string())
        .unwrap();
    (project, importer)
}

/// The facts at `src/i.jsx`'s marker, `client server`.
fn facts(dir: &Path, probe: &Probe) -> String {
    let (project, importer) = project(dir, probe);
    let found: Vec<String> = project
        .diagnostics(importer)
        .iter()
        .filter(|diagnostic| diagnostic.code == "test/context-hooks")
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found[0].clone()
}

/// What each run did: `(label, entered, errors, marker, load error)`.
#[derive(Debug)]
struct Run {
    label: String,
    client: bool,
    entered: u64,
    errors: Vec<String>,
    marker: Option<u64>,
    load: Option<String>,
}

const RUNNER: &str = r#"import { build, createServer } from "vite";
import { JSDOM } from "jsdom";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
const root = process.cwd();
const out = [];
async function run(label, client, load) {
  globalThis.__entered = 0;
  globalThis.__errors = [];
  let dom;
  if (client) {
    dom = new JSDOM("<!doctype html><html><body></body></html>");
    for (const key of ["window", "document", "Node", "Element", "HTMLElement", "Text", "Comment", "DocumentFragment", "MutationObserver"]) {
      globalThis[key] = dom.window[key];
    }
  }
  const entry = { label, client, entered: 0, errors: [], marker: null, load: null };
  try {
    const module = await load();
    entry.marker = module.read();
  } catch (e) {
    entry.load = String(e && e.message || e);
  }
  entry.entered = globalThis.__entered;
  entry.errors = globalThis.__errors;
  if (client) {
    for (const key of ["window", "document", "Node", "Element", "HTMLElement", "Text", "Comment", "DocumentFragment", "MutationObserver"]) {
      delete globalThis[key];
    }
  }
  out.push(entry);
}
const server = await createServer({
  root, logLevel: "silent", appType: "custom",
  server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true, include: [] },
});
try {
  await run("dev ssr", false, () => server.ssrLoadModule("/src/entry.jsx"));
} finally {
  await server.close();
}
// Builds last: a build sets `NODE_ENV` for the process.
for (const [label, client, native] of [["build ssr", false, false], ["build ssr native", false, true], ["build client", true, false], ["build client native", true, true]]) {
  const dir = path.join(root, "out", label.replaceAll(" ", "-"));
  try {
    await build({
      root, logLevel: "silent",
      build: {
        outDir: dir, emptyOutDir: true, minify: false,
        ssr: client ? false : "src/entry.jsx",
        rollupOptions: {
          input: "src/entry.jsx",
          preserveEntrySignatures: "strict",
          output: native
            ? { format: "es", preserveModules: true, entryFileNames: "[name].mjs" }
            : { format: "es", entryFileNames: "entry.mjs" },
        },
      },
    });
  } catch (e) {
    out.push({ label, client, entered: 0, errors: [], marker: null, load: "build: " + String(e && e.message || e) });
    continue;
  }
  // Native: the modules keep their paths under the output directory (the client's from the file
  // system's root where a link moves the packages out of the project's).
  const found = native
    ? fs.readdirSync(dir, { recursive: true }).map((file) => path.join(dir, file)).find((file) => file.endsWith(path.join("src", "entry.mjs"))) ?? path.join(dir, "entry.mjs")
    : path.join(dir, "entry.mjs");
  await run(label, client, () => import(pathToFileURL(found).href));
}
console.log(JSON.stringify(out));
"#;

/// Vite's dev server for the client, in a process of its own (`DEV_NATIVE` loads from it):
/// Solid's plugin without its refresh pass (development-only HMR wrappers, which import Vite's
/// client).
const DEV_SERVER: &str = r#"import { createServer } from "vite";
import solid from "@solidjs/vite-plugin";
const server = await createServer({
  root: process.cwd(), configFile: false, plugins: [solid({ refresh: false })],
  logLevel: "silent", appType: "custom",
  server: { port: 0, strictPort: false, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true, include: [] },
});
await server.listen();
console.log(server.resolvedUrls.local[0]);
process.stdin.on("end", () => server.close().then(() => process.exit(0)));
process.stdin.resume();
"#;

/// The browser's loader on Vite's dev server: each module as the server transforms it for the
/// client, fetched and linked by Node as a native ES module, under jsdom.
const DEV_NATIVE: &str = r#"import { spawn } from "node:child_process";
import { JSDOM } from "jsdom";
import { register } from "node:module";
const child = spawn(process.execPath, ["dev-server.mjs"], { stdio: ["pipe", "pipe", "inherit"] });
const base = await new Promise((resolve) => child.stdout.once("data", (data) => resolve(String(data).trim())));
register("data:text/javascript," + encodeURIComponent(`
export async function resolve(specifier, context, next) {
  if (specifier.startsWith("http:")) return { url: specifier, shortCircuit: true };
  if (context.parentURL && context.parentURL.startsWith("http:")) return { url: new URL(specifier, context.parentURL).href, shortCircuit: true };
  return next(specifier, context);
}
export async function load(url, context, next) {
  if (url.startsWith("http:")) return { format: "module", source: await (await fetch(url)).text(), shortCircuit: true };
  return next(url, context);
}`));
const dom = new JSDOM("<!doctype html><html><body></body></html>");
for (const key of ["window", "document", "Node", "Element", "HTMLElement", "Text", "Comment", "DocumentFragment", "MutationObserver"]) {
  globalThis[key] = dom.window[key];
}
globalThis.__entered = 0;
globalThis.__errors = [];
const entry = { label: "dev client native", client: true, entered: 0, errors: [], marker: null, load: null };
try {
  entry.marker = (await import(base + "src/entry.jsx")).read();
} catch (e) {
  entry.load = String(e && e.message || e);
}
entry.entered = globalThis.__entered;
entry.errors = globalThis.__errors;
console.log(JSON.stringify([entry]));
child.kill();
process.exit(0);
"#;

/// Runs `script` (written at `name`) with Node in `dir`, and reads the runs it prints last.
fn node(dir: &Path, name: &str, script: &str) -> Vec<serde_json::Value> {
    let runner = dir.join(name);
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
    let value: serde_json::Value = serde_json::from_str(
        stdout
            .lines()
            .rev()
            .find(|line| line.starts_with('['))
            .unwrap_or_default(),
    )
    .expect("the runs' JSON");
    value.as_array().unwrap().clone()
}

fn runs(dir: &Path) -> Vec<Run> {
    std::fs::write(dir.join("dev-server.mjs"), DEV_SERVER).unwrap();
    let mut runs = node(dir, "probe.mjs", RUNNER);
    runs.extend(node(dir, "dev-native.mjs", DEV_NATIVE));
    runs.iter()
        .map(|run| Run {
            label: run["label"].as_str().unwrap().to_owned(),
            client: run["client"].as_bool().unwrap(),
            entered: run["entered"].as_u64().unwrap(),
            errors: run["errors"]
                .as_array()
                .unwrap()
                .iter()
                .map(|error| error.as_str().unwrap_or_default().to_owned())
                .collect(),
            marker: run["marker"].as_u64(),
            load: run["load"].as_str().map(str::to_owned),
        })
        .collect()
}

/// Whether a run breaks a `Proven`: it entered `App` and a render threw, or the marker is not
/// written.
fn broken(run: &Run) -> bool {
    run.entered > 0 && (!run.errors.is_empty() || run.marker != Some(1))
}

/// Solid 2.0.4's `getContext` error (`ContextNotFoundError`), which `useContext` throws inside
/// the hook before its own guard: a context with no default read outside every provider.
const NOT_FOUND: &str = "Context has no provider above this read";

/// Whether a premise twin's run failed as the premise says: the hook's call threw (its own
/// guard's error, or Solid's `ContextNotFoundError` inside it; the server's production build
/// strips the message to `Error`), and the marker was never written.
fn premise_failure(run: &Run) -> bool {
    run.load.is_none()
        && run.marker != Some(1)
        && !run.errors.is_empty()
        && run.errors.iter().all(|error| {
            error.contains(OUTSIDE)
                || error.contains(NOT_FOUND)
                || (error == "Error" && !run.client && run.label.starts_with("build"))
        })
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_hook_call_completes_beneath_its_provider() {
    let mut failures = Vec::new();
    let mut witnessed = Vec::new();
    let mut table = Vec::new();
    for (index, probe) in probes().iter().enumerate() {
        let dir =
            std::env::temp_dir().join(format!("solid-equiv-hooks-{}-{index}", std::process::id()));
        write(&dir, probe);
        let dir = std::fs::canonicalize(&dir).unwrap();
        let answers = facts(&dir, probe);
        if answers != probe.answers {
            failures.push(format!(
                "{}: the facts say {answers}, expected {}",
                probe.name, probe.answers
            ));
        }
        let (client, server) = answers.split_once(' ').unwrap();
        let mut ran = 0;
        for run in runs(&dir) {
            let proven = if run.client { client } else { server } == "P";
            if broken(&run) {
                witnessed.push(format!("{}: {}", probe.name, run.label));
                if proven && !(probe.premise && premise_failure(&run)) {
                    failures.push(format!("{}: proven, but {run:?}", probe.name));
                }
            }
            if probe.premise && !premise_failure(&run) {
                failures.push(format!("{}: not the hook's own throw: {run:?}", probe.name));
            }
            // A module that writes `module.exports` too: Solid's plugin refuses it in the SSR
            // build, Vite's dev server serves it as written, and the client bundle keeps the
            // write (no `module` in an ES module): no run renders it (vacuous; the facts say
            // `U U`).
            let refused = probe.name.contains("commonjs");
            if !refused && run.entered == 0 {
                failures.push(format!("{}: never rendered: {run:?}", probe.name));
            }
            if run
                .load
                .as_deref()
                .is_some_and(|load| load.starts_with("build: "))
                && !refused
            {
                failures.push(format!("{}: {run:?}", probe.name));
            }
            ran += 1;
        }
        table.push(format!("{}: {answers} ({ran} runs)", probe.name));
        if std::env::var_os("KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    eprintln!("{}", table.join("\n"));
    // Each twin's failure shows up at run time (each condition guards a real failure).
    for twin in [
        "outside the provider: build client",
        "outside the provider: dev ssr",
        "provider value undefined: build client",
        "no provider anywhere: build client",
        "falsy guard: build client",
        "getter: build client",
    ] {
        if !witnessed.iter().any(|seen| seen == twin) {
            failures.push(format!("no witness: {twin} (witnessed: {witnessed:?})"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
