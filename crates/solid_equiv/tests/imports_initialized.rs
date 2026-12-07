//! Reading an import completes (research F1, `CheckCx::import_initialized`): where the project
//! host proves an import's binding initialized wherever the importer reads it, a component that
//! reads it runs past the read, under real bundling.
//!
//! Each probe is a small Vite app (`src/`, Solid's plugin `@solidjs/vite-plugin` 3.0.1, Vite
//! 8): `src/i.jsx` default-exports `App`, which reads an import and then writes a marker
//! (`__s_a = 1`, a `let` of the module); `src/setup.jsx` installs `__render`, which renders a
//! component (`renderToString` on the server, `render` into the document on the client) and
//! records what it throws; `src/entry.jsx` imports the setup, then the app, and renders `App`
//! once its modules ran. A probe's other modules may render `App` too, while they run (an
//! import cycle's member does so before its `const` is set).
//!
//! The facts: the project host (`solid_project`, the installed packages resolved as
//! `solid-check` does) checks `src/i.jsx` under the render configuration it reads off the
//! probe's `vite.config.js` (`solid_project::builds::compile`), and `CheckCx::executes` answers
//! at the marker, per build. The runs, each a fresh process state for the app:
//!
//! - server: Vite's dev server (`ssrLoadModule`, its module runner), `vite build --ssr`
//!   (Rolldown's bundle), and the same build as native ES modules (`preserveModules`, run by
//!   Node: the loader a browser is on Vite's dev server);
//! - client: `vite build` (the bundle) and the same as native ES modules, under jsdom; and the
//!   browser's loader on Vite's dev server (`dev client native`: each module as the dev server
//!   transforms it for the client, linked by Node as a native ES module, under jsdom; Solid's
//!   plugin without its development-only refresh pass). Rolldown's bundles turn a `const` into
//!   a `var` (a read in a cycle gives `undefined`), and Vite's module runner reads an import as
//!   a member of the module's exports: the native loader is where a cycle's `const` throws.
//!
//! Wherever the fact says `Proven` in a build, every run of that build that entered `App`
//! wrote the marker, and no render threw. An `Unknown` is never wrong; the twins show what
//! each premise guards (a run where the read throws, or reads through a getter that throws).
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

/// A config the reader attests nothing of Vite's flags under (`define` may replace one).
const UNATTESTED: &str = "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()], define: {} };\n";

const SETUP: &str = "import { isServer, render, renderToString } from \"@solidjs/web\";\nimport { createComponent } from \"solid-js\";\nglobalThis.__render = (App) => {\n  globalThis.__entered += 1;\n  try {\n    if (isServer) renderToString(() => createComponent(App, {}));\n    else render(() => createComponent(App, {}), document.body.appendChild(document.createElement(\"div\")));\n  } catch (e) {\n    globalThis.__errors.push(String(e && e.message || e));\n  }\n};\n";

/// The entry, with `before` imported first (a module that renders while it runs).
fn entry(before: &str) -> String {
    format!(
        "import \"./setup.jsx\";\n{before}import App, {{ read }} from \"./i.jsx\";\nglobalThis.__render(App);\nexport {{ App, read }};\n"
    )
}

/// `src/i.jsx`: `App` reads `read_expr` (after `imports`), then writes the marker.
fn importer(imports: &str, read_expr: &str) -> String {
    format!(
        "{imports}let __s_a = 0;\nexport function read() {{ return __s_a; }}\nexport default function App() {{\n  const v = {read_expr};\n  __s_a = 1;\n  return <p>{{typeof v}}</p>;\n}}\n"
    )
}

/// A probe: its name, the config, the files besides `src/setup.jsx`, and the answers at the
/// marker, client then server (`P`: proven).
struct Probe {
    name: &'static str,
    config: &'static str,
    files: Vec<(&'static str, String)>,
    answers: &'static str,
}

/// (Each `const` holds an object: Rolldown folds a primitive into its reads, which removes the
/// read a probe is about.)
///
/// A module that renders `App` while it runs, before the declarations after it.
const RENDERS: &str = "import App from \"./i.jsx\";\nglobalThis.__render(App);\n";

const GETTER_CJS: &str = "exports.ok = 1;\nObject.defineProperty(exports, \"C\", { enumerable: true, get() { throw new Error(\"getter ran at the read\"); } });\n";

fn probes() -> Vec<Probe> {
    let plain = || importer("import { C } from \"./t.js\";\n", "C");
    vec![
        // B: an acyclic `const`.
        Probe {
            name: "acyclic const",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", plain()),
                ("src/t.js", "export const C = { n: 1 };\n".into()),
            ],
            answers: "P P",
        },
        // The same, Vite not attested: no loader premise (webpack reuses a failed module).
        Probe {
            name: "acyclic const, Vite unattested",
            config: UNATTESTED,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", plain()),
                ("src/t.js", "export const C = { n: 1 };\n".into()),
            ],
            answers: "U U",
        },
        // A cycle: `t` renders `App` before its `const` (native ES modules: a ReferenceError).
        Probe {
            name: "cycle const",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("import \"./t.js\";\n")),
                ("src/i.jsx", plain()),
                ("src/t.js", format!("{RENDERS}export const C = {{ n: 1 }};\n")),
            ],
            answers: "U U",
        },
        // A: a function declaration in the same cycle.
        Probe {
            name: "cycle function",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("import \"./t.js\";\n")),
                ("src/i.jsx", importer("import { f } from \"./t.js\";\n", "f")),
                ("src/t.js", format!("{RENDERS}export function f() {{}}\n")),
            ],
            answers: "P P",
        },
        // A, Vite unattested: hoisted functions need no loader premise.
        Probe {
            name: "cycle function, Vite unattested",
            config: UNATTESTED,
            files: vec![
                ("src/entry.jsx", entry("import \"./t.js\";\n")),
                ("src/i.jsx", importer("import { f } from \"./t.js\";\n", "f")),
                ("src/t.js", format!("{RENDERS}export function f() {{}}\n")),
            ],
            answers: "P P",
        },
        // An anonymous default function in the cycle (Vite's dev server reads `undefined`).
        Probe {
            name: "cycle default function",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("import \"./t.js\";\n")),
                ("src/i.jsx", importer("import d from \"./t.js\";\n", "d")),
                ("src/t.js", format!("{RENDERS}export default function () {{}}\n")),
            ],
            answers: "P P",
        },
        // `export default f`: the module's own binding, set when the statement runs.
        Probe {
            name: "cycle snapshot default",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("import \"./t.js\";\n")),
                ("src/i.jsx", importer("import d from \"./t.js\";\n", "d")),
                ("src/t.js", format!("{RENDERS}function f() {{}}\nexport default f;\n")),
            ],
            answers: "U U",
        },
        // The importer in a cycle of its own (`x` renders it before `t` ran), the target
        // outside it: Vite's dev server throws too.
        Probe {
            name: "importer in a cycle",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                (
                    "src/i.jsx",
                    importer("import \"./x.js\";\nimport { C } from \"./t.js\";\n", "C"),
                ),
                ("src/x.js", RENDERS.into()),
                ("src/t.js", "export const C = { n: 1 };\n".into()),
            ],
            answers: "U U",
        },
        // A chain of re-exports to an acyclic `const`, and to a function in a cycle.
        Probe {
            name: "re-export chain",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                (
                    "src/i.jsx",
                    importer("import { D } from \"./barrel.js\";\n", "D"),
                ),
                (
                    "src/barrel.js",
                    "export * from \"./t.js\";\nexport { C as D } from \"./t.js\";\n".into(),
                ),
                ("src/t.js", "export const C = { n: 1 };\n".into()),
            ],
            answers: "P P",
        },
        Probe {
            name: "re-export chain to a function in a cycle",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("import \"./t.js\";\n")),
                (
                    "src/i.jsx",
                    importer("import { f } from \"./barrel.js\";\n", "f"),
                ),
                ("src/barrel.js", "export * from \"./t.js\";\n".into()),
                ("src/t.js", format!("{RENDERS}export function f() {{}}\n")),
            ],
            answers: "P P",
        },
        // CommonJS: a bundle reads the export through its getter, at the read.
        Probe {
            name: "commonjs target",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                (
                    "src/i.jsx",
                    importer("import { C } from \"./t.cjs\";\n", "C"),
                ),
                ("src/t.cjs", GETTER_CJS.into()),
            ],
            answers: "U U",
        },
        // A module with ES module syntax and CommonJS's `exports` or `module` (research F1's
        // CommonJS rule, `Summary::esm`): Rolldown and Vite's loaders read it as an ES module,
        // so the read completes wherever the module ran (`exports.D` is dropped from the
        // bundles; Vite's dev server serves it as written, and `exports` is undefined there:
        // it fails to load, vacuous); a module that writes `module.exports` behind a test of
        // `module` runs as an ES module everywhere. No run witnesses the rule here: it is
        // caution (a loader with CommonJS interop for such a module would read the export
        // through `exports`).
        Probe {
            name: "mixed commonjs, exports",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", plain()),
                ("src/t.js", "export const C = { n: 1 };\nexports.D = 1;\n".into()),
            ],
            answers: "U U",
        },
        Probe {
            name: "mixed commonjs, module.exports",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", plain()),
                (
                    "src/t.js",
                    "export const C = { n: 1 };\nif (typeof module === \"object\") module.exports = { C: 1 };\n"
                        .into(),
                ),
            ],
            answers: "U U",
        },
        // A namespace of ES modules, acyclic: its members are initialized.
        Probe {
            name: "namespace",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", importer("import * as ns from \"./t.js\";\n", "ns.C")),
                (
                    "src/t.js",
                    "export const C = { n: 1 };\nexport * from \"./u.js\";\n".into(),
                ),
                ("src/u.js", "export const D = 2;\n".into()),
            ],
            answers: "P P",
        },
        // One of its stars CommonJS: the member is a getter.
        Probe {
            name: "namespace over commonjs",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", importer("import * as ns from \"./t.js\";\n", "ns.C")),
                ("src/t.js", "export * from \"./u.cjs\";\n".into()),
                ("src/u.cjs", GETTER_CJS.into()),
            ],
            answers: "U U",
        },
        // B: the target throws while it loads. Vite never hands out the importer: `App` never
        // runs (vacuous).
        Probe {
            name: "target throws at load",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", plain()),
                (
                    "src/t.js",
                    "if (globalThis.__entered >= 0) throw new Error(\"t failed\");\nexport const C = { n: 1 };\n"
                        .into(),
                ),
            ],
            answers: "P P",
        },
        // A dynamic import back into the importer closes a cycle.
        Probe {
            name: "dynamic import back",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", plain()),
                (
                    "src/t.js",
                    "export const C = { n: 1 };\nexport const load = () => import(\"./i.jsx\");\n".into(),
                ),
            ],
            answers: "U U",
        },
        // A root-relative specifier back to the importer (Vite resolves `/src/…` from its root,
        // the resolver from the disk's: no file there).
        Probe {
            name: "root-relative import back",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("import \"./t.js\";\n")),
                ("src/i.jsx", plain()),
                (
                    "src/t.js",
                    "import App from \"/src/i.jsx\";\nglobalThis.__render(App);\nexport const C = { n: 1 };\n".into(),
                ),
            ],
            answers: "U U",
        },
        // The dynamic import back, a comment before its parenthesis.
        Probe {
            name: "dynamic import back, commented",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                ("src/i.jsx", plain()),
                (
                    "src/t.js",
                    "export const C = { n: 1 };\nexport const load = () => import /* c */ (\"./i.jsx\");\n".into(),
                ),
            ],
            answers: "U U",
        },
        // A stylesheet the closure reaches loads no module of the project.
        Probe {
            name: "stylesheet",
            config: CONFIG,
            files: vec![
                ("src/entry.jsx", entry("")),
                (
                    "src/i.jsx",
                    importer("import \"./i.css\";\nimport { C } from \"./t.js\";\n", "C"),
                ),
                ("src/i.css", "p { color: red; }\n".into()),
                ("src/t.js", "export const C = { n: 1 };\n".into()),
            ],
            answers: "P P",
        },
    ]
}

/// The probe rule: the facts at each `__s_<key> = 1`, as `key client server`.
struct Ask;

impl Check for Ask {
    fn rule(&self) -> &'static str {
        "test/imports-initialized"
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
                if cx.executes(span, build) == Exec::Proven {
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
    std::fs::write(dir.join("vite.config.js"), probe.config).unwrap();
    std::fs::write(dir.join("src/setup.jsx"), SETUP).unwrap();
    for (path, text) in &probe.files {
        std::fs::write(dir.join(path), text).unwrap();
    }
}

/// The project host over the probe's app at `dir`, and `src/i.jsx`'s id.
fn project(dir: &Path, probe: &Probe) -> (Project<NodeResolver>, solid_project::FileId) {
    let read = solid_project::builds::compile::compile("/vite.config.js", probe.config)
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
        .chain(
            probe
                .files
                .iter()
                .filter(|(path, _)| !path.ends_with(".css"))
                .map(|(path, text)| (*path, text.clone())),
        )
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

/// The facts at the importer's marker, `client server`.
fn marker(project: &Project<NodeResolver>, importer: solid_project::FileId) -> String {
    let found: Vec<String> = project
        .diagnostics(importer)
        .iter()
        .filter(|diagnostic| diagnostic.code == "test/imports-initialized")
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found[0].clone()
}

/// The facts at `src/i.jsx`'s marker, `client server`.
fn facts(dir: &Path, probe: &Probe) -> String {
    let (project, importer) = project(dir, probe);
    marker(&project, importer)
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

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reading_an_import_completes_where_proven() {
    let mut failures = Vec::new();
    let mut witnessed = Vec::new();
    for (index, probe) in probes().iter().enumerate() {
        let dir = std::env::temp_dir().join(format!(
            "solid-equiv-initialized-{}-{index}",
            std::process::id()
        ));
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
        for run in runs(&dir) {
            let proven = if run.client { client } else { server } == "P";
            if broken(&run) {
                witnessed.push(format!("{}: {}", probe.name, run.label));
                if proven {
                    failures.push(format!("{}: proven, but {run:?}", probe.name));
                }
            }
            // Not vacuous: every run renders `App`, but where the target throws while it loads
            // (no run hands out the importer) and where the build is refused (below).
            let throws = probe.name == "target throws at load";
            // A CommonJS module: Solid's plugin refuses it in the SSR build (below), and Vite's
            // dev server serves it as written (no `exports` in a native module): vacuous.
            let refused = probe.name.contains("commonjs")
                && (!run.client || run.label == "dev client native");
            if throws && (run.entered > 0 || run.load.is_none()) {
                failures.push(format!("{}: the importer ran: {run:?}", probe.name));
            }
            if !throws && !refused && run.entered == 0 {
                failures.push(format!("{}: never rendered: {run:?}", probe.name));
            }
            // Every build must succeed, but a server build over a CommonJS module, which Solid's
            // plugin refuses (it appends an `export` to every module of the SSR environment):
            // no server runs it (vacuous).
            if run
                .load
                .as_deref()
                .is_some_and(|load| load.starts_with("build: "))
                && !(probe.name.contains("commonjs") && !run.client)
            {
                failures.push(format!("{}: {run:?}", probe.name));
            }
        }
        if std::env::var_os("KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    // The twins' failure modes show up somewhere (each premise guards a real failure).
    for twin in [
        "cycle const: dev client native",
        "importer in a cycle: dev ssr",
        "root-relative import back: dev client native",
        "commonjs target: build client",
        "namespace over commonjs: build client",
    ] {
        if !witnessed.iter().any(|seen| seen == twin) {
            failures.push(format!("no witness: {twin} (witnessed: {witnessed:?})"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A far edit (a module the importer reaches through another) that closes an import cycle
/// through the importer asks it again: `evaluated` no more, and again once the edit is undone.
#[test]
#[ignore = "needs `pnpm install`"]
fn an_edit_far_away_closing_a_cycle_asks_again() {
    let probe = Probe {
        name: "far edit",
        config: CONFIG,
        files: vec![
            ("src/entry.jsx", entry("")),
            (
                "src/i.jsx",
                importer("import { C } from \"./t.js\";\n", "C"),
            ),
            (
                "src/t.js",
                "import \"./u.js\";\nexport const C = { n: 1 };\n".into(),
            ),
            ("src/u.js", "export const U = 1;\n".into()),
        ],
        answers: "P P",
    };
    let dir = std::env::temp_dir().join(format!(
        "solid-equiv-initialized-far-{}",
        std::process::id()
    ));
    write(&dir, &probe);
    let dir = std::fs::canonicalize(&dir).unwrap();
    let (mut project, importer) = project(&dir, &probe);
    let u = dir.join("src/u.js").display().to_string();
    assert_eq!(marker(&project, importer), "P P");
    project.update(&u, "import \"./i.jsx\";\nexport const U = 1;\n");
    assert_eq!(
        marker(&project, importer),
        "U U",
        "a cycle closed through `u`"
    );
    project.update(&u, "export const U = 1;\n");
    assert_eq!(marker(&project, importer), "P P", "the cycle opened again");
    // A module created where `u` imports one that did not exist (a relative specifier that
    // names no file is `Target::Unresolved`: the closure is incomplete), created closing a
    // cycle, then edited out of it.
    project.update(&u, "import \"./v.js\";\nexport const U = 1;\n");
    let v = dir.join("src/v.js").display().to_string();
    let cyclic_v = "import \"./i.jsx\";\nexport const V = 1;\n";
    std::fs::write(&v, cyclic_v).unwrap();
    project.update(&v, cyclic_v);
    assert_eq!(
        marker(&project, importer),
        "U U",
        "a cycle closed through a new `v`"
    );
    project.update(&v, "export const V = 1;\n");
    assert_eq!(
        marker(&project, importer),
        "P P",
        "`v` edited out of the cycle"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file created beside a module the importer reaches (`u.ts` beside `u.js`, which `t` imports
/// as `./u.js`) moves no import of `t`'s (the resolver finds `u.js` as written), yet
/// `./u.js` names two files now (TypeScript and esbuild take `u.ts` for it), so no host's answer is
/// proven: the closure is incomplete, and the importer, whose own imports did not move, is
/// asked again (an edit asks again the readers that reach what it may move, the candidates
/// beside the file it created included).
#[test]
#[ignore = "needs `pnpm install`"]
fn a_file_created_beside_a_module_far_away_asks_again() {
    let probe = Probe {
        name: "far sibling",
        config: CONFIG,
        files: vec![
            ("src/entry.jsx", entry("")),
            (
                "src/i.jsx",
                importer("import { C } from \"./t.js\";\n", "C"),
            ),
            (
                "src/t.js",
                "import \"./u.js\";\nexport const C = { n: 1 };\n".into(),
            ),
            ("src/u.js", "export const U = 1;\n".into()),
        ],
        answers: "P P",
    };
    let dir = std::env::temp_dir().join(format!(
        "solid-equiv-initialized-sibling-{}",
        std::process::id()
    ));
    write(&dir, &probe);
    let dir = std::fs::canonicalize(&dir).unwrap();
    let (mut project, importer) = project(&dir, &probe);
    assert_eq!(marker(&project, importer), "P P");
    let sibling = dir.join("src/u.ts").display().to_string();
    std::fs::write(&sibling, "export const U = 2;\n").unwrap();
    project.update(&sibling, "export const U = 2;\n");
    assert_eq!(
        marker(&project, importer),
        "U U",
        "`./u.js` names `u.js` and `u.ts`"
    );
    // What a fresh load of the same files answers.
    let mut both = probe;
    both.files
        .push(("src/u.ts", "export const U = 2;\n".into()));
    let (fresh, importer) = self::project(&dir, &both);
    assert_eq!(marker(&fresh, importer), "U U", "a fresh load");
    let _ = std::fs::remove_dir_all(&dir);
}
