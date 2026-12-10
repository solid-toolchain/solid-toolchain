//! The build fact (`solid_project::builds`): which builds load each module, from a Vite app's
//! `index.html` and the SSR entries its config names (Solid 2's server renderers called there),
//! over the imports every bundler keeps, and which exported functions a server build renders
//! per request (#147); and the two rules that ask it (`solid/no-single-arg-create-effect`,
//! `solid/no-module-scope-reactive-primitive`) reporting only where it proves the build.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use std::collections::BTreeMap;

use solid_project::{Checks, FileId, Project, RelativeResolver};
use solid_semantic::host::Build;

/// Relative imports, JavaScript no program checks, and the files the project does not hold
/// (`package.json`, `index.html`), by path.
struct Disk(BTreeMap<String, String>);

impl solid_project::Resolver for Disk {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        RelativeResolver::default().resolve(importer, specifier, files)
    }

    fn js_programs(&self, _: &str) -> solid_project::JsPrograms {
        solid_project::JsPrograms::Unchecked
    }

    fn exists_beyond_project(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }

    fn read_beyond_project(&self, path: &str) -> Option<String> {
        self.0.get(path).cloned()
    }

    fn html_pages(&self, directory: &str) -> Option<Vec<String>> {
        Some(
            self.0
                .keys()
                .filter(|path| {
                    path.strip_prefix(directory)
                        .is_some_and(|rest| rest.starts_with('/'))
                        && (path.ends_with(".html") || path.ends_with(".htm"))
                        && !path.contains("/node_modules/")
                })
                .cloned()
                .collect(),
        )
    }

    /// A minimal reading of the scripts (the real one is `solid_resolve`'s, tested there and
    /// through the command line): Vite runs here when some script's words hold `vite` and none
    /// moves it (`cd`, `--root`, `--config`).
    fn vite_runs(&self, directory: &str) -> solid_project::ViteRuns {
        let Some(manifest) = self.0.get(&format!("{directory}/package.json")) else {
            return solid_project::ViteRuns::Unknown;
        };
        let manifest: serde_json::Value = serde_json::from_str(manifest).unwrap();
        let scripts: Vec<&str> = manifest["scripts"]
            .as_object()
            .map(|scripts| {
                scripts
                    .values()
                    .filter_map(|script| script.as_str())
                    .collect()
            })
            .unwrap_or_default();
        if scripts.iter().any(|script| {
            script.contains("cd ") || script.contains("--root") || script.contains("--config")
        }) || !scripts
            .iter()
            .any(|script| script.split_whitespace().any(|word| word == "vite"))
        {
            return solid_project::ViteRuns::Unknown;
        }
        solid_project::ViteRuns::Here {
            ssr: scripts.iter().any(|script| script.contains("--ssr")),
        }
    }
}

fn load(files: &[(&str, &str)], disk: &[(&str, &str)]) -> Project<Disk> {
    let disk = Disk(
        disk.iter()
            .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
            .collect(),
    );
    let mut project = Project::with_checks(disk, Checks::default());
    project.update_many(files.iter().copied());
    project
}

fn id(project: &Project<Disk>, path: &str) -> FileId {
    project
        .graph()
        .file(path)
        .unwrap_or_else(|| panic!("no {path}"))
}

/// The diagnostics of `rule` in `path`, as the source they cover.
fn reported(project: &Project<Disk>, path: &str, rule: &str) -> Vec<String> {
    let file = id(project, path);
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .into_iter()
        .filter(|diagnostic| diagnostic.code == rule)
        .map(|diagnostic| {
            text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
        })
        .collect()
}

const EFFECT: &str = "solid/no-single-arg-create-effect";
const MODULE_SCOPE: &str = "solid/no-module-scope-reactive-primitive";

/// `(client, server)` proven for `path`.
fn loaded(project: &Project<Disk>, path: &str) -> (bool, bool) {
    let file = id(project, path);
    let builds = project.builds();
    (
        builds.answer(file, Build::Client) == solid_check::types::Answer::Yes,
        builds.answer(file, Build::Server) == solid_check::types::Answer::Yes,
    )
}

const SSR_PACKAGE: &str = r#"{ "type": "module", "scripts": { "dev": "node server.js", "build": "vite build" }, "dependencies": { "solid-js": "2.0.4", "@solidjs/web": "2.0.4" } }"#;
const SSR_CONFIG: &str = "import { defineConfig } from 'vite';
import solid from 'vite-plugin-solid';
export default defineConfig({ plugins: [solid({ ssr: true })], build: { ssr: 'src/entry-server.jsx' } });";
const SSR_HTML: &str = r#"<!doctype html><html><body><div id="app"><!--app-html--></div>
<script type="module" src="/src/entry-client.jsx"></script></body></html>"#;

/// A Solid 2 app Vite renders on the server: `index.html` loads the client entry, the config
/// names the server entry, which renders the app with `@solidjs/web`'s `renderToString`.
fn ssr_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("/ssr/vite.config.ts", SSR_CONFIG),
        (
            "/ssr/src/entry-client.jsx",
            "// @ts-nocheck
import { hydrate } from '@solidjs/web';
import { App } from './App.jsx';
import { track } from './lib/client-only.js';
track();
hydrate(() => <App />, document.getElementById('app'));",
        ),
        (
            "/ssr/src/entry-server.jsx",
            "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import { App } from './App.jsx';
import { logRequest } from './lib/server-only.js';
export function render(url) { logRequest(); return renderToString(() => <App who={url} />); }",
        ),
        (
            "/ssr/src/App.jsx",
            "// @ts-nocheck
import { createEffect, createSignal } from 'solid-js';
import { Counter } from './components/Counter.jsx';
import { save } from './lib/actions.js';
const [name, setName] = createSignal('');
function Greeting(props) { setName(props.who); return <p>{name()}</p>; }
// One argument: the client build throws there, the server build runs its compute, which
// returns (a `console.log` is a host call nothing proves completes: Greeting's tag would not
// be proven to run, #276).
export function App(props) {
  createEffect(() => 'app');
  return <main><Greeting who={props.who} /><Counter /><button onClick={() => save(1)}>s</button></main>;
}",
        ),
        (
            "/ssr/src/lib/client-only.js",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
createEffect(() => document.title);
export function track() {}",
        ),
        (
            "/ssr/src/lib/server-only.js",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
createEffect(() => 1);
export function logRequest() {}",
        ),
        (
            "/ssr/src/lib/actions.js",
            "'use server';
// @ts-nocheck
import { audit } from './audit.js';
export async function save(value) { audit(value); }",
        ),
        (
            "/ssr/src/lib/audit.js",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
export function audit(value) { createEffect(() => value); }",
        ),
        (
            "/ssr/src/components/Counter.jsx",
            "// @ts-nocheck
import { createEffect, createSignal } from 'solid-js';
import { unused } from './unused.js';
import { onlyInDeadCode } from './dead.js';
function never() { return onlyInDeadCode; }
export function Counter() { const [c, setC] = createSignal(0); createEffect(() => c()); return <b>{c()}</b>; }",
        ),
        (
            "/ssr/src/components/unused.js",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
createEffect(() => 3);
export const unused = 1;",
        ),
        (
            "/ssr/src/components/dead.js",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
createEffect(() => 3);
export const onlyInDeadCode = 1;",
        ),
    ]
}

fn ssr_disk() -> Vec<(&'static str, &'static str)> {
    vec![
        ("/ssr/package.json", SSR_PACKAGE),
        ("/ssr/index.html", SSR_HTML),
    ]
}

#[test]
fn a_vite_ssr_app_s_builds() {
    let project = load(&ssr_files(), &ssr_disk());
    // The client's: the page's script and what it keeps.
    assert_eq!(loaded(&project, "/ssr/src/entry-client.jsx"), (true, false));
    assert_eq!(
        loaded(&project, "/ssr/src/lib/client-only.js"),
        (true, false)
    );
    // Both: the app the two entries render.
    assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (true, true));
    assert_eq!(
        loaded(&project, "/ssr/src/components/Counter.jsx"),
        (true, true)
    );
    // The server's: the config's SSR entry, which renders, and what it keeps.
    assert_eq!(loaded(&project, "/ssr/src/entry-server.jsx"), (false, true));
    assert_eq!(
        loaded(&project, "/ssr/src/lib/server-only.js"),
        (false, true)
    );
    // A `"use server"` module: the client holds references; the server its body and imports.
    assert_eq!(loaded(&project, "/ssr/src/lib/actions.js"), (false, true));
    assert_eq!(loaded(&project, "/ssr/src/lib/audit.js"), (false, true));
    // An import whose binding no live code uses: dropped by TypeScript and tree-shaking.
    assert_eq!(
        loaded(&project, "/ssr/src/components/unused.js"),
        (false, false)
    );
    assert_eq!(
        loaded(&project, "/ssr/src/components/dead.js"),
        (false, false)
    );
}

#[test]
fn single_arg_effects_where_the_client_build_loads_them() {
    let project = load(&ssr_files(), &ssr_disk());
    let effect = |path| reported(&project, path, EFFECT);
    assert_eq!(
        effect("/ssr/src/lib/client-only.js"),
        vec!["createEffect(() => document.title)"]
    );
    assert_eq!(
        effect("/ssr/src/App.jsx"),
        vec!["createEffect(() => 'app')"]
    );
    assert_eq!(
        effect("/ssr/src/components/Counter.jsx"),
        vec!["createEffect(() => c())"]
    );
    // Only the server build (no throw there), or not proven loaded.
    for path in [
        "/ssr/src/entry-server.jsx",
        "/ssr/src/lib/server-only.js",
        "/ssr/src/lib/audit.js",
        "/ssr/src/components/unused.js",
        "/ssr/src/components/dead.js",
    ] {
        assert_eq!(effect(path), Vec::<String>::new(), "{path}");
    }
}

#[test]
fn module_scope_state_where_a_rendering_server_build_loads_it() {
    let project = load(&ssr_files(), &ssr_disk());
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        vec!["createSignal('')"]
    );
    // A server entry that does not render with `@solidjs/web` (Solid 1's `solid-js/web`, or
    // nothing): no server render proven, the client build still is.
    for server in [
        "// @ts-nocheck
import { renderToString } from 'solid-js/web';
import { App } from './App.jsx';
export function render() { return renderToString(() => <App />); }",
        "// @ts-nocheck
import { App } from './App.jsx';
export const app = App;",
    ] {
        let mut files = ssr_files();
        files[2] = ("/ssr/src/entry-server.jsx", server);
        let project = load(&files, &ssr_disk());
        assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (true, false));
        assert_eq!(
            reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
            Vec::<String>::new()
        );
        assert_eq!(
            reported(&project, "/ssr/src/App.jsx", EFFECT),
            vec!["createEffect(() => 'app')"]
        );
    }
    // The SSR entry in `environments.ssr` (Vite 6+): the same.
    let mut files = ssr_files();
    files[0] = (
        "/ssr/vite.config.ts",
        "export default { environments: { ssr: { build: { rollupOptions: { input: { index: './src/entry-server.jsx' } } } } } };",
    );
    let project = load(&files, &ssr_disk());
    assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (true, true));
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        vec!["createSignal('')"]
    );
}

#[test]
fn no_app_proven_no_report() {
    let files = ssr_files();
    // A `sideEffects` field, no `package.json`, no script running Vite here (its root is the
    // directory it runs in), and a config built in a function: nothing proven.
    let function_config = "export default defineConfig(({ command }) => ({ build: { ssr: 'src/entry-server.jsx' } }));";
    for (config, disk) in [
        (
            SSR_CONFIG,
            vec![
                (
                    "/ssr/package.json",
                    r#"{ "sideEffects": false, "scripts": { "dev": "vite" } }"#,
                ),
                ("/ssr/index.html", SSR_HTML),
            ],
        ),
        (SSR_CONFIG, vec![("/ssr/index.html", SSR_HTML)]),
        (
            SSR_CONFIG,
            vec![
                (
                    "/ssr/package.json",
                    r#"{ "scripts": { "dev": "node server.js" } }"#,
                ),
                ("/ssr/index.html", SSR_HTML),
            ],
        ),
        (
            SSR_CONFIG,
            vec![
                (
                    "/ssr/package.json",
                    r#"{ "scripts": { "dev": "vite --root web" } }"#,
                ),
                ("/ssr/index.html", SSR_HTML),
            ],
        ),
        (function_config, ssr_disk()),
    ] {
        let mut files = files.clone();
        files[0] = ("/ssr/vite.config.ts", config);
        let project = load(&files, &disk);
        for (path, _) in &files {
            assert_eq!(loaded(&project, path), (false, false), "{path}");
            assert_eq!(reported(&project, path, EFFECT), Vec::<String>::new());
            assert_eq!(reported(&project, path, MODULE_SCOPE), Vec::<String>::new());
        }
    }
    // A config that moves the root: neither the page nor the entry is proven.
    let mut moved = files.clone();
    moved[0] = (
        "/ssr/vite.config.ts",
        "export default { root: 'web', build: { ssr: 'src/entry-server.jsx' } };",
    );
    let project = load(&moved, &ssr_disk());
    assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (false, false));
    // Solid's resolution on the server moved: the server build is not proven.
    let mut conditions = files;
    conditions[0] = (
        "/ssr/vite.config.ts",
        "export default { build: { ssr: 'src/entry-server.jsx' }, ssr: { resolve: { conditions: ['browser'] } } };",
    );
    let project = load(&conditions, &ssr_disk());
    assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (true, false));
}

const SPA_CONFIG: &str = "import { defineConfig } from 'vite';
import solid from 'vite-plugin-solid';
export default defineConfig({ plugins: [solid()] });";
const SPA_PACKAGE: &str = r#"{ "scripts": { "dev": "vite", "build": "vite build" }, "dependencies": { "solid-js": "2.0.4" } }"#;

#[test]
fn a_vite_spa_s_index_html() {
    let files = [
        ("/spa/vite.config.js", SPA_CONFIG),
        (
            "/spa/src/index.jsx",
            "// @ts-nocheck
import { render } from '@solidjs/web';
import { App } from './App.jsx';
render(() => <App />, document.getElementById('app'));",
        ),
        (
            "/spa/src/App.jsx",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
export function App() { createEffect(() => console.log('app')); return <p>hi</p>; }",
        ),
        (
            "/spa/src/old.jsx",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
createEffect(() => 4);",
        ),
    ];
    let html = r#"<!doctype html><html><body><div id="app"></div>
<!-- <script type="module" src="/src/old.jsx"></script> -->
<script type="module" src="/src/index.jsx"></script></body></html>"#;
    let disk = [
        ("/spa/package.json", SPA_PACKAGE),
        ("/spa/index.html", html),
    ];
    let spa = load(&files, &disk);
    assert_eq!(loaded(&spa, "/spa/src/index.jsx"), (true, false));
    assert_eq!(loaded(&spa, "/spa/src/App.jsx"), (true, false));
    assert_eq!(loaded(&spa, "/spa/src/old.jsx"), (false, false));
    assert_eq!(
        reported(&spa, "/spa/src/App.jsx", EFFECT),
        vec!["createEffect(() => console.log('app'))"]
    );
    assert_eq!(
        reported(&spa, "/spa/src/old.jsx", EFFECT),
        Vec::<String>::new()
    );
    // No server render is known: the module-scope rule never asks the server build there.
    assert_eq!(
        reported(&spa, "/spa/src/App.jsx", MODULE_SCOPE),
        Vec::<String>::new()
    );
    // A config that may move the page: nothing.
    let mut moved = files;
    moved[0] = (
        "/spa/vite.config.js",
        "export default defineConfig({ root: 'web', plugins: [solid()] });",
    );
    let moved = load(&moved, &disk);
    assert_eq!(loaded(&moved, "/spa/src/App.jsx"), (false, false));
    assert_eq!(
        reported(&moved, "/spa/src/App.jsx", EFFECT),
        Vec::<String>::new()
    );
}

#[test]
fn an_unresolved_dynamic_import_adds_nothing() {
    let files = [
        ("/dyn/vite.config.js", SPA_CONFIG),
        (
            "/dyn/src/main.jsx",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
const name = location.hash.slice(1);
import(`./pages/${name}.jsx`).then((m) => m.default());
import('./pages/known.jsx');
createEffect(() => name);",
        ),
        (
            "/dyn/src/pages/about.jsx",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
export default function About() { createEffect(() => 5); }",
        ),
        (
            "/dyn/src/pages/known.jsx",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
createEffect(() => 6);",
        ),
    ];
    let disk = [
        ("/dyn/package.json", SPA_PACKAGE),
        (
            "/dyn/index.html",
            r#"<script type="module" src="/src/main.jsx"></script>"#,
        ),
    ];
    let project = load(&files, &disk);
    assert_eq!(loaded(&project, "/dyn/src/main.jsx"), (true, false));
    // A literal `import()`: the same build.
    assert_eq!(loaded(&project, "/dyn/src/pages/known.jsx"), (true, false));
    // Only a template's `import()` may load it: unknown, silent.
    assert_eq!(loaded(&project, "/dyn/src/pages/about.jsx"), (false, false));
    assert_eq!(
        reported(&project, "/dyn/src/pages/about.jsx", EFFECT),
        Vec::<String>::new()
    );
    assert_eq!(
        reported(&project, "/dyn/src/pages/known.jsx", EFFECT),
        vec!["createEffect(() => 6)"]
    );
}

#[test]
fn an_edit_far_away_moves_the_answer() {
    let files = ssr_files();
    let mut project = load(&files, &ssr_disk());
    assert_eq!(
        reported(&project, "/ssr/src/lib/server-only.js", EFFECT),
        Vec::<String>::new()
    );
    // The client entry now imports the helper too: reported, though the helper's text and its
    // own importers did not change.
    project.update(
        "/ssr/src/entry-client.jsx",
        "// @ts-nocheck
import { hydrate } from '@solidjs/web';
import { App } from './App.jsx';
import { track } from './lib/client-only.js';
import { logRequest } from './lib/server-only.js';
track(); logRequest();
hydrate(() => <App />, document.getElementById('app'));",
    );
    assert_eq!(
        reported(&project, "/ssr/src/lib/server-only.js", EFFECT),
        vec!["createEffect(() => 1)"]
    );
    // And back.
    project.update("/ssr/src/entry-client.jsx", files[1].1);
    assert_eq!(
        reported(&project, "/ssr/src/lib/server-only.js", EFFECT),
        Vec::<String>::new()
    );
}

/// n modules in a chain from the client entry and n more the app imports: the fact's walk is
/// linear in the edges (each module expanded once per build).
#[test]
fn the_walk_is_linear() {
    fn sources(n: usize) -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = ssr_files()
            .into_iter()
            .map(|(path, text)| (path.to_owned(), text.to_owned()))
            .collect();
        let mut app = String::from("// @ts-nocheck\n");
        for index in 0..n {
            files.push((
                format!("/ssr/src/lib/chain{index}.js"),
                format!(
                    "// @ts-nocheck\nimport {{ next }} from './chain{}.js';\nexport function link{index}() {{ return next; }}\nexport const next = link{index};",
                    index + 1
                ),
            ));
            files.push((
                format!("/ssr/src/pages/page{index}.jsx"),
                format!(
                    "// @ts-nocheck\nimport {{ link{index} }} from '../lib/chain{index}.js';\nexport function Page{index}() {{ link{index}(); return <p />; }}"
                ),
            ));
            app.push_str(&format!(
                "import {{ Page{index} }} from './pages/page{index}.jsx';\nPage{index}();\n"
            ));
        }
        files.push(("/ssr/src/pages.jsx".to_owned(), app));
        // The client entry loads the pages.
        files[1].1.push_str("\nimport './pages.jsx';\n");
        files
    }
    scaling::assert_linear(
        "the build fact's walk",
        50,
        |n| {
            let files = sources(n);
            let borrowed: Vec<(&str, &str)> = files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str()))
                .collect();
            load(&borrowed, &ssr_disk())
        },
        |project| {
            let entry = id(project, "/ssr/src/entry-client.jsx");
            project.compute_builds().answer(entry, Build::Client)
        },
    );
}

#[test]
fn a_custom_page_proves_nothing() {
    // A page Vite does not serve as is (a custom app type): the client build is not proven;
    // the server's still is.
    let mut files = ssr_files();
    files[0] = (
        "/ssr/vite.config.ts",
        "export default { appType: 'custom', build: { ssr: 'src/entry-server.jsx' } };",
    );
    let project = load(&files, &ssr_disk());
    assert_eq!(
        loaded(&project, "/ssr/src/lib/client-only.js"),
        (false, false)
    );
    assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (false, true));
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", EFFECT),
        Vec::<String>::new()
    );
}

#[test]
fn imports_typescript_drops_load_nothing() {
    let files = [
        ("/spa/vite.config.ts", SPA_CONFIG),
        (
            "/spa/src/index.tsx",
            "import { render } from '@solidjs/web';
import { App, type Props } from './App.tsx';
import { Shape } from './shape.ts';
import type { Other } from './other.ts';
import { Measured } from './measured.ts';
import { Hoisted } from './hoisted.ts';
const props: Props & Shape & Other = {};
type Size = typeof Measured;
let size: Size;
start();
function start() { return Hoisted; }
render(() => <App {...props} />, document.body);",
        ),
        (
            "/spa/src/App.tsx",
            "export type Props = {};
export function App(props: Props) { return <p />; }",
        ),
        (
            "/spa/src/shape.ts",
            "export interface Shape {}\nexport const unused = 1;",
        ),
        ("/spa/src/other.ts", "export type Other = {};"),
        ("/spa/src/measured.ts", "export const Measured = 1;"),
        ("/spa/src/hoisted.ts", "export const Hoisted = 1;"),
    ];
    let disk = [
        ("/spa/package.json", SPA_PACKAGE),
        (
            "/spa/index.html",
            r#"<script type="module" src="/src/index.tsx"></script>"#,
        ),
    ];
    let project = load(&files, &disk);
    assert_eq!(loaded(&project, "/spa/src/App.tsx"), (true, false));
    // A function declaration a live statement calls before it: live (hoisting).
    assert_eq!(loaded(&project, "/spa/src/hoisted.ts"), (true, false));
    // Used as a type only (a type position, `typeof` in a type), or `import type`: elided.
    for path in [
        "/spa/src/shape.ts",
        "/spa/src/other.ts",
        "/spa/src/measured.ts",
    ] {
        assert_eq!(loaded(&project, path), (false, false), "{path}");
    }
}

// ---- the review's reproducers (opus-pr139) ------------------------------------------------

/// B1 (`r1`): a dynamic `import()` the build never runs (in a callback, a handler, a branch
/// either build folds away, a function nothing calls) proves nothing; one the module's own
/// evaluation runs does.
#[test]
fn a_dynamic_import_counts_only_where_the_module_s_evaluation_runs_it() {
    let widget = "// @ts-nocheck
import { createSignal } from 'solid-js';
const [name, setName] = createSignal('');
function Greeting(props) { setName(props.who); return <p>{name()}</p>; }
export function Widget(props) { return <Greeting who={props.who} />; }";
    let probe = "// @ts-nocheck
import { createEffect } from 'solid-js';
createEffect(() => 0);";
    let mut files = ssr_files();
    files[1] = (
        "/ssr/src/entry-client.jsx",
        "// @ts-nocheck
import { hydrate, isServer } from '@solidjs/web';
import { App } from './App.jsx';
if (import.meta.env.SSR) { import('./ssr-only-a.js'); }
if (isServer) { import('./ssr-only-b.js'); }
export const loadAdmin = () => import('./admin.js');
const LazyPage = lazy(() => import('./lazy-page.js'));
import('./statement.js');
const awaited = await import('./awaited.js');
awaited.ready();
hydrate(() => <App />, document.getElementById('app'));",
    );
    files[3] = (
        "/ssr/src/App.jsx",
        "// @ts-nocheck
import { onSettled } from 'solid-js';
export function App(props) {
  onSettled(() => { import('./Widget.jsx'); });
  return <main onClick={() => import('./Widget2.jsx')}>{props.who}</main>;
}",
    );
    files.extend([
        ("/ssr/src/Widget.jsx", widget),
        ("/ssr/src/Widget2.jsx", widget),
        ("/ssr/src/ssr-only-a.js", probe),
        ("/ssr/src/ssr-only-b.js", probe),
        ("/ssr/src/admin.js", probe),
        ("/ssr/src/lazy-page.js", probe),
        ("/ssr/src/statement.js", probe),
        ("/ssr/src/awaited.js", probe),
    ]);
    let project = load(&files, &ssr_disk());
    for path in [
        "/ssr/src/Widget.jsx",
        "/ssr/src/Widget2.jsx",
        "/ssr/src/ssr-only-a.js",
        "/ssr/src/ssr-only-b.js",
        "/ssr/src/admin.js",
        "/ssr/src/lazy-page.js",
    ] {
        assert_eq!(loaded(&project, path), (false, false), "{path}");
        assert_eq!(
            reported(&project, path, EFFECT),
            Vec::<String>::new(),
            "{path}"
        );
        assert_eq!(
            reported(&project, path, MODULE_SCOPE),
            Vec::<String>::new(),
            "{path}"
        );
    }
    for path in ["/ssr/src/statement.js", "/ssr/src/awaited.js"] {
        assert_eq!(loaded(&project, path), (true, false), "{path}");
        assert_eq!(
            reported(&project, path, EFFECT),
            vec!["createEffect(() => 0)"]
        );
    }
}

/// B2 (`pd`): a file whose answer an edit elsewhere moves is in the edit's update, so a host
/// that republishes the update's files (`--watch`, the language server) shows the new answer.
#[test]
fn an_edit_s_update_holds_the_files_whose_answer_moved() {
    let files = [
        ("/pd/vite.config.js", "export default {};"),
        (
            "/pd/src/main.js",
            "// @ts-nocheck\nimport { h } from './h.js';\nh();\n",
        ),
        (
            "/pd/src/h.js",
            "// @ts-nocheck\nimport { createEffect } from 'solid-js';\nexport function h() {}\ncreateEffect(() => 0);\n",
        ),
    ];
    let disk = [
        (
            "/pd/package.json",
            r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
        ),
        (
            "/pd/index.html",
            r#"<script type="module" src="/src/main.js"></script>"#,
        ),
    ];
    let mut project = load(&files, &disk);
    let h = id(&project, "/pd/src/h.js");
    assert_eq!(
        reported(&project, "/pd/src/h.js", EFFECT),
        vec!["createEffect(() => 0)"]
    );
    // The only use goes: the import is no longer kept, `h.js` unknown.
    let update = project.update(
        "/pd/src/main.js",
        "// @ts-nocheck\nimport { h } from './h.js';\nvoid 0;\n",
    );
    assert!(update.dirty.files.contains(&h), "{:?}", update.dirty.files);
    assert_eq!(
        reported(&project, "/pd/src/h.js", EFFECT),
        Vec::<String>::new()
    );
    // And back.
    let update = project.update("/pd/src/main.js", files[1].1);
    assert!(update.dirty.files.contains(&h), "{:?}", update.dirty.files);
    assert_eq!(
        reported(&project, "/pd/src/h.js", EFFECT),
        vec!["createEffect(() => 0)"]
    );
    // An edit that moves no answer adds no reader.
    let update = project.update(
        "/pd/src/main.js",
        "// @ts-nocheck\nimport { h } from './h.js';\nh(); // still used\n",
    );
    assert!(!update.dirty.files.contains(&h), "{:?}", update.dirty.files);
}

/// B3 (`p1`): the page as Vite reads it: a project file a public file shadows is not loaded
/// (Vite serves the public one, unbundled), nor a "script" in a `<textarea>` (RCDATA) or with
/// `vite-ignore`; nor a `<template>`'s or a `<noscript>`'s script, which Vite hoists and bundles
/// and a browser never runs (review 5 of lane B, R5-B6: the client build's modules are those
/// that run there).
#[test]
fn the_page_as_vite_reads_it() {
    let probe =
        "// @ts-nocheck\nimport { createEffect } from 'solid-js';\ncreateEffect(() => 0);\n";
    let names = ["tpl", "nos", "ign", "txt", "rel", "title"];
    let mut files: Vec<(String, String)> = vec![
        (
            "/p1/vite.config.js".to_owned(),
            "export default { plugins: [] };".to_owned(),
        ),
        ("/p1/main.js".to_owned(), probe.to_owned()),
        (
            "/p1/public/main.js".to_owned(),
            "console.log('public');".to_owned(),
        ),
    ];
    files.extend(
        names
            .iter()
            .map(|name| (format!("/p1/src/{name}.js"), probe.to_owned())),
    );
    let html = r#"<!doctype html><html><head><title><script type="module" src="/src/title.js"></script></title></head><body>
<template><script type="module" src="/src/tpl.js"></script></template>
<noscript><script type="module" src="/src/nos.js"></script></noscript>
<script type="module" vite-ignore src="/src/ign.js"></script>
<textarea><script type="module" src="/src/txt.js"></script></textarea>
<script type="module" src="/main.js"></script>
<script type="module" src="src/rel.js?x=1"></script>
</body></html>"#;
    let disk = [
        ("/p1/package.json", r#"{ "scripts": { "dev": "vite" } }"#),
        ("/p1/index.html", html),
    ];
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let project = load(&borrowed, &disk);
    for (path, client) in [
        ("/p1/src/tpl.js", false),
        ("/p1/src/nos.js", false),
        ("/p1/src/rel.js", true),
        ("/p1/src/ign.js", false),
        ("/p1/src/txt.js", false),
        ("/p1/src/title.js", false),
        ("/p1/main.js", false),
    ] {
        assert_eq!(loaded(&project, path), (client, false), "{path}");
    }
}

/// B4 (`pb`): Vite reads the first of its default names; a directory with two is not read, and
/// another name (`vite.config.e2e.ts`) is one only `--config` loads.
#[test]
fn the_config_vite_reads() {
    let disk = [
        ("/pb/package.json", r#"{ "scripts": { "dev": "vite" } }"#),
        (
            "/pb/index.html",
            r#"<script type="module" src="/src/main.js"></script>"#,
        ),
    ];
    let main = (
        "/pb/src/main.js",
        "// @ts-nocheck\nimport { createEffect } from 'solid-js';\ncreateEffect(() => 0);\n",
    );
    let two = [
        (
            "/pb/vite.config.js",
            "export default () => ({ root: 'web' });",
        ),
        ("/pb/vite.config.ts", "export default {};"),
        main,
    ];
    let project = load(&two, &disk);
    assert_eq!(loaded(&project, "/pb/src/main.js"), (false, false));
    let other = [("/pb/vite.config.e2e.ts", "export default {};"), main];
    let project = load(&other, &disk);
    assert_eq!(loaded(&project, "/pb/src/main.js"), (false, false));
    let one = [("/pb/vite.config.ts", "export default {};"), main];
    let project = load(&one, &disk);
    assert_eq!(loaded(&project, "/pb/src/main.js"), (true, false));
    // `pc`: a top-level alias of `solid-js` (a shim): neither build is Solid's.
    let alias = [
        (
            "/pb/vite.config.ts",
            "export default { resolve: { alias: { 'solid-js': '/src/shim.js' } } };",
        ),
        main,
    ];
    let project = load(&alias, &disk);
    assert_eq!(loaded(&project, "/pb/src/main.js"), (false, false));
    assert_eq!(
        reported(&project, "/pb/src/main.js", EFFECT),
        Vec::<String>::new()
    );
}

/// Follow-up `ps`: a server entry that calls the renderer only in a function nothing calls
/// proves no server render.
#[test]
fn a_renderer_called_nowhere_renders_nothing() {
    let mut files = ssr_files();
    files[2] = (
        "/ssr/src/entry-server.jsx",
        "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import { App } from './App.jsx';
function unused() { return renderToString(() => <App />); }
export const page = App;",
    );
    let project = load(&files, &ssr_disk());
    assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (true, false));
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        Vec::<String>::new()
    );
}

// ---- the fix round's review (opus-pr139-fix) ----------------------------------------------

/// C1 (`r-start`): Solid's plugin in start mode replaces `index.html` with its own client entry;
/// any option not known to leave the page (or written as other than plain data) proves nothing.
#[test]
fn solid_s_plugin_only_with_options_that_leave_the_page() {
    let legacy = "// @ts-nocheck\nimport { createEffect } from 'solid-js';\nexport const legacy = 1;\ncreateEffect(() => 0);\n";
    let disk = [
        (
            "/st/package.json",
            r#"{ "type": "module", "scripts": { "dev": "vite", "build": "vite build" } }"#,
        ),
        (
            "/st/index.html",
            r#"<div id="app"></div><script type="module" src="/src/legacy.js"></script>"#,
        ),
    ];
    let config = |plugin: &str| {
        format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from 'vite-plugin-solid';\nimport tailwind from '@tailwindcss/vite';\nconst options = {{}};\nexport default defineConfig({{ plugins: [{plugin}] }});\n"
        )
    };
    for (plugin, proven) in [
        ("solid()", true),
        (
            "solid({ ssr: true, dev: false, include: ['src/**'], solid: { hydratable: true } })",
            true,
        ),
        ("solid({ start: true })", false),
        ("solid({ start: false })", false),
        ("solid({ start: { ssr: false } })", false),
        ("solid({ serverFunctions: true })", false),
        ("solid(options)", false),
        ("solid({ ...options })", false),
        ("solid({ ssr: options.ssr })", false),
        ("solid({}, {})", false),
        ("tailwind()", true),
        ("tailwind({ optimize: true })", false),
    ] {
        let text = config(plugin);
        let files = [
            ("/st/vite.config.js", text.as_str()),
            (
                "/st/src/App.jsx",
                "export default function App() { return <main>hi</main>; }\n",
            ),
            ("/st/src/legacy.js", legacy),
        ];
        let project = load(&files, &disk);
        assert_eq!(
            loaded(&project, "/st/src/legacy.js"),
            (proven, false),
            "{plugin}"
        );
        let reports = reported(&project, "/st/src/legacy.js", EFFECT);
        assert_eq!(reports.len(), usize::from(proven), "{plugin}: {reports:?}");
    }
}

/// C2 (`r-ssr`): a command-line `--ssr` replaces the config's `build.ssr`: its entry proves
/// nothing.
#[test]
fn a_command_line_ssr_entry_replaces_the_config_s() {
    let mut disk = ssr_disk();
    disk[0] = (
        "/ssr/package.json",
        r#"{ "type": "module", "scripts": { "build": "vite build --ssr src/other.js" } }"#,
    );
    let project = load(&ssr_files(), &disk);
    assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (true, false));
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        Vec::<String>::new()
    );
}

/// C3 (`r-watch`): an `index.html` edited on disk, or a public file created that shadows a page's
/// script, moves the answers: `Project::disk_changed` computes the fact again, settles its
/// readers again and puts those whose results moved in the update. A change elsewhere does not.
#[test]
fn a_page_or_public_file_change_moves_the_answers() {
    use std::sync::{Arc, Mutex};
    /// The `Disk` resolver over a map the test edits.
    struct Live(Arc<Mutex<BTreeMap<String, String>>>);
    impl solid_project::Resolver for Live {
        fn resolve(
            &self,
            importer: &str,
            specifier: &str,
            files: &solid_project::Lookup<'_>,
        ) -> solid_project::Resolution {
            RelativeResolver::default().resolve(importer, specifier, files)
        }
        fn js_programs(&self, _: &str) -> solid_project::JsPrograms {
            solid_project::JsPrograms::Unchecked
        }
        fn exists_beyond_project(&self, path: &str) -> bool {
            self.0.lock().unwrap().contains_key(path)
        }
        fn read_beyond_project(&self, path: &str) -> Option<String> {
            self.0.lock().unwrap().get(path).cloned()
        }
        fn vite_runs(&self, _: &str) -> solid_project::ViteRuns {
            solid_project::ViteRuns::Here { ssr: false }
        }
    }
    let probe =
        "// @ts-nocheck\nimport { createEffect } from 'solid-js';\ncreateEffect(() => 0);\n";
    let disk = Arc::new(Mutex::new(BTreeMap::from([
        (
            "/w/package.json".to_owned(),
            r#"{ "scripts": { "dev": "vite" } }"#.to_owned(),
        ),
        (
            "/w/index.html".to_owned(),
            r#"<script type="module" src="/src/main.js"></script>"#.to_owned(),
        ),
    ])));
    let mut project = Project::with_checks(Live(Arc::clone(&disk)), Checks::default());
    project.update_many([
        ("/w/vite.config.js", "export default {};\n"),
        ("/w/src/main.js", probe),
        ("/w/src/other.js", probe),
    ]);
    let (main, other) = (
        project.graph().file("/w/src/main.js").unwrap(),
        project.graph().file("/w/src/other.js").unwrap(),
    );
    let effects = |project: &Project<Live>, file| {
        project
            .diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code == EFFECT)
            .count()
    };
    assert_eq!((effects(&project, main), effects(&project, other)), (1, 0));
    // An unrelated file: nothing moves, nothing is in the update.
    let update = project.disk_changed(&["/w/README.md"]);
    assert!(update.dirty.files.is_empty(), "{:?}", update.dirty.files);
    // The page now loads `other.js`.
    disk.lock().unwrap().insert(
        "/w/index.html".to_owned(),
        r#"<script type="module" src="/src/other.js"></script>"#.to_owned(),
    );
    let update = project.disk_changed(&["/w/index.html"]);
    assert_eq!((effects(&project, main), effects(&project, other)), (0, 1));
    assert!(update.dirty.files.contains(&main) && update.dirty.files.contains(&other));
    // A public file now shadows `/src/other.js`: Vite serves it, unbundled.
    disk.lock().unwrap().insert(
        "/w/public/src/other.js".to_owned(),
        "console.log(1);".to_owned(),
    );
    let update = project.disk_changed(&["/w/public/src/other.js"]);
    assert_eq!(effects(&project, other), 0);
    assert!(
        update.dirty.files.contains(&other),
        "{:?}",
        update.dirty.files
    );
}

// ---- #147: rendered per request, not only loaded --------------------------------------------

/// The module-scope reports of `path`, with the SSR entry `server` and `extra` files.
fn module_scope_with(
    server: &'static str,
    extra: &[(&'static str, &'static str)],
) -> Project<Disk> {
    let mut files = ssr_files();
    files[2] = ("/ssr/src/entry-server.jsx", server);
    files.extend(extra.iter().copied());
    load(&files, &ssr_disk())
}

/// Audit 3, g3 FP-1: the server build loads `App.jsx` for a constant only; it never renders
/// `App`, so nothing it writes is shared between requests. Loaded is not rendered.
#[test]
fn a_module_the_server_loads_for_a_constant_is_not_rendered() {
    let project = module_scope_with(
        "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import { TITLE } from './App.jsx';
export function render(url) { return renderToString(() => <title>{TITLE}</title>); }",
        &[],
    );
    let mut files = ssr_files();
    files[3] = (
        "/ssr/src/App.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
export const TITLE = 'My app';
const [user, setUser] = createSignal(null);
function Profile(props) { setUser(props.user); return <p>{user()?.name}</p>; }
export default function App(props) { return <main><Profile user={props.user} /></main>; }",
    );
    files[2] = (
        "/ssr/src/entry-server.jsx",
        "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import { TITLE } from './App.jsx';
export function render(url) { return renderToString(() => <title>{TITLE}</title>); }",
    );
    let fp1 = load(&files, &ssr_disk());
    assert_eq!(loaded(&fp1, "/ssr/src/App.jsx"), (true, true));
    assert_eq!(
        reported(&fp1, "/ssr/src/App.jsx", MODULE_SCOPE),
        Vec::<String>::new()
    );
    // The fixture's app, loaded for a name the entry never renders.
    assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (true, true));
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        Vec::<String>::new()
    );
}

/// Audit 3, g3 FP-2: a render where the entry's evaluation runs it renders once per process,
/// not per request. The module is still loaded by the server build.
#[test]
fn a_top_level_render_is_not_per_request() {
    for server in [
        "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import { App } from './App.jsx';
export const html = renderToString(() => <App who=\"/\" />);",
        "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import { App } from './App.jsx';
for (const who of ['/a', '/b']) renderToString(() => <App who={who} />);",
    ] {
        let project = module_scope_with(server, &[]);
        assert_eq!(loaded(&project, "/ssr/src/App.jsx"), (true, true));
        assert_eq!(
            reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
            Vec::<String>::new(),
            "{server}"
        );
    }
}

/// Rendered through component tags only where a run evaluates them: the render callback's
/// root, a native element's children, an exported function rendering the next one in turn;
/// not a branch, a component's children, another export of the same module, a local that
/// shadows the import, a binding something assigns.
#[test]
fn rendered_through_the_tags_a_run_evaluates() {
    let entry = |body: &str| -> &'static str {
        Box::leak(
            format!(
                "// @ts-nocheck
import {{ renderToString, renderToStream }} from '@solidjs/web';
import {{ App }} from './App.jsx';
import Layout from './Layout.jsx';
{body}"
            )
            .into_boxed_str(),
        )
    };
    let layout = (
        "/ssr/src/Layout.jsx",
        "// @ts-nocheck
export default function Layout(props) { return <div>{props.children}</div>; }",
    );
    let reports = |server: &'static str, extra: &[(&'static str, &'static str)]| {
        let mut all = vec![layout];
        all.extend(extra.iter().copied());
        let project = module_scope_with(server, &all);
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE)
    };
    let leak = vec!["createSignal('')".to_owned()];
    for body in [
        "export function render(url) { return renderToString(() => <App who={url} />); }",
        "export function render(url) { return renderToString(() => <html><body><App who={url} /></body></html>); }",
        "export function render(url) { return renderToString(() => <><div>{<App who={url} />}</div></>); }",
        "export const render = (url) => renderToStream(() => { const who = url; return <App who={who} />; });",
        "export default function (url) { return renderToString(function () { return (<main><App who={url} /></main>); }); }",
    ] {
        assert_eq!(reports(entry(body), &[]), leak, "{body}");
    }
    for body in [
        // A branch, a component's children, a callback the call does not run in place.
        "export function render(url) { return renderToString(() => <main>{url && <App who={url} />}</main>); }",
        "export function render(url) { return renderToString(() => <Layout><App who={url} /></Layout>); }",
        "export function render(url) { const page = () => <App who={url} />; return renderToString(page); }",
        // A return before the tree.
        "export function render(url) { return renderToString(() => { if (!url) return null; return <App who={url} />; }); }",
        // A local that shadows the import.
        "export function render(App) { return renderToString(() => <App />); }",
        // An export something reassigns, a render nothing exports, an async callback.
        "export function render(url) { return renderToString(() => <App who={url} />); }\nrender = () => '';",
        "function render(url) { return renderToString(() => <App who={url} />); }",
        // An export list: not an entry the build fact reads (#139).
        "function render(url) { return renderToString(() => <App who={url} />); }\nexport { render as handler };",
        "export function render(url) { return renderToString(async () => <App who={url} />); }",
    ] {
        assert_eq!(reports(entry(body), &[]), Vec::<String>::new(), "{body}");
    }
    // Through another exported component: the entry renders `Shell`, which renders `App`.
    let shell = |text: &'static str| ("/ssr/src/Shell.jsx", text);
    let server = "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import Shell from './Shell.jsx';
export function render(url) { return renderToString(() => <Shell who={url} />); }";
    assert_eq!(
        reports(
            server,
            &[shell(
                "// @ts-nocheck
import { App } from './App.jsx';
const Shell = (props) => <main><App who={props.who} /></main>;
export default Shell;"
            )]
        ),
        leak
    );
    for text in [
        // Rendered as another component's children, or only in a branch.
        "// @ts-nocheck
import { App } from './App.jsx';
import Layout from './Layout.jsx';
export default function Shell(props) { return <Layout><App who={props.who} /></Layout>; }",
        "// @ts-nocheck
import { App } from './App.jsx';
export default function Shell(props) { return <main>{props.who ? <App who={props.who} /> : null}</main>; }",
        // `Shell` is not the default export the entry renders.
        "// @ts-nocheck
import { App } from './App.jsx';
export function Shell(props) { return <App who={props.who} />; }
export default function Other() { return <p />; }",
        // A re-export is not followed.
        "// @ts-nocheck
export { default } from './Inner.jsx';",
    ] {
        assert_eq!(
            reports(
                server,
                &[
                    shell(text),
                    (
                        "/ssr/src/Inner.jsx",
                        "// @ts-nocheck
import { App } from './App.jsx';
export default function Inner(props) { return <App who={props.who} />; }"
                    )
                ]
            ),
            Vec::<String>::new(),
            "{text}"
        );
    }
}

/// The holder must be the export rendered: `App.jsx` exports two components, the entry renders
/// the one that does not render the writer.
#[test]
fn another_export_of_the_module_is_not_rendered() {
    let mut files = ssr_files();
    files[3] = (
        "/ssr/src/App.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
const [name, setName] = createSignal('');
function Greeting(props) { setName(props.who); return <p>{name()}</p>; }
export function Header() { return <header />; }
export function App(props) { return <main><Greeting who={props.who} /></main>; }",
    );
    files[2] = (
        "/ssr/src/entry-server.jsx",
        "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import { Header, App } from './App.jsx';
export function render(url) { return renderToString(() => <Header />); }
export const app = App;",
    );
    let project = load(&files, &ssr_disk());
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        Vec::<String>::new()
    );
}

/// An edit that stops rendering the holder moves the answer in the holder's module.
#[test]
fn an_edit_to_the_render_path_moves_the_answer() {
    let shell_renders = "// @ts-nocheck
import { App } from './App.jsx';
export default function Shell(props) { return <main><App who={props.who} /></main>; }";
    let shell_does_not = "// @ts-nocheck
import { App } from './App.jsx';
export default function Shell(props) { return <main>{App.name}</main>; }";
    let mut project = module_scope_with(
        "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import Shell from './Shell.jsx';
export function render(url) { return renderToString(() => <Shell who={url} />); }",
        &[("/ssr/src/Shell.jsx", shell_renders)],
    );
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        vec!["createSignal('')"]
    );
    project.update("/ssr/src/Shell.jsx", shell_does_not);
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        Vec::<String>::new()
    );
    project.update("/ssr/src/Shell.jsx", shell_renders);
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        vec!["createSignal('')"]
    );
}

/// The per-request walk: a chain of n exported components from the entry's render, each
/// rendering the next, and one rendering n imported components side by side. Each module is
/// read once and each export expanded once; each file's specifiers mapped in one pass.
#[test]
fn the_rendered_walk_is_linear() {
    fn sources(n: usize) -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = ssr_files()
            .into_iter()
            .map(|(path, text)| (path.to_owned(), text.to_owned()))
            .collect();
        files[2].1 = "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import Link0 from './chain/link0.jsx';
import Wide from './Wide.jsx';
export function render(url) { return renderToString(() => <main><Link0 who={url} /><Wide /></main>); }"
            .to_owned();
        let mut wide = String::from("// @ts-nocheck\n");
        let mut tags = String::new();
        for index in 0..n {
            files.push((
                format!("/ssr/src/chain/link{index}.jsx"),
                if index + 1 < n {
                    format!(
                        "// @ts-nocheck\nimport Next from './link{}.jsx';\nexport default function Link{index}(props) {{ return <div><Next who={{props.who}} /></div>; }}",
                        index + 1
                    )
                } else {
                    "// @ts-nocheck\nimport { App } from '../App.jsx';\nexport default function Last(props) { return <App who={props.who} />; }".to_owned()
                },
            ));
            files.push((
                format!("/ssr/src/wide/w{index}.jsx"),
                format!("// @ts-nocheck\nexport function W{index}() {{ return <p />; }}"),
            ));
            wide.push_str(&format!(
                "import {{ W{index} }} from './wide/w{index}.jsx';\n"
            ));
            tags.push_str(&format!("<W{index} />"));
        }
        wide.push_str(&format!(
            "export default function Wide() {{ return <section>{tags}</section>; }}\n"
        ));
        files.push(("/ssr/src/Wide.jsx".to_owned(), wide));
        files
    }
    scaling::assert_linear(
        "the per-request walk",
        50,
        |n| {
            let files = sources(n);
            let borrowed: Vec<(&str, &str)> = files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str()))
                .collect();
            load(&borrowed, &ssr_disk())
        },
        |project| {
            let app = id(project, "/ssr/src/App.jsx");
            let builds = project.compute_builds();
            // `App` is the chain's end: rendered per request.
            assert_eq!(
                reported(project, "/ssr/src/App.jsx", MODULE_SCOPE),
                vec!["createSignal('')"]
            );
            builds.answer(app, Build::Server)
        },
    );
}

// ---- the review of #150 (opus-pr150) -------------------------------------------------------

/// The app module's reports under the SSR entry `server` (the fixture's `App`).
fn app_reports(server: &'static str) -> Vec<String> {
    let project = module_scope_with(server, &[]);
    reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE)
}

fn entry(body: &str) -> &'static str {
    Box::leak(
        format!(
            "// @ts-nocheck
import {{ renderToString, isServer }} from '@solidjs/web';
import {{ App }} from './App.jsx';
{body}"
        )
        .into_boxed_str(),
    )
}

/// B1: a void element's children are never rendered (Solid's server output drops them, with
/// or without a spread), in place, in a container, or one module down.
#[test]
fn a_void_element_s_children_are_not_rendered() {
    for body in [
        "export function render(url) { return renderToString(() => <html><body><input><App who={url} /></input></body></html>); }",
        "export function render(url) { return renderToString(() => <div><br>{<App who={url} />}</br></div>); }",
        "export function render(url) { const p = {}; return renderToString(() => <img {...p}><App who={url} /></img>); }",
    ] {
        assert_eq!(app_reports(entry(body)), Vec::<String>::new(), "{body}");
    }
    let shell = "// @ts-nocheck
import { App } from './App.jsx';
export default function Shell(props) { return <div><br>{<App who={props.who} />}</br></div>; }";
    let project = module_scope_with(
        "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import Shell from './Shell.jsx';
export function render(url) { return renderToString(() => <Shell who={url} />); }",
        &[("/ssr/src/Shell.jsx", shell)],
    );
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        Vec::<String>::new()
    );
}

/// B2: a render call only counts where a run of the handler reaches it: not after a `return`
/// or `throw`, not under a test that folds to false, not under an environment guard
/// (`typeof window`, `isServer`, `import.meta`); a branch some requests take does.
#[test]
fn only_render_calls_a_run_reaches() {
    for body in [
        "export function render(url) {\n  return renderToString(() => <title>hi</title>);\n  renderToString(() => <App who={url} />);\n}",
        "export function render(url) {\n  if (false) return renderToString(() => <App who={url} />);\n  return renderToString(() => <title>hi</title>);\n}",
        "export function render(url) {\n  if (!1) { renderToString(() => <App who={url} />); }\n  return renderToString(() => <title>hi</title>);\n}",
        "export function render(url) {\n  if (typeof window !== 'undefined') return renderToString(() => <App who={url} />);\n  return renderToString(() => <title>hi</title>);\n}",
        "export function render(url) {\n  if (!isServer) return renderToString(() => <App who={url} />);\n  return renderToString(() => <title>hi</title>);\n}",
        "export function render(url) {\n  if (import.meta.env.DEV) return renderToString(() => <App who={url} />);\n  return renderToString(() => <title>hi</title>);\n}",
        "export function render(url) { return false && renderToString(() => <App who={url} />); }",
        "export function render(url) { return typeof document === 'object' ? renderToString(() => <App who={url} />) : ''; }",
        "export function render(url) {\n  throw new Error(url);\n  return renderToString(() => <App who={url} />);\n}",
        // After a branch that may return (the walk stops there), after a loop (not read).
        "export function render(url) {\n  if (url) { return ''; }\n  return renderToString(() => <App who={url} />);\n}",
        "export function render(url) {\n  for (const x of url) { return x; }\n  return renderToString(() => <App who={url} />);\n}",
    ] {
        assert_eq!(app_reports(entry(body)), Vec::<String>::new(), "{body}");
    }
    let leak = vec!["createSignal('')".to_owned()];
    for body in [
        "export function render(url) {\n  if (url === '/profile') return renderToString(() => <App who={url} />);\n  return renderToString(() => <title>hi</title>);\n}",
        "export function render(url) {\n  if (true) { return renderToString(() => <App who={url} />); }\n}",
        "export async function render(url) {\n  const data = await Promise.resolve(url);\n  try { return renderToString(() => <App who={data} />); } catch (error) { return ''; }\n}",
        "export function render(url) { return url ? renderToString(() => <App who={url} />) : ''; }",
    ] {
        assert_eq!(app_reports(entry(body)), leak, "{body}");
    }
}

/// Should-fix 1: which export the server calls is not read; only the one rendering export,
/// named `render` or the default export, counts, and none where the entry also renders at its
/// top level (a script or a prerender) or exports another function that renders.
#[test]
fn only_the_entry_s_one_rendering_handler_counts() {
    for body in [
        // A dead export renders `App`; the handler renders `<title>`.
        "export function render(url) { return renderToString(() => <title>hi</title>); }\nexport function legacyRender(url) { return renderToString(() => <App who={url} />); }",
        "export const html = renderToString(() => <title>hi</title>);\nexport function render(url) { return renderToString(() => <App who={url} />); }",
        "function dead(url) { return renderToString(() => <App who={url} />); }\nexport function render(url) { return renderToString(() => <title>hi</title>); }\nexport { dead as __unused };",
        // The one rendering export, under another name.
        "export function handler(url) { return renderToString(() => <App who={url} />); }",
    ] {
        assert_eq!(app_reports(entry(body)), Vec::<String>::new(), "{body}");
    }
    // A function that renders nothing beside the handler: the handler counts.
    assert_eq!(
        app_reports(entry(
            "export function helper() { return 1; }\nexport function render(url) { return renderToString(() => <App who={url} />); }\nexport { render as alias };"
        )),
        vec!["createSignal('')".to_owned()]
    );
}

/// B3: one function exported under n names is walked once, in the entry and in a component
/// module.
#[test]
fn export_aliases_are_linear() {
    fn sources(n: usize) -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = ssr_files()
            .into_iter()
            .map(|(path, text)| (path.to_owned(), text.to_owned()))
            .collect();
        let mut statements = String::new();
        let mut aliases = String::new();
        let mut shell_aliases = String::new();
        for index in 0..n {
            statements.push_str(&format!("x{index}(); "));
            aliases.push_str(&format!("render as r{index}, "));
            shell_aliases.push_str(&format!("Shell as s{index}, "));
        }
        files[2].1 = format!(
            "// @ts-nocheck
import {{ renderToString }} from '@solidjs/web';
import Shell from './Shell.jsx';
export function render(url) {{ {statements}return renderToString(() => <Shell who={{url}} />); }}
export {{ {aliases}render as default }};"
        );
        let mut tags = String::new();
        for _ in 0..n {
            tags.push_str("<i />");
        }
        files.push((
            "/ssr/src/Shell.jsx".to_owned(),
            format!(
                "// @ts-nocheck
import {{ App }} from './App.jsx';
function Shell(props) {{ return <main>{tags}<App who={{props.who}} /></main>; }}
export {{ {shell_aliases}Shell as default }};"
            ),
        ));
        files
    }
    scaling::assert_linear(
        "the per-request walk over export aliases",
        50,
        |n| {
            let files = sources(n);
            let borrowed: Vec<(&str, &str)> = files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str()))
                .collect();
            load(&borrowed, &ssr_disk())
        },
        |project| {
            let app = id(project, "/ssr/src/App.jsx");
            let builds = project.compute_builds();
            assert_eq!(
                reported(project, "/ssr/src/App.jsx", MODULE_SCOPE),
                vec!["createSignal('')"]
            );
            builds.answer(app, Build::Server)
        },
    );
}

/// B4: the output mode a Vite config declares to Solid's plugin (`solid({ solid: { generate }
/// })`): anything but `"dom"` or `"ssr"` reads as universal (which only silences); a config not
/// read declares nothing.
#[test]
fn the_output_mode_a_vite_config_declares() {
    let declares =
        |text: &str| solid_project::builds::declares_universal("/app/vite.config.ts", text);
    for text in [
        "import { defineConfig } from 'vite';\nimport solid from 'vite-plugin-solid';\nexport default defineConfig({ plugins: [solid({ solid: { generate: 'universal', moduleName: './renderer' } })] });",
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ solid: { generate: 'dynamic' } })] };",
        "import solid from 'vite-plugin-solid';\nimport other from 'other';\nconst mode = 'universal';\nexport default { plugins: [other(), solid({ solid: { generate: mode } })] };",
    ] {
        assert!(declares(text), "{text}");
    }
    for text in [
        "import solid from 'vite-plugin-solid';\nexport default { plugins: [solid({ solid: { generate: 'dom' } })] };",
        "import solid from 'vite-plugin-solid';\nexport default { plugins: [solid({ ssr: true })] };",
        "import solid from 'vite-plugin-solid';\nexport default { plugins: [solid()] };",
        "import other from 'other';\nexport default { plugins: [other({ solid: { generate: 'universal' } })] };",
        "export default ({ mode }) => ({});",
    ] {
        assert!(!declares(text), "{text}");
    }
}

/// Should-fix 3: the per-request walk keeps what it read of each module across computations
/// of the fact, by text: computing it again after an edit elsewhere parses nothing on the
/// render chain again (only the edited module, when it is on it).
#[test]
fn the_render_chain_is_read_once_per_text() {
    let mut files: Vec<(String, String)> = ssr_files()
        .into_iter()
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .collect();
    files[2].1 = "// @ts-nocheck
import { renderToString } from '@solidjs/web';
import Link0 from './chain/link0.jsx';
export function render(url) { return renderToString(() => <Link0 who={url} />); }"
        .to_owned();
    let n = 200;
    for index in 0..n {
        files.push((
            format!("/ssr/src/chain/link{index}.jsx"),
            if index + 1 < n {
                format!(
                    "// @ts-nocheck\nimport Next from './link{}.jsx';\nexport default function Link{index}(props) {{ return <div><Next who={{props.who}} /></div>; }}",
                    index + 1
                )
            } else {
                "// @ts-nocheck\nimport { App } from '../App.jsx';\nexport default function Last(props) { return <App who={props.who} />; }".to_owned()
            },
        ));
    }
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let mut project = load(&borrowed, &ssr_disk());
    // Reading the chain again costs at least its text (`rendered::rendered` meters its parse).
    let chain: u64 = files
        .iter()
        .filter(|(path, _)| path.contains("/chain/"))
        .map(|(_, text)| text.len() as u64)
        .sum();
    // An edit far from the chain (whose update settles the fact's readers again): the fact is
    // computed again, the chain not read again.
    let (far, _) = solid_kernel::work::counted(|| {
        project.update(
            "/ssr/src/lib/server-only.js",
            "// @ts-nocheck\nexport function logRequest() {}\n",
        )
    });
    assert!(
        far < chain,
        "an edit far away {far}, the chain's text {chain}"
    );
    assert_eq!(
        reported(&project, "/ssr/src/App.jsx", MODULE_SCOPE),
        vec!["createSignal('')"]
    );
}

/// H1: what a Vite config proves of Solid's compiles (`builds::compile`), read only from
/// literals: the options Solid's plugin passes its compiler in each build (held to
/// `@solidjs/vite-plugin` 3.0.1 at runtime by `solid_equiv`'s `host_attestation`), and nothing
/// from a config any part of which is not read, or which names an option not read.
#[test]
fn what_a_vite_config_proves_of_solid_s_compiles() {
    use solid_project::builds::compile::compile;
    use solid_semantic::host::{Known, OutputMode};
    let read = |text: &str| compile("/app/vite.config.ts", text);
    let plugin = |options: &str| {
        format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from '@solidjs/vite-plugin';\nimport tailwind from '@tailwindcss/vite';\nexport default defineConfig({{ plugins: [tailwind(), solid({options})] }});"
        )
    };
    let runner = |compile: &solid_project::builds::compile::Compile| {
        compile
            .runner
            .as_ref()
            .expect("a runner")
            .hydratable
            .clone()
    };
    // The plugin's posture.
    let none = read(&plugin("")).unwrap();
    assert_eq!(none.render.generate, Known::Known(OutputMode::Web));
    assert_eq!(none.render.hydratable, Known::Known(false));
    assert_eq!(none.render.server_render, Known::Unknown);
    // The compiler's default (`effectWrapper: "effect"`), which the plugin leaves in place.
    assert_eq!(none.render.effect_wrapper, Known::Known(true));
    assert_eq!(runner(&none), Known::Unknown);
    assert!(!none.server_functions);
    let ssr = read(&plugin("{ ssr: true }")).unwrap();
    assert_eq!(ssr.render.hydratable, Known::Known(true));
    assert_eq!(ssr.render.server_render, Known::Known(true));
    assert_eq!(runner(&ssr), Known::Unknown);
    let start = read(&plugin("{ start: { ssr: false } }")).unwrap();
    assert_eq!(start.render.hydratable, Known::Known(false));
    assert_eq!(start.render.server_render, Known::Known(true));
    // The compiler's options over it.
    let written = read(&plugin(
        "{ ssr: true, solid: { hydratable: false, effectWrapper: false, generate: 'dom' } }",
    ))
    .unwrap();
    assert_eq!(written.render.hydratable, Known::Known(false));
    assert_eq!(runner(&written), Known::Known(false));
    assert_eq!(written.render.effect_wrapper, Known::Known(false));
    assert_eq!(written.render.generate, Known::Known(OutputMode::Dom));
    // `effectWrapper`: absent beside other compiler options, the default; anything but a
    // boolean literal unknown (`null` turns the wrapper off, a string names another one).
    for (wrapper, known) in [
        ("", Known::Known(true)),
        ("effectWrapper: true", Known::Known(true)),
        ("effectWrapper: null", Known::Unknown),
        ("effectWrapper: 'effect'", Known::Unknown),
        ("effectWrapper: options.effectWrapper", Known::Unknown),
        ("effectWrapper: env.WRAP === 'yes'", Known::Unknown),
    ] {
        assert_eq!(
            read(&plugin(&format!(
                "{{ solid: {{ generate: 'dom', {wrapper} }} }}"
            )))
            .unwrap()
            .render
            .effect_wrapper,
            known,
            "{wrapper}"
        );
    }
    // `staticMarker` and `builtIns` (M13): the `solid` object's literals, over the compiler's
    // defaults (the plugin passes none of its own); anything else unknown, and no default fills
    // that in.
    assert_eq!(
        none.render.static_marker,
        Known::Known(solid_compile::DEFAULT_STATIC_MARKER.to_owned())
    );
    assert_eq!(
        none.render.built_ins,
        Known::Known(solid_compile::default_built_ins())
    );
    for (marker, known) in [
        ("staticMarker: '@once'", Known::Known("@once".to_owned())),
        ("staticMarker: \"once\"", Known::Known("once".to_owned())),
        ("staticMarker: `@once`", Known::Known("@once".to_owned())),
        (
            "staticMarker: ' @once '",
            Known::Known(" @once ".to_owned()),
        ),
        ("staticMarker: ''", Known::Unknown),
        ("staticMarker: `@${tag}`", Known::Unknown),
        ("staticMarker: '@' + 'once'", Known::Unknown),
        ("staticMarker: marker", Known::Unknown),
        ("staticMarker: null", Known::Unknown),
        ("staticMarker: ('@once')", Known::Known("@once".to_owned())),
        ("staticMarker: '@once' as const", Known::Unknown),
        (
            "staticMarker: env.DEV ? '@once' : '@static'",
            Known::Unknown,
        ),
        // The last of a repeated key is the one the plugin reads.
        (
            "staticMarker: '@a', staticMarker: '@b'",
            Known::Known("@b".to_owned()),
        ),
    ] {
        let found = read(&plugin(&format!("{{ solid: {{ {marker} }} }}"))).unwrap();
        assert_eq!(found.render.static_marker, known, "{marker}");
        // The runner's compile spreads the same object.
        assert_eq!(
            found.runner.as_ref().unwrap().static_marker,
            known,
            "{marker}"
        );
        // The other options keep their defaults.
        assert_eq!(found.render.effect_wrapper, Known::Known(true), "{marker}");
    }
    let names =
        |names: &[&str]| Known::Known(names.iter().map(|name| (*name).to_owned()).collect());
    for (built_ins, known) in [
        ("builtIns: ['For']", names(&["For"])),
        ("builtIns: []", names(&[])),
        ("builtIns: ['Show', `For`]", names(&["Show", "For"])),
        ("builtIns: [...defaults, 'Mine']", Known::Unknown),
        ("builtIns: ['For', , 'Show']", Known::Unknown),
        ("builtIns: ['For', name]", Known::Unknown),
        ("builtIns: names", Known::Unknown),
        ("builtIns: 'For'", Known::Unknown),
    ] {
        let found = read(&plugin(&format!("{{ solid: {{ {built_ins} }} }}"))).unwrap();
        assert_eq!(found.render.built_ins, known, "{built_ins}");
        assert_eq!(
            found.render.static_marker,
            Known::Known(solid_compile::DEFAULT_STATIC_MARKER.to_owned()),
            "{built_ins}"
        );
    }
    for (generate, mode) in [
        ("'universal'", Known::Known(OutputMode::Universal)),
        ("'ssr'", Known::Known(OutputMode::Ssr)),
        ("'other'", Known::Unknown),
        ("mode", Known::Unknown),
    ] {
        assert_eq!(
            read(&plugin(&format!("{{ solid: {{ generate: {generate} }} }}")))
                .unwrap()
                .render
                .generate,
            mode,
            "{generate}"
        );
    }
    // A value not written as a literal: that option unknown. `start` only says whether the
    // server renders (`hydratable` follows `ssr` either way).
    for start in ["{ start: options }", "{ start: { __proto__: x } }"] {
        let found = read(&plugin(start)).unwrap();
        assert_eq!(found.render.server_render, Known::Unknown, "{start}");
        assert_eq!(found.render.hydratable, Known::Known(false), "{start}");
    }
    let computed = read(&plugin("{ ssr: process.env.SSR === '1' }")).unwrap();
    assert_eq!(computed.render.hydratable, Known::Unknown);
    assert_eq!(computed.render.server_render, Known::Unknown);
    assert_eq!(computed.render.generate, Known::Known(OutputMode::Web));
    assert_eq!(
        read(&plugin("{ solid: { hydratable: flag } }"))
            .unwrap()
            .render
            .hydratable,
        Known::Unknown
    );
    // The server-function pass, with its default filter and directive.
    for options in [
        "{ serverFunctions: true }",
        "{ serverFunctions: {} }",
        "{ serverFunctions: { directive: 'use server' } }",
    ] {
        assert!(
            read(&plugin(options)).unwrap().server_functions,
            "{options}"
        );
    }
    assert!(
        !read(&plugin("{ serverFunctions: false }"))
            .unwrap()
            .server_functions
    );
    assert!(
        !read("import solid from '@solidjs/vite-plugin';\nexport default { root: 'web', plugins: [solid({ serverFunctions: true })] };")
            .unwrap()
            .server_functions
    );
    // Vitest may compile test modules under another config.
    for (test, kept) in [
        ("{ environment: 'jsdom' }", true),
        ("{ projects: ['a'] }", false),
        ("{ workspace: 'w' }", false),
        ("{ ...shared }", false),
        ("shared", false),
    ] {
        let text = format!(
            "import solid from '@solidjs/vite-plugin';\nexport default {{ test: {test}, plugins: [solid()] }};"
        );
        assert_eq!(read(&text).unwrap().runner.is_some(), kept, "{test}");
    }
    // Nothing proven.
    let refused = [
        // Another plugin may compile the JSX, or hand Solid's other code.
        "import solid from '@solidjs/vite-plugin';\nimport other from 'other';\nexport default { plugins: [other(), solid()] };".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid(), ...more] };".to_owned(),
        // Options not read whole.
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ ...options })] };".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid(options)] };".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ get ssr() { return true; } })] };".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ [key]: true })] };".to_owned(),
        // Inherited options (the plugin reads them; `__proto__` sets the prototype).
        "import solid from '@solidjs/vite-plugin';\nexport default { __proto__: { root: 'web' }, plugins: [solid()] };".to_owned(),
        // Vitest's posture.
        "import solid from '@solidjs/vite-plugin';\nexport default { mode: 'test', plugins: [solid()] };".to_owned(),
        // No Solid plugin, two, or another export of its package.
        "export default { plugins: [] };".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid(), solid()] };".to_owned(),
        "import { serverFunctions } from '@yumemi-thomas/solid-toolchain-vite-plugin';\nexport default { plugins: [serverFunctions()] };".to_owned(),
        // A plugin whose posture is not checked here: another, and this repository's fork.
        "import solid from 'vite-plugin-solid';\nexport default { plugins: [solid()] };".to_owned(),
        "import solid from '@yumemi-thomas/solid-toolchain-vite-plugin';\nexport default { plugins: [solid({ ssr: true })] };".to_owned(),
        // A config not read.
        "export default ({ mode }) => ({ plugins: [] });".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nconst plugins = [solid()];\nexport default { plugins };".to_owned(),
        // M13's attacks: a function config (async too), a merge, options in a variable, a
        // conditional, a plugin in a wrapper, a conditional plugin list.
        "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig(async () => ({ plugins: [solid()] }));".to_owned(),
        "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig(({ mode }) => ({ plugins: [solid({ solid: { staticMarker: mode } })] }));".to_owned(),
        "import { mergeConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nimport base from './base';\nexport default mergeConfig(base, { plugins: [solid()] });".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nconst options = { solid: { staticMarker: '@once' } };\nexport default { plugins: [solid(options)] };".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [process.env.SSR ? solid({ ssr: true }) : solid()] };".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nimport wrap from 'vite-plugin-wrap';\nexport default { plugins: [wrap(solid())] };".to_owned(),
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ solid: { staticMarker: '@once' } }), solid()] };".to_owned(),
    ]
    .into_iter()
    .chain(
        [
            // Which modules the plugin compiles, which compiler, or what reaches it.
            "{ include: ['src/**'] }",
            "{ exclude: ['x'] }",
            "{ babel: { plugins: [] } }",
            "{ extensions: ['.mdx'] }",
            "{ compiler: 'native' }",
            "{ frontends: {} }",
            "{ dev: false }",
            // Inherited options, quoted or not.
            "{ __proto__: { ssr: true } }",
            "{ '__proto__': { ssr: true } }",
            // The compiler's options not read: whether it compiles a module, and what the
            // rules read of its output.
            "{ solid: { requireImportSource: 'solid-js' } }",
            "{ solid: { moduleName: './r', generate: 'universal' } }",
            "{ solid: { validate: false } }",
            "{ solid: { dev: true } }",
            "{ solid: { __proto__: { hydratable: true } } }",
            "{ solid: compilerOptions }",
            "{ solid: { ...base } }",
            // The pass's options not read.
            "{ serverFunctions: { directive: 'use api' } }",
            "{ serverFunctions: { filter: { include: ['app/**'] } } }",
            "{ serverFunctions: { components: true } }",
            "{ serverFunctions: { endpoint: '/_fn' } }",
            "{ serverFunctions: { __proto__: { directive: 'use api' } } }",
            "{ serverFunctions: { ...more } }",
            "{ serverFunctions: on }",
        ]
        .map(plugin),
    );
    for text in refused {
        assert_eq!(read(&text), None, "{text}");
    }
}

/// M13 (W5): whether a Vite config read whole proves the production build keeps a read of
/// `null`'s property (`RenderConfig::property_reads_kept`), and the text check that withdraws
/// research D2's premise (`may_drop_property_reads`). `solid_equiv`'s `host_attestation` builds
/// each shape with Vite 8.
#[test]
fn what_a_vite_config_proves_of_the_optimizer() {
    use solid_project::builds::compile::{compile, may_drop_property_reads};
    use solid_semantic::host::Known;
    let config = |rest: &str| {
        format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({{ plugins: [solid()]{rest} }});"
        )
    };
    for (rest, kept) in [
        ("", Known::Known(true)),
        (
            ", build: { outDir: 'dist', sourcemap: true }",
            Known::Known(true),
        ),
        (", build: { minify: false }", Known::Known(true)),
        (", build: { minify: true }", Known::Known(true)),
        (", build: { minify: 'oxc' }", Known::Known(true)),
        (", build: { minify: 'esbuild' }", Known::Known(true)),
        (
            ", build: { rollupOptions: { input: 'index.html' } }",
            Known::Known(true),
        ),
        (
            ", server: { port: 3000 }, test: { environment: 'jsdom' }",
            Known::Known(true),
        ),
        // Anything the optimizer may read, or not read whole: unknown.
        (", build: { minify: 'terser' }", Known::Unknown),
        (
            ", build: { minify: 'terser', terserOptions: { compress: { pure_getters: true } } }",
            Known::Unknown,
        ),
        (", build: { minify: mode }", Known::Unknown),
        (
            ", build: { rollupOptions: { treeshake: { propertyReadSideEffects: false } } }",
            Known::Unknown,
        ),
        (
            ", build: { rolldownOptions: { treeshake: false } }",
            Known::Unknown,
        ),
        (
            ", build: { rolldownOptions: { output: { minify: { compress: {} } } } }",
            Known::Unknown,
        ),
        (
            ", build: { rollupOptions: { plugins: [] } }",
            Known::Unknown,
        ),
        (", build: { rollupOptions: options }", Known::Unknown),
        (", build: { ...shared }", Known::Unknown),
        (", build", Known::Unknown),
        (", esbuild: { minifySyntax: true }", Known::Unknown),
        (", oxc: {}", Known::Unknown),
        (", environments: { client: { build: {} } }", Known::Unknown),
        (", builder: {}", Known::Unknown),
    ] {
        let found = compile("/app/vite.config.ts", &config(rest)).expect(rest);
        assert_eq!(found.render.property_reads_kept, kept, "{rest}");
        // The text check: every option that may delete the read, however written.
        let named = ["propertyReadSideEffects", "pure_getters"]
            .iter()
            .any(|word| rest.contains(word));
        assert_eq!(may_drop_property_reads(&config(rest)), named, "{rest}");
    }
    // A config not read whole proves nothing at all.
    assert_eq!(compile("/app/vite.config.ts", &config(", ...base")), None);
    for text in [
        "const t = { propertyReadSideEffects: false };",
        "// treeshake: { propertyReadSideEffects: false }",
        "build: { rollupOptions: { treeshake: 'smallest' } }",
        "terserOptions: { compress: { pure_getters: 'strict' } }",
        "minify: { compress: { pureGetters: true } }",
    ] {
        assert!(may_drop_property_reads(text), "{text}");
    }
}

/// An alias sending an installed package's name to a file (research F1's premise: a package
/// imports no module of the project) attests no loader (`RenderConfig::vite_env`), checked
/// against `node_modules` (and pnpm's hoisted store); an alias to another package, or of a
/// name nothing installs, keeps it. An alias keyed by a relative path moves a module's
/// relative imports: refused as well.
#[test]
fn an_alias_sending_an_installed_package_into_the_project() {
    use solid_project::builds::compile::root_compile;
    use solid_semantic::host::Known;
    let base = std::env::temp_dir().join(format!("solid-alias-package-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let plugin = r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#;
    let read = |name: &str, alias: &str, installed: &str| {
        let dir = base.join(name);
        let config = format!(
            "import solid from '@solidjs/vite-plugin';\nexport default {{ plugins: [solid({{ ssr: true }})], resolve: {{ alias: {alias} }} }};\n"
        );
        let package = format!("{installed}/package.json");
        for (path, text) in [
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("vite.config.js", config.as_str()),
            ("node_modules/@solidjs/vite-plugin/package.json", plugin),
            (package.as_str(), "{}"),
            ("src/a.jsx", "export const A = () => <li />;\n"),
        ] {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        root_compile(&dir).expect(name).render.vite_env
    };
    let attested = Known::Known(true);
    for (name, alias, installed, expected) in [
        (
            "into-src",
            r#"{ dep: "/src/shim.js" }"#,
            "node_modules/dep",
            Known::Unknown,
        ),
        (
            "computed",
            r#"{ dep: new URL("./src/shim.js", import.meta.url).pathname }"#,
            "node_modules/dep",
            Known::Unknown,
        ),
        (
            "array",
            r#"[{ find: "@scope/dep", replacement: "./src/shim.js" }]"#,
            "node_modules/@scope/dep",
            Known::Unknown,
        ),
        (
            "subpath",
            r#"{ "dep/sub": "/src/shim.js" }"#,
            "node_modules/dep",
            Known::Unknown,
        ),
        (
            "pnpm-store",
            r#"{ dep: "/src/shim.js" }"#,
            "node_modules/.pnpm/node_modules/dep",
            Known::Unknown,
        ),
        (
            "relative-key",
            r#"{ "./t.js": "/src/u.js" }"#,
            "node_modules/other",
            Known::Unknown,
        ),
        (
            "to-a-package",
            r#"{ dep: "dep-es" }"#,
            "node_modules/dep",
            attested.clone(),
        ),
        (
            "not-installed",
            r#"{ "~": "/src" }"#,
            "node_modules/dep",
            attested.clone(),
        ),
        (
            "other-name",
            r#"{ shim: "/src/shim.js" }"#,
            "node_modules/dep",
            attested.clone(),
        ),
    ] {
        assert_eq!(read(name, alias, installed), expected, "{name}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// H1: what the files around the root's Vite config say of it (`builds::compile::root_compile`):
/// it attests only as the one config compiling the project's modules, with the plugin read
/// installed.
#[test]
fn the_root_s_vite_config_alone() {
    use solid_project::builds::compile::{names_vite, root_compile, script_elsewhere};
    const CONFIG: &str = "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ ssr: true })] };\n";
    let installed =
        |version: &str| format!(r#"{{ "name": "@solidjs/vite-plugin", "version": "{version}" }}"#);
    let base = std::env::temp_dir().join(format!("solid-root-compile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let project = |name: &str, files: &[(&str, &str)]| {
        let dir = base.join(name);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    };
    let plugin = installed("3.0.1");
    let app = |extra: &[(&'static str, &'static str)]| {
        let mut files = vec![
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("vite.config.js", CONFIG),
            (
                "node_modules/@solidjs/vite-plugin/package.json",
                plugin.as_str(),
            ),
            ("src/a.jsx", "export const A = () => <li />;\n"),
        ];
        files.extend_from_slice(extra);
        files
    };
    let read = |name: &str, files: &[(&str, &str)]| root_compile(&project(name, files));
    let found = read("plain", &app(&[])).expect("the root's config");
    assert!(found.runner.is_some());
    // SolidStart's (Vinxi's) `app.config.ts` in place of a Vite config: nothing read.
    let start: Vec<(&str, &str)> = app(&[(
        "app.config.ts",
        "import { defineConfig } from '@solidjs/start/config';\nexport default defineConfig({});\n",
    )])
    .into_iter()
    .filter(|(path, _)| *path != "vite.config.js")
    .collect();
    assert_eq!(read("start", &start), None);
    // Code that names Vite only as types, or Vitest: no build of its own.
    for (name, extra) in [
        (
            "env-types",
            (
                "src/vite-env.d.ts",
                "/// <reference types=\"vite/client\" />\n",
            ),
        ),
        (
            "vitest-import",
            (
                "src/a.test.ts",
                "import { test } from 'vitest';\n/// <reference types=\"vite/client\" />\n",
            ),
        ),
    ] {
        assert!(read(name, &app(&[extra])).is_some(), "{name}");
    }
    // Vitest reads its own config, or the one a script names, for test modules.
    for (name, extra) in [
        ("vitest", ("vitest.config.ts", "export default {};\n")),
        ("vitest-workspace", ("vitest.workspace.json", "[]\n")),
        (
            "vitest-script",
            (
                "package.json",
                r#"{ "scripts": { "test": "vitest --config vitest.unit.ts" } }"#,
            ),
        ),
    ] {
        let found = read(name, &app(&[extra])).expect(name);
        assert_eq!(found.runner, None, "{name}");
    }
    // Nothing proven.
    let other = installed("3.1.0");
    let prerelease = installed("3.0.2-beta.1");
    let fork = r#"{ "name": "@yumemi-thomas/solid-toolchain-vite-plugin", "version": "0.0.0" }"#;
    for (name, files) in [
        // Another config the build may read.
        ("ssr-config", app(&[("vite.ssr.config.js", CONFIG)])),
        (
            "script-config",
            app(&[(
                "package.json",
                r#"{ "scripts": { "build": "vite build --config vite.ssr.config.js" } }"#,
            )]),
        ),
        (
            "script-root",
            app(&[(
                "package.json",
                r#"{ "scripts": { "build": "vite build web" } }"#,
            )]),
        ),
        ("unread-manifest", app(&[("package.json", "{")])),
        // A mode the plugin compiles otherwise (`test`: no hydration), or a config reads.
        (
            "script-mode",
            app(&[(
                "package.json",
                r#"{ "scripts": { "e2e": "vite --mode test" } }"#,
            )]),
        ),
        // A programmatic build (N1): its own plugins, whatever the root's config says; and a
        // tool's config compiling with Vite.
        (
            "programmatic",
            app(&[(
                "scripts/build.mjs",
                "import { build } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nawait build({ configFile: false, plugins: [solid({ ssr: true })] });\n",
            )]),
        ),
        (
            "hidden-tool",
            app(&[(
                ".storybook/main.ts",
                "export default { framework: '@storybook/solid-vite' };\n",
            )]),
        ),
        // No one repository (N4): none, a submodule's or a worktree's `.git` file, or one
        // nested in another; the walk would stop short of what may compile the modules.
        (
            "no-git",
            vec![
                ("vite.config.js", CONFIG),
                (
                    "node_modules/@solidjs/vite-plugin/package.json",
                    plugin.as_str(),
                ),
            ],
        ),
        (
            "git-file",
            vec![
                (".git", "gitdir: ../.git/modules/app\n"),
                ("vite.config.js", CONFIG),
                (
                    "node_modules/@solidjs/vite-plugin/package.json",
                    plugin.as_str(),
                ),
            ],
        ),
        // A prerelease of the plugin read.
        (
            "prerelease",
            vec![
                (".git/HEAD", "ref: refs/heads/main\n"),
                ("vite.config.js", CONFIG),
                (
                    "node_modules/@solidjs/vite-plugin/package.json",
                    prerelease.as_str(),
                ),
            ],
        ),
        // Another app in the project, or in a directory it does not walk to.
        (
            "nested",
            app(&[("web/vite.config.ts", "export default {};\n")]),
        ),
        (
            "nested-vitest",
            app(&[("web/vitest.config.ts", "export default {};\n")]),
        ),
        // A workspace's package: another package's app may compile its sources.
        (
            "workspace",
            app(&[("package.json", r#"{ "workspaces": ["packages/*"] }"#)]),
        ),
        ("turbo", app(&[("turbo.json", "{}")])),
        // The plugin read, not installed or at another version.
        (
            "missing",
            vec![
                (".git/HEAD", "ref: refs/heads/main\n"),
                ("vite.config.js", CONFIG),
            ],
        ),
        (
            "other-version",
            vec![
                (".git/HEAD", "ref: refs/heads/main\n"),
                ("vite.config.js", CONFIG),
                (
                    "node_modules/@solidjs/vite-plugin/package.json",
                    other.as_str(),
                ),
            ],
        ),
        (
            "fork",
            vec![
                (".git/HEAD", "ref: refs/heads/main\n"),
                ("vite.config.js", CONFIG),
                ("node_modules/@solidjs/vite-plugin/package.json", fork),
            ],
        ),
    ] {
        assert_eq!(read(name, &files), None, "{name}");
    }
    // A monorepo's package (B3): the workspace's root above it, and a second app beside it
    // in the repository.
    let mono = project(
        "mono",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            (
                "pnpm-workspace.yaml",
                "packages: ['apps/*', 'packages/*']\n",
            ),
            (
                "node_modules/@solidjs/vite-plugin/package.json",
                plugin.as_str(),
            ),
            ("apps/web/vite.config.js", CONFIG),
            ("packages/ui/vite.config.js", CONFIG),
            (
                "packages/ui/src/index.jsx",
                "export const A = () => <li />;\n",
            ),
        ],
    );
    assert_eq!(root_compile(&mono.join("packages/ui")), None);
    let siblings = project(
        "siblings",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            (
                "node_modules/@solidjs/vite-plugin/package.json",
                plugin.as_str(),
            ),
            ("apps/web/vite.config.js", CONFIG),
            ("packages/ui/vite.config.js", CONFIG),
        ],
    );
    assert_eq!(root_compile(&siblings.join("packages/ui")), None);
    let above = project(
        "above",
        &[
            ("vite.config.js", CONFIG),
            ("ui/.git/HEAD", "ref: refs/heads/main\n"),
            ("ui/vite.config.js", CONFIG),
            (
                "ui/node_modules/@solidjs/vite-plugin/package.json",
                plugin.as_str(),
            ),
        ],
    );
    assert_eq!(root_compile(&above.join("ui")), None);
    let nested = project(
        "nested-repository",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("app/.git/HEAD", "ref: refs/heads/main\n"),
            ("app/vite.config.js", CONFIG),
            (
                "app/node_modules/@solidjs/vite-plugin/package.json",
                plugin.as_str(),
            ),
        ],
    );
    assert_eq!(root_compile(&nested.join("app")), None);
    std::fs::remove_dir_all(&base).unwrap();
    // A script's `vite` and `vitest`: `(vite reads another, vitest reads another)`.
    for (script, elsewhere) in [
        ("vite", (false, false)),
        ("vite build", (false, false)),
        ("vite build --outDir dist --base /app/", (false, false)),
        ("vite build --mode staging --outDir dist", (true, false)),
        ("pnpm exec vite preview --port 4000", (false, false)),
        ("tsc && vite build", (false, false)),
        ("vitest run src/a.test.ts", (false, false)),
        ("vite build -c vite.ssr.config.ts", (true, false)),
        ("vite build --config=vite.ssr.config.ts", (true, false)),
        ("vite build web", (true, false)),
        ("vite --mode test", (true, false)),
        ("vite build -m=staging", (true, false)),
        ("vitest --mode e2e", (false, true)),
        ("vite web", (true, false)),
        ("npx vite && vitest --root app", (false, true)),
        (
            "cross-env A=1 ./node_modules/.bin/vitest -c v.ts",
            (false, true),
        ),
        ("vitest --workspace w.json", (false, true)),
    ] {
        assert_eq!(script_elsewhere(script), elsewhere, "{script}");
    }
    // What names Vite: a quoted token with a `vite` segment.
    for (text, named) in [
        ("import { build } from 'vite';", true),
        ("const { createServer } = require(\"vite\");", true),
        ("await import(`vite`);", true),
        ("import solid from '@solidjs/vite-plugin';", true),
        ("import solid from 'vite-plugin-solid';", true),
        ("framework: '@storybook/solid-vite'", true),
        ("import 'vite/client';", true),
        ("import { test } from 'vitest';", false),
        ("import react from '@vitejs/plugin-react';", false),
        ("const logo = '/vite.svg';", false),
        ("// built with vite", false),
        ("/// <reference types=\"vite/client\" />", false),
        ("const invite = 'invite-only';", false),
        ("const tag = 'vite@5';", false),
        (
            "/// <reference types=\"vite/client\" />\nimport 'vite';",
            true,
        ),
        (
            "  /// 'vite'\n\t// 'vite-plugin-solid' in a comment, still a token",
            true,
        ),
        ("import a from 'a-vite-b';", true),
        ("'vite'", true),
        ("vite'", false),
    ] {
        assert_eq!(names_vite(text), named, "{text}");
    }
}

/// N-a: a committed bundle on one line (`dist/`, many `__vitePreload`) is read in one pass,
/// not scanned back to the line's start for each `vite`.
/// #338: the single root's reading refuses what the workspace's does (`RepositoryFiles`): a
/// Babel configuration, another compiler of Solid's JSX, a script of any package running
/// `vite` with another config, root or mode, a link the walk does not follow; and Yarn's
/// Plug'n'Play (the plugin's version is not the one in `node_modules`).
#[test]
fn the_root_s_vite_config_refuses_what_the_workspace_refuses() {
    use solid_project::builds::compile::root_compile;
    const CONFIG: &str = "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ ssr: true })] };\n";
    const PLUGIN: &str = r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#;
    let base = std::env::temp_dir().join(format!("solid-root-refusals-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let project = |name: &str, extra: &[(&str, &str)]| {
        let dir = base.join(name).join("app");
        let mut files = vec![
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("vite.config.js", CONFIG),
            ("node_modules/@solidjs/vite-plugin/package.json", PLUGIN),
            (
                "package.json",
                r#"{ "scripts": { "build": "vite build" } }"#,
            ),
            ("src/a.jsx", "export const A = () => <li />;\n"),
        ];
        files.extend_from_slice(extra);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    };
    assert!(root_compile(&project("plain", &[])).is_some());
    for (name, extra) in [
        // Babel's configuration, as data, as code, or a manifest's key: Solid's preset by its
        // short name.
        (
            "babelrc",
            &[(".babelrc", r#"{ "presets": ["solid"] }"#)][..],
        ),
        (
            "babel-config-json",
            &[("web/babel.config.json", r#"{ "presets": ["solid"] }"#)],
        ),
        (
            "babel-config-js",
            &[(
                "babel.config.js",
                "module.exports = { presets: ['solid'] };\n",
            )],
        ),
        (
            "babel-key",
            &[(
                "package.json",
                r#"{ "scripts": { "build": "vite build" }, "babel": { "presets": ["solid"] } }"#,
            )],
        ),
        (
            "nested-babel-key",
            &[(
                "lib/package.json",
                r#"{ "babel": { "presets": ["solid"] } }"#,
            )],
        ),
        // Code naming another compiler of Solid's JSX (or a Babel runner).
        (
            "tsdown",
            &[(
                "tsdown.config.ts",
                "import solid from 'unplugin-solid/rolldown';\nexport default { plugins: [solid()] };\n",
            )],
        ),
        (
            "babel-preset",
            &[(
                "scripts/build.mjs",
                "import { transformAsync } from '@babel/core';\nawait transformAsync('', { presets: ['solid'] });\n",
            )],
        ),
        (
            "vinxi",
            &[(
                "app.config.ts",
                "import { defineConfig } from '@solidjs/start/config';\nexport default defineConfig({});\n",
            )],
        ),
        (
            "astro",
            &[(
                "astro.config.mjs",
                "import solid from '@astrojs/solid-js';\nexport default { integrations: [solid()] };\n",
            )],
        ),
        (
            "farm",
            &[(
                "farm.config.ts",
                "import solid from '@farmfe/js-plugin-solid';\nexport default { plugins: [solid()] };\n",
            )],
        ),
        // A script of another package running `vite` with another config, root or mode.
        (
            "nested-script-config",
            &[(
                "lib/package.json",
                r#"{ "scripts": { "build": "vite build -c ../vite.config.js" } }"#,
            )],
        ),
        (
            "nested-script-mode",
            &[(
                "lib/package.json",
                r#"{ "scripts": { "e2e": "vite --mode test" } }"#,
            )],
        ),
        (
            "nested-script-root",
            &[(
                "lib/package.json",
                r#"{ "scripts": { "build": "vite build .." } }"#,
            )],
        ),
        ("nested-unread-manifest", &[("lib/package.json", "{")]),
        // Yarn's Plug'n'Play, at the root or above it (outside the repository too).
        ("pnp-cjs", &[(".pnp.cjs", "module.exports = {};\n")]),
        ("pnp-js", &[(".pnp.js", "module.exports = {};\n")]),
        ("pnp-above", &[("../.pnp.cjs", "module.exports = {};\n")]),
        // Review 10 of lane B, B8: Babel loads a configuration whether git ignores it or not.
        (
            "ignored-babel",
            &[
                (".gitignore", "babel.config.js\n"),
                (
                    "babel.config.js",
                    "module.exports = { presets: ['solid'] };\n",
                ),
            ],
        ),
    ] {
        assert_eq!(root_compile(&project(name, extra)), None, "{name}");
    }
    // Twins: a Babel configuration in `node_modules`, code naming only Solid, a
    // nested package building plainly, a link to a document.
    for (name, extra) in [
        (
            "dependency-babel",
            &[("node_modules/x/.babelrc", r#"{ "presets": ["solid"] }"#)][..],
        ),
        (
            "solid-only",
            &[("src/b.tsx", "import { createSignal } from 'solid-js';\n")],
        ),
        (
            "nested-plain-script",
            &[(
                "lib/package.json",
                r#"{ "scripts": { "build": "vite build --outDir dist" } }"#,
            )],
        ),
    ] {
        assert!(root_compile(&project(name, extra)).is_some(), "{name}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("vite.config.js"), CONFIG).unwrap();
        std::fs::write(
            outside.join("build.mjs"),
            "import { build } from 'vite';\nawait build({ configFile: false });\n",
        )
        .unwrap();
        std::fs::write(outside.join("package.json"), r#"{ "scripts": {} }"#).unwrap();
        std::fs::write(outside.join("AGENTS.md"), "notes\n").unwrap();
        // A linked config, manifest, code file or directory: the walk follows none.
        let linked = |name: &str, target: &std::path::Path, link: &str, remove: Option<&str>| {
            let dir = project(name, &[]);
            if let Some(remove) = remove {
                std::fs::remove_file(dir.join(remove)).unwrap();
            }
            symlink(target, dir.join(link)).unwrap();
            root_compile(&dir)
        };
        assert_eq!(
            linked(
                "link-config",
                &outside.join("vite.config.js"),
                "vite.config.js",
                Some("vite.config.js")
            ),
            None
        );
        assert_eq!(
            linked(
                "link-manifest",
                &outside.join("package.json"),
                "package.json",
                Some("package.json")
            ),
            None
        );
        assert_eq!(
            linked("link-code", &outside.join("build.mjs"), "src/b.mjs", None),
            None
        );
        assert_eq!(linked("link-dir", &outside, "shared", None), None);
        // A document is no input.
        assert!(linked("link-doc", &outside.join("AGENTS.md"), "CLAUDE.md", None).is_some());
        // The repository itself reached through a link (a language server's workspace folder,
        // which nothing canonicalizes): the walk takes the root for a link it does not follow.
        let target = project("link-root-target", &[]);
        let root = base.join("link-root");
        symlink(&target, &root).unwrap();
        assert_eq!(root_compile(&root), None);
    }
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn naming_vite_is_linear_on_one_long_line() {
    use solid_project::builds::compile::names_vite;
    let bundle = "const a=__vitePreload(()=>import(\"./a-x.js\"),[]),b=\"-vite-x\";".repeat(10_000);
    let started = std::time::Instant::now();
    assert!(names_vite(&bundle));
    assert!(!names_vite(&bundle.replace("-vite-x", "-vitex")));
    let elapsed = started.elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(3),
        "{elapsed:?} for {} bytes",
        bundle.len()
    );
}

/// The server-function pass's default filter: `src/**/*.{jsx,tsx,tsrx,ts,js,mjs,cjs}` under the
/// app's root, outside `node_modules`.
#[test]
fn the_server_function_pass_s_default_filter() {
    use solid_project::builds::compile::server_functions_hold;
    for path in [
        "/app/src/a.ts",
        "/app/src/deep/b.tsx",
        "/app/src/c.mjs",
        "/app/src/d.tsrx",
    ] {
        assert!(server_functions_hold("/app", path), "{path}");
        assert!(server_functions_hold("/app/", path), "{path}");
    }
    for path in [
        "/app/lib/a.ts",
        "/app/a.ts",
        "/apps/src/a.ts",
        "/app/src/a.json",
        "/app/src/node_modules/x/a.js",
        "/app/src/.ts",
        "/other/app/src/a.ts",
    ] {
        assert!(!server_functions_hold("/app", path), "{path}");
    }
}

/// C3 (b): the config proves Vite's `import.meta.env.SSR` the server build's flag only where
/// nothing in it may replace a flag or move Solid's resolution in one environment; a test
/// runner's compile never.
#[test]
fn a_vite_config_attests_its_env_flags_only_when_nothing_moves_them() {
    use solid_project::builds::compile::compile;
    use solid_semantic::host::Known;
    let read = |rest: &str| {
        compile(
            "/app/vite.config.ts",
            &format!(
                "import {{ defineConfig }} from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({{ plugins: [solid({{ ssr: true }})]{rest} }});"
            ),
        )
        .expect("read")
    };
    for rest in [
        "",
        ", server: { port: 3000 }",
        ", resolve: { alias: { '~': '/src' }, dedupe: ['solid-js'] }",
        ", resolve: { tsconfigPaths: true, alias: { 'solid-js/web': '@solidjs/web' } }",
        ", build: { ssr: 'src/entry-server.tsx', outDir: 'dist' }",
        ", build: { rollupOptions: { input: 'index.html' } }",
        ", test: { environment: 'node' }",
    ] {
        let found = read(rest);
        assert_eq!(found.render.vite_env, Known::Known(true), "{rest}");
        assert_eq!(
            found.runner.expect("a runner").vite_env,
            Known::Unknown,
            "{rest}"
        );
    }
    for rest in [
        ", define: { 'import.meta.env.SSR': 'true' }",
        ", envPrefix: ['VITE_', 'SSR']",
        ", ssr: { resolve: { conditions: ['browser'] } }",
        ", ssr: { target: 'webworker' }",
        ", environments: { ssr: {} }",
        ", resolve: { conditions: ['browser'] }",
        ", resolve: { alias: { '@solidjs/web': '/src/web.js' } }",
        ", optimizeDeps: { esbuildOptions: { conditions: ['node'] } }",
        ", build: { rollupOptions: { plugins: [] } }",
        ", build: { lib: { entry: 'x' } }",
        ", worker: { format: 'es' }",
        ", resolve: shared",
        ", resolve: { tsconfigPaths: shared }",
    ] {
        let text = format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from '@solidjs/vite-plugin';\nconst shared = {{}};\nexport default defineConfig({{ plugins: [solid({{ ssr: true }})]{rest} }});"
        );
        let found = compile("/app/vite.config.ts", &text);
        assert!(
            found
                .as_ref()
                .is_none_or(|found| found.render.vite_env == Known::Unknown),
            "{rest}"
        );
    }
}

/// Review 6 of lane B (Vite config statements): a config that writes `process.env` (an
/// assignment, `Object.assign`, `dotenv`) may change what Vite reads of the environment before
/// it builds, so the config is not read; the same config without that statement still is.
#[test]
fn a_vite_config_that_writes_process_env_is_not_read() {
    use solid_project::builds::compile::compile;
    let text = |statement: &str| {
        format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from '@solidjs/vite-plugin';\n{statement}\nexport default defineConfig({{ plugins: [solid({{ ssr: true }})] }});"
        )
    };
    for statement in [
        "",
        "const mode = process.env.NODE_ENV;",
        "console.log(process.cwd());",
    ] {
        assert!(
            compile("/app/vite.config.ts", &text(statement)).is_some(),
            "{statement}"
        );
    }
    for statement in [
        "process.env.NODE_ENV = 'production';",
        "process.env['SSR'] = '1';",
        "delete process.env.NODE_ENV;",
        "Object.assign(process.env, { NODE_ENV: 'production' });",
        "import 'dotenv/config';",
        "import dotenv from 'dotenv';",
    ] {
        assert!(
            compile("/app/vite.config.ts", &text(statement)).is_none(),
            "{statement}"
        );
    }
}

/// Review 3 of lane B, B6 (`Builds::owned`): the components every invocation in the program
/// runs through `createComponent` where nothing of a cleanup can run, reached from a root. Each
/// owned component's first words, by module.
/// Components by module and first words.
type Components = Vec<(String, String)>;

fn owned(files: &[(&'static str, &'static str)]) -> Components {
    owned_and_refuted(files).0
}

/// [`owned`], and the components the walk refutes (`Builds::owned`'s no, review 9 of lane B).
fn owned_and_refuted(files: &[(&'static str, &'static str)]) -> (Components, Components) {
    // A Vite app whose page loads `src/main.jsx`: the client build's modules hold the roots.
    answers_on_page(
        r#"<!doctype html><html><body><script type="module" src="/src/main.jsx"></script></body></html>"#,
        files,
        &[],
    )
}

/// [`owned_and_refuted`] with the page `html` and more files on disk alone (`disk`: the walk
/// does not hold them).
fn answers_on_page(
    html: &str,
    files: &[(&'static str, &'static str)],
    disk: &[(&str, &str)],
) -> (Components, Components) {
    let mut all: Vec<(&str, &str)> = files.to_vec();
    all.push((
        "/app/vite.config.js",
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };",
    ));
    let mut on_disk: Vec<(&str, &str)> = vec![
        ("/app/package.json", SPA_PACKAGE),
        ("/app/index.html", html),
    ];
    on_disk.extend(disk.iter().copied());
    let project = load(&all, &on_disk);
    let builds = project.builds();
    let mut out = (Vec::new(), Vec::new());
    for (path, _) in files {
        let file = id(&project, path);
        let text = project.text(file).unwrap();
        for (spans, list) in [
            (builds.owned_in(file), &mut out.0),
            (builds.refuted_in(file), &mut out.1),
        ] {
            for span in spans {
                let words: String = text[span.start as usize..span.end as usize]
                    .chars()
                    .take_while(|c| *c != '(' && *c != '{')
                    .collect();
                list.push(((*path).to_owned(), words.trim().to_owned()));
            }
        }
    }
    out
}

#[test]
fn owned_components_review3_b6() {
    let counter = (
        "/app/src/Counter.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
export function Counter() { const [n, setN] = createSignal(0); setN(1); return <p>{n()}</p>; }",
    );
    let main = (
        "/app/src/main.jsx",
        "// @ts-nocheck
import { render } from '@solidjs/web';
import App from './App.jsx';
render(() => <App />, document.body);",
    );
    let both = vec![
        (
            "/app/src/Counter.jsx".to_owned(),
            "function Counter".to_owned(),
        ),
        ("/app/src/App.jsx".to_owned(), "function App".to_owned()),
    ];
    let app_only = vec![("/app/src/App.jsx".to_owned(), "function App".to_owned())];
    // Rendered by tags from a root: owned, each step.
    for body in [
        "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App() { return <main><Counter /></main>; }",
        "// @ts-nocheck
import * as C from './Counter.jsx';
export default function App() { const view = <C.Counter />; return <section>{view}</section>; }",
        "// @ts-nocheck
import { Dynamic } from '@solidjs/web';
import { Counter } from './Counter.jsx';
export default function App() { return <Dynamic component={Counter} />; }",
        "// @ts-nocheck
import { lazy } from 'solid-js';
const Lazy = lazy(() => import('./Counter.jsx'), { export: 'Counter' });
export default function App() { return <main><Lazy /></main>; }",
    ] {
        assert_eq!(
            owned(&[counter, ("/app/src/App.jsx", body), main]),
            both,
            "{body}"
        );
    }
    // Review 10 of lane B, B1: under unknown conditions, a list of unknown length, nothing
    // proves the tag rendered (owned is only from a proven render).
    let unknown = "// @ts-nocheck
import { Show, For } from 'solid-js';
import { Counter } from './Counter.jsx';
export default function App(props) { return <div><Show when={props.on}><Counter /></Show><For each={props.xs}>{() => <Counter />}</For>{props.on && <Counter />}</div>; }";
    assert_eq!(
        owned(&[counter, ("/app/src/App.jsx", unknown), main]),
        app_only,
        "{unknown}"
    );
    // Through a re-export.
    assert_eq!(
        owned(&[
            counter,
            (
                "/app/src/index.js",
                "export { Counter } from './Counter.jsx';"
            ),
            (
                "/app/src/App.jsx",
                "// @ts-nocheck
import { Counter } from './index.js';
export default function App() { return <main><Counter /></main>; }"
            ),
            main,
        ]),
        both
    );
    // Any reference not a render form where it is evaluated, or no root: not owned.
    for body in [
        // A plain call (the review's twin).
        "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App() { return <main>{Counter()}</main>; }",
        // Passed, stored, in a handler, another component's children or prop, a cleanup.
        "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App() { register(Counter); return <main />; }",
        "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App() { return <button onClick={() => <Counter />}>x</button>; }",
        "// @ts-nocheck
import { Counter } from './Counter.jsx';
import Layout from './Layout.jsx';
export default function App() { return <Layout><Counter /></Layout>; }",
        "// @ts-nocheck
import { Counter } from './Counter.jsx';
import Layout from './Layout.jsx';
export default function App() { return <Layout header={<Counter />} />; }",
        "// @ts-nocheck
import { onCleanup } from 'solid-js';
import { Counter } from './Counter.jsx';
export default function App() { onCleanup(() => <Counter />); return <main />; }",
        // A root made in a cleanup or a ref callback (twins `rendered in a cleanup`,
        // `rendered in a ref callback`): Solid's guard stands down there.
        "// @ts-nocheck
import { onCleanup } from 'solid-js';
import { render } from '@solidjs/web';
import { Counter } from './Counter.jsx';
export default function App() { onCleanup(() => render(() => <Counter />, document.body)); return <main />; }",
        "// @ts-nocheck
import { render } from '@solidjs/web';
import { Counter } from './Counter.jsx';
export default function App() { return <div ref={(node) => render(() => <Counter />, node)} />; }",
        "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App() { const make = () => <Counter />; return <main>{make()}</main>; }",
        // A namespace used whole.
        "// @ts-nocheck
import * as C from './Counter.jsx';
export default function App() { use(C); return <C.Counter />; }",
        // A load outside `lazy`.
        "// @ts-nocheck
export default function App() { import('./Counter.jsx'); return <main />; }",
    ] {
        assert_eq!(
            owned(&[counter, ("/app/src/App.jsx", body), main]),
            app_only,
            "{body}"
        );
    }
    // A plain call in a module that does not render it at all.
    assert_eq!(
        owned(&[
            counter,
            (
                "/app/src/App.jsx",
                "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App() { return <main><Counter /></main>; }"
            ),
            (
                "/app/src/tool.js",
                "// @ts-nocheck
import { Counter } from './Counter.jsx';
export const view = () => Counter();"
            ),
            main,
        ]),
        app_only
    );
    // A test runner's module is no importer.
    assert_eq!(
        owned(&[
            counter,
            (
                "/app/src/App.jsx",
                "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App() { return <main><Counter /></main>; }"
            ),
            (
                "/app/src/Counter.test.jsx",
                "// @ts-nocheck
import { Counter } from './Counter.jsx';
it('renders', () => { Counter(); });"
            ),
            main,
        ]),
        both
    );
    // A root in a module the client build does not load (a demo no module imports): it
    // renders nothing.
    assert_eq!(
        owned(&[
            counter,
            (
                "/app/src/demo.jsx",
                "// @ts-nocheck
import { render } from '@solidjs/web';
import { Counter } from './Counter.jsx';
render(() => <Counter />, document.body);"
            ),
            (
                "/app/src/main.jsx",
                "// @ts-nocheck
export const nothing = 1;"
            ),
        ]),
        Vec::<(String, String)>::new()
    );
    // No root: nothing owned.
    assert_eq!(
        owned(&[
            counter,
            (
                "/app/src/App.jsx",
                "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App() { return <main><Counter /></main>; }"
            ),
        ]),
        Vec::<(String, String)>::new()
    );
    // A computed load anywhere: nothing owned.
    assert_eq!(
        owned(&[
            counter,
            (
                "/app/src/App.jsx",
                "// @ts-nocheck
import { Counter } from './Counter.jsx';
export default function App(props) { import(props.page); return <main><Counter /></main>; }"
            ),
            main,
        ]),
        Vec::<(String, String)>::new()
    );
}

/// Item 3 and review 5 of lane B (R5-B4, R5-B5, R5-F1): a render form a constant proves never
/// evaluated (a dead branch, a control flow's slot it never renders, a root that throws before
/// its code) is no invocation; an unknown condition renders, maybe (reached); a control
/// flow's `fallback` and `children` attributes render in its computations. Twins:
/// `solid_equiv` `pure_writes::owned_slots`.
#[test]
fn owned_components_constant_slots_item3() {
    let counter = (
        "/app/src/Counter.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
export function Counter() { const [n, setN] = createSignal(0); setN(1); return <p>{n()}</p>; }",
    );
    let with_main = |main: &'static str| {
        owned(&[
            counter,
            (
                "/app/src/main.jsx",
                Box::leak(
                    format!(
                        "// @ts-nocheck
import {{ render }} from '@solidjs/web';
import {{ Show, For, Repeat, Switch, Match, Errored, Loading }} from 'solid-js';
import {{ Portal }} from '@solidjs/web';
import {{ Counter }} from './Counter.jsx';
{main}"
                    )
                    .into_boxed_str(),
                ),
            ),
        ])
    };
    let owned_counter = vec![(
        "/app/src/Counter.jsx".to_owned(),
        "function Counter".to_owned(),
    )];
    let none: Vec<(String, String)> = Vec::new();
    // Reached: constant conditions, rendered slots, the attributes a control flow renders.
    for main in [
        "render(() => <Counter />, document.body);",
        "render(() => <Show when={true}><Counter /></Show>, document.body);",
        "render(() => <Show when><Counter /></Show>, document.body);",
        "render(() => <Show when={false} fallback={<Counter />}><p /></Show>, document.body);",
        "render(() => <Show when={true} children={<Counter />} />, document.body);",
        "render(() => <For each={[1]}>{() => <Counter />}</For>, document.body);",
        "render(() => <For each={[]} fallback={<Counter />}>{() => <p />}</For>, document.body);",
        "render(() => <Repeat count={2}>{() => <Counter />}</Repeat>, document.body);",
        "render(() => <Switch><Match when={true}><Counter /></Match></Switch>, document.body);",
        "render(() => <Switch fallback={<Counter />}><Match when={false}><p /></Match></Switch>, document.body);",
        "render(() => <div>{true && <Counter />}</div>, document.body);",
        "render(() => <div>{false || <Counter />}</div>, document.body);",
        "render(() => <div>{null ?? <Counter />}</div>, document.body);",
        "if (true) render(() => <Counter />, document.body);",
        "if (import.meta.env.DEV) render(() => <Counter />, document.body);",
        "if (!import.meta.env.PROD) render(() => <Counter />, document.body);",
        "const ON = true;\nif (ON) render(() => <Counter />, document.body);",
        "render(() => <Counter />, document.getElementById('missing'));",
    ] {
        assert_eq!(with_main(main), owned_counter, "{main}");
    }
    // Never evaluated: no invocation (and no root renders it).
    for main in [
        "if (false) render(() => <Counter />, document.body);",
        "if (import.meta.env.PROD) render(() => <Counter />, document.body);",
        "if (import.meta.env.SSR) render(() => <Counter />, document.body);",
        "const DEBUG = false;\nif (DEBUG) render(() => <Counter />, document.body);",
        "if (true) {} else render(() => <Counter />, document.body);",
        "while (false) render(() => <Counter />, document.body);",
        "false ? render(() => <Counter />, document.body) : null;",
        "render(() => <Show when={false}><Counter /></Show>, document.body);",
        "render(() => <Show><Counter /></Show>, document.body);",
        "render(() => <Show when={0}>{() => <Counter />}</Show>, document.body);",
        "render(() => <Show when={true} fallback={<Counter />}><p /></Show>, document.body);",
        "render(() => <For each={[]}>{() => <Counter />}</For>, document.body);",
        "render(() => <For each={[1]} fallback={<Counter />}>{() => <p />}</For>, document.body);",
        "render(() => <Repeat count={0}>{() => <Counter />}</Repeat>, document.body);",
        "render(() => <Switch><Match when={false}><Counter /></Match></Switch>, document.body);",
        "render(() => <Switch><Match when={true}><p /></Match><Match when={globalThis.on}><Counter /></Match></Switch>, document.body);",
        "render(() => <Switch fallback={<Counter />}><Match when={1}><p /></Match></Switch>, document.body);",
        "render(() => <div>{false && <Counter />}</div>, document.body);",
        "render(() => <div>{1 || <Counter />}</div>, document.body);",
        "render(() => <div>{'' ?? <Counter />}</div>, document.body);",
        "render(() => <Counter />, null);",
        "render(() => <Counter />, undefined);",
        "render(() => <Counter />);",
        // R6-B5: around static markup neither boundary renders its fallback.
        "render(() => <Errored fallback={<Counter />}><p /></Errored>, document.body);",
        "render(() => <Errored fallback={(err, reset) => <Counter />}><p /></Errored>, document.body);",
        "render(() => <Loading fallback={<Counter />}><p /></Loading>, document.body);",
    ] {
        assert_eq!(with_main(main), none, "{main}");
    }
    // Not proven: a `hydrate` (no hydration script proven), a `Match` outside a `Switch`
    // (nothing renders its children), a `fallback` nothing reads, a `children` attribute the
    // element's children replace, a `For` over an empty list whose children are no function
    // (`For` reads them as it starts), another component's attribute.
    for main in [
        "import { hydrate } from '@solidjs/web';\nhydrate(() => <Counter />, document.body);",
        "render(() => <div><Match when={true}><Counter /></Match></div>, document.body);",
        "render(() => <Portal fallback={<Counter />}><p /></Portal>, document.body);",
        "render(() => <Show when={true} children={<Counter />}><p /></Show>, document.body);",
        "render(() => <div title={<Counter />} />, document.body);",
        "render(() => <Show when={<Counter />}><p /></Show>, document.body);",
    ] {
        assert_eq!(with_main(main), none, "{main}");
    }
    // Review 10 of lane B, B1: an unknown condition, a list of unknown length, a boundary's
    // fallback (nothing proves the children throw or suspend), an empty list's non-function
    // children: the slot may render, which proves no render (owned is only from a proven one).
    for main in [
        "render(() => <Show when={globalThis.on}><Counter /></Show>, document.body);",
        "render(() => <Errored fallback={<Counter />}><p>{globalThis.x}</p></Errored>, document.body);",
        "render(() => <Errored fallback={(err, reset) => <Counter />}><Show when={true}><p /></Show></Errored>, document.body);",
        "render(() => <Loading fallback={<Counter />}><p>{globalThis.x}</p></Loading>, document.body);",
        "render(() => <For each={globalThis.xs}>{() => <Counter />}</For>, document.body);",
        "render(() => <div>{globalThis.on && <Counter />}</div>, document.body);",
        "render(() => <For each={[]}><Counter /></For>, document.body);",
    ] {
        assert_eq!(with_main(main), none, "{main}");
    }
}

/// [`owned`] with the page `html` (its entry `src/main.jsx`).
fn owned_on_page(html: &str, files: &[(&'static str, &'static str)]) -> Vec<(String, String)> {
    let mut all: Vec<(&str, &str)> = files.to_vec();
    all.push((
        "/app/vite.config.js",
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };",
    ));
    let project = load(
        &all,
        &[
            ("/app/package.json", SPA_PACKAGE),
            ("/app/index.html", html),
        ],
    );
    let builds = project.builds();
    let mut out = Vec::new();
    for (path, _) in files {
        let file = id(&project, path);
        let text = project.text(file).unwrap();
        for span in builds.owned_in(file) {
            let words: String = text[span.start as usize..span.end as usize]
                .chars()
                .take_while(|c| *c != '(' && *c != '{')
                .collect();
            out.push(((*path).to_owned(), words.trim().to_owned()));
        }
    }
    out
}

/// Review 6 of lane B: roots and constant slots the owned walk now decides (R6-B5: a root call
/// the client build does not reach, `-0`, `NaN`, a taken `Match` in a fragment, a static
/// boundary's fallback, a `when` read in its dead zone), a component rendered by name
/// (R6-F1), `hydrate` after Solid's hydration script (R6-F2), `@solidjs/web`'s control flows
/// (R6-F3). Runtime twins: `solid_equiv`'s `pure_writes::owned_slots_review6`.
#[test]
fn owned_components_review6() {
    let c = (
        "/app/src/c.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
const [v, set] = createSignal(0);
export function C() { set(1); console.log('C wrote'); return <p>{v()}</p>; }",
    );
    let with_main = |main: &str| {
        owned(&[
            c,
            (
                "/app/src/main.jsx",
                Box::leak(
                    format!(
                        "// @ts-nocheck
import {{ render, createComponent }} from '@solidjs/web';
import {{ Show, Switch, Match, Errored, Loading, createRoot, createSignal }} from 'solid-js';
import {{ C }} from './c.jsx';
const root = document.getElementById('root');
{main}"
                    )
                    .into_boxed_str(),
                ),
            ),
        ])
    };
    let owned_c = vec![("/app/src/c.jsx".to_owned(), "function C".to_owned())];
    let none: Vec<(String, String)> = Vec::new();
    // R6-B5: never runs (dev and prod twins: no `C wrote`, no guard).
    for main in [
        "throw new Error('stop'); render(() => <C />, root);",
        "out: { break out; render(() => <C />, root); }",
        "if (globalThis.x) { throw 1; } else { throw 2; }\nrender(() => <C />, root);",
        "try { throw 1; } finally { }\nrender(() => <C />, root);",
        "{ throw new Error('stop'); }\nrender(() => <C />, root);",
        "render(() => <Show when={-0}><C /></Show>, root);",
        "render(() => <Show when={NaN}><C /></Show>, root);",
        "render(() => <Show when={+0}><C /></Show>, root);",
        "render(() => <Switch><><Match when={true}>a</Match></><Match when={globalThis.x !== 1}><C /></Match></Switch>, root);",
        "render(() => <Switch>{<Match when={true}>a</Match>}<Match when={globalThis.x}><C /></Match></Switch>, root);",
        "render(() => <Switch><><Match when={1}>a</Match></><><Match when={globalThis.x}><C /></Match></></Switch>, root);",
        "render(() => <Errored fallback={<C />}><p>ok</p></Errored>, root);",
        "render(() => <Loading fallback={<C />}><p>ok</p></Loading>, root);",
        "render(() => <Show when={flag}><C /></Show>, root); const flag = true;",
        "render(() => <div><Show when={flag}><C /></Show></div>, root); let flag = 1;",
        "render(() => <Show when={K}><C /></Show>, root); class K {}",
        "render(() => <Show when={Infinity} fallback={<C />}><p /></Show>, root);",
    ] {
        assert_eq!(with_main(main), none, "{main}");
    }
    // Controls: each runs C (the twins' guard fires in development).
    for main in [
        "render(() => <C />, root);",
        "render(() => <Show when={-1}><C /></Show>, root);",
        "render(() => <Show when={Infinity}><C /></Show>, root);",
        "render(() => <Switch><><Match when={true}><C /></Match></></Switch>, root);",
        "const flag = true; render(() => <Show when={flag}><C /></Show>, root);",
        "out: { render(() => <C />, root); break out; }",
        // A guard that throws only when it fails, and code before the root that is ordinary
        // (the ruling of 2026-12-10: it completes), each before the root.
        "if (root === null) { throw new Error('Missing root'); }\nrender(() => <C />, root);",
        "if (!root) throw new Error('no root');\nrender(() => <C />, root);",
        "const [n, setN] = createSignal(0);\nglobalThis.setup?.();\nrender(() => <C />, root);",
        "try { globalThis.boot(); } catch {}\nrender(() => <C />, root);",
        "out: { if (globalThis.x) break out; }\nrender(() => <C />, root);",
        "for (const x of [1]) { if (x) break; }\nrender(() => <C />, root);",
        // R6-F1: the callback by name.
        "const App = () => <C />; render(App, root);",
        "function App() { return <C />; } render(App, root);",
        "const App = () => <C />; createRoot(App);",
    ] {
        // `main.jsx`'s own `App` is owned as well; the rows are about `C`.
        let mut owned = with_main(main);
        owned.retain(|(path, _)| path == "/app/src/c.jsx");
        assert_eq!(owned, owned_c, "{main}");
    }
    // Review 10 of lane B, B1: an unknown `Match`, a boundary's fallback around children that
    // may throw: they may render C, which proves no render (owned is only from a proven one).
    for main in [
        "render(() => <Switch><><Match when={false}>a</Match></><Match when={globalThis.x !== 1}><C /></Match></Switch>, root);",
        "render(() => <Errored fallback={<C />}><p>{globalThis.boom()}</p></Errored>, root);",
        "render(() => <Errored fallback={<C />}><my-el /></Errored>, root);",
    ] {
        assert_eq!(with_main(main), none, "{main}");
    }
    // A name a write may rebind, or one rendered in a root the build does not reach.
    for main in [
        "let App = () => <C />; render(App, root);",
        "function App() { return <C />; } if (false) render(App, root);",
        "function App() { return <C />; } render(App, null);",
    ] {
        assert_eq!(with_main(main), none, "{main}");
    }
    // R6-F3: `@solidjs/web`'s re-exports of the control flows.
    let web = owned(&[
        c,
        (
            "/app/src/main.jsx",
            "// @ts-nocheck
import { render, Show, Switch, Match } from '@solidjs/web';
import { C } from './c.jsx';
render(() => <Show when={true}><C /></Show>, document.body);",
        ),
    ]);
    assert_eq!(web, owned_c);
    let web_never = owned(&[
        c,
        (
            "/app/src/main.jsx",
            "// @ts-nocheck
import { render, Show } from '@solidjs/web';
import { C } from './c.jsx';
render(() => <Show when={false}><C /></Show>, document.body);",
        ),
    ]);
    assert_eq!(web_never, none);
    // R6-F2: `hydrate` is a root where the page defines `_$HY` before the entry.
    let bootstrap = r#"window._$HY||(e=>{let t=e=>e&&e.hasAttribute&&(e.hasAttribute("_hk")?e:t(e.host&&e.host.nodeType?e.host:e.parentNode));["click","input"].forEach((o=>document.addEventListener(o,(o=>{if(!e.events)return;let n=o.composedPath&&o.composedPath()[0]||o.target,s=t(n);s&&!e.completed.has(s)&&e.events.push([s,o,n])}))))})(_$HY={events:[],completed:new WeakSet,r:new Proxy({},{set:(r,k,v)=>(v instanceof Promise&&v.catch(()=>{}),r[k]=v,!0)}),fe(){}});"#;
    let main = (
        "/app/src/main.jsx",
        "// @ts-nocheck
import { hydrate } from '@solidjs/web';
import { C } from './c.jsx';
hydrate(() => <C />, document.getElementById('root'));",
    );
    let page = |head: &str| {
        format!(
            r#"<!doctype html><html><head>{head}</head><body><div id="root"></div><script type="module" src="/src/main.jsx"></script></body></html>"#
        )
    };
    assert_eq!(
        owned_on_page(&page(&format!("<script>{bootstrap}</script>")), &[c, main]),
        owned_c
    );
    // Without it `hydrate` throws (`_$HY` undefined: R5-B5), and a server's HTML is not read.
    assert_eq!(owned_on_page(&page(""), &[c, main]), none);
}

/// Review 7 of lane B, FN-3: a root call inside a function the module body runs (called by
/// name, an async boot after `await`, a load listener, a timer) starts a chain where that
/// function never runs in a cleanup or a ref callback; the real entries' shapes (synkopa
/// `ui/src/main.tsx`, varro `src/webview/index.tsx`, grabient `apps/web/src/client.tsx`) copied
/// here. Runtime twins: the review's `h/cases/boot` (the guard fires).
#[test]
fn owned_components_review7_boot_functions() {
    let c = (
        "/app/src/c.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
const [v, set] = createSignal(0);
export function C() { set(1); console.log('C wrote'); return <p>{v()}</p>; }",
    );
    let main_of = |main: &str| -> &'static str {
        Box::leak(
            format!(
                "// @ts-nocheck
import {{ render }} from '@solidjs/web';
import {{ createRoot, onCleanup }} from 'solid-js';
import {{ C }} from './c.jsx';
{main}"
            )
            .into_boxed_str(),
        )
    };
    let owned_c = vec![("/app/src/c.jsx".to_owned(), "function C".to_owned())];
    let none: Vec<(String, String)> = Vec::new();
    let only_c = |mut owned: Vec<(String, String)>| {
        owned.retain(|(path, _)| path == "/app/src/c.jsx");
        owned
    };
    // Runs C under a root (the review's twins: the guard fires).
    for main in [
        "async function boot() {\n  await Promise.resolve();\n  render(() => <C />, document.getElementById('root'));\n}\nboot();",
        "function main() { render(() => <C />, document.getElementById('root')); }\nmain();",
        "const main = () => render(() => <C />, document.getElementById('root'));\nmain();",
        "window.addEventListener('load', () => render(() => <C />, document.getElementById('root')));",
        "addEventListener('DOMContentLoaded', () => { render(() => <C />, document.body); });",
        "function boot() { render(() => <C />, document.body); }\nwindow.addEventListener('load', boot, { once: true });",
        "function boot() { render(() => <C />, document.body); }\nsetTimeout(boot);",
        "function boot() { render(() => <C />, document.body); }\nqueueMicrotask(boot);",
        // A registration inside a function, called or in a cleanup: the callback runs later,
        // from the event loop (review 8: `main`'s report kept).
        "function boot() { setTimeout(() => render(() => <C />, document.body)); }\nboot();",
        "async function start() { render(() => <C />, document.body); }\nvoid start();",
        "async function boot() { await 0; render(() => <C />, document.body); }\nboot().catch((e) => console.error(e));",
        "function mount() { render(() => <C />, document.body); }\nfunction boot() { mount(); }\nboot();",
        "function boot() { createRoot(() => <C />); }\nboot();",
        // synkopa `ui/src/main.tsx`: an async boot, several awaits, the root cleared first.
        "const be = { getState: async () => ({}), on: async () => {} };
async function boot() {
  const [state] = await Promise.all([be.getState()]);
  await be.on('state', () => {});
  const root = document.getElementById('root');
  root.replaceChildren();
  render(() => <C />, root);
  const ready = Promise.resolve();
}
boot().catch(e => {
  document.body.textContent = String(e);
});",
    ] {
        assert_eq!(
            only_c(owned(&[c, ("/app/src/main.jsx", main_of(main))])),
            owned_c,
            "{main}"
        );
    }
    // Review 10 of lane B, B1 and B2: an animation frame (a hidden page never runs it), a
    // cleanup of a root nothing disposes (it never runs), a call under an unknown condition
    // (varro's `if (root) return bootstrap(root)`): nothing proves the render runs.
    for main in [
        "requestAnimationFrame(() => render(() => <C />, document.body));",
        "createRoot(() => { onCleanup(() => setTimeout(() => render(() => <C />, document.body))); });",
        // varro `src/webview/index.tsx`: exported bootstrap functions called down from the
        // module body, the render in a `try`, a cleanup returned.
        "export function bootstrap(root) {
  let dispose;
  let failed = false;
  const fail = (error) => { if (failed) return; failed = true; console.error(error); };
  try {
    root.replaceChildren();
    dispose = render(() => <C />, root);
  } catch (error) {
    fail(error);
  }
  return () => { dispose?.(); };
}
export function bootstrapWebview(root) {
  if (root) return bootstrap(root);
  console.error('Webview root element not found');
  return undefined;
}
export function startWebview(root) {
  const cleanup = bootstrapWebview(root);
  window.__cleanup = cleanup;
}
startWebview(document.getElementById('root'));",
    ] {
        assert_eq!(
            only_c(owned(&[c, ("/app/src/main.jsx", main_of(main))])),
            none,
            "{main}"
        );
    }
    // Never runs, or may run in a cleanup or a ref callback: no chain.
    for main in [
        // Never called.
        "export function main() { render(() => <C />, document.body); }",
        "function main() { render(() => <C />, document.body); }",
        // Called after a statement that always throws, or in its dead zone.
        "function main() { render(() => <C />, document.body); }\nthrow new Error('stop');\nmain();",
        "main();\nconst main = () => render(() => <C />, document.body);",
        // Also run in a cleanup, or passed on.
        "function main() { render(() => <C />, document.body); }\nmain();\ncreateRoot(() => { onCleanup(main); });",
        "function main() { render(() => <C />, document.body); }\nmain();\nglobalThis.later = main;",
        // The root itself in a cleanup or a ref callback.
        "function boot() { onCleanup(() => render(() => <C />, document.body)); }\nboot();",
        "function boot() { render(() => <div ref={(el) => render(() => <C />, el)} />, document.body); }\nboot();",
        // A function no reached call of the module body runs.
        "function mount() { render(() => <C />, document.body); }\nfunction boot() { mount(); }",
    ] {
        assert_eq!(
            only_c(owned(&[c, ("/app/src/main.jsx", main_of(main))])),
            none,
            "{main}"
        );
    }
    // An importer that runs the exported boot function in a cleanup: no chain; one that runs
    // it from a listener for an event fired once loaded: a chain.
    let with_other = |other: &'static str| {
        only_c(owned(&[
            c,
            (
                "/app/src/main.jsx",
                main_of(
                    "import './other.jsx';\nexport function main() { render(() => <C />, document.body); }\nmain();",
                ),
            ),
            ("/app/src/other.jsx", other),
        ]))
    };
    assert_eq!(
        with_other(
            "// @ts-nocheck
import { createRoot, onCleanup } from 'solid-js';
import { main } from './main.jsx';
createRoot(() => { onCleanup(() => main()); });"
        ),
        none
    );
    assert_eq!(
        with_other(
            "// @ts-nocheck
import * as M from './main.jsx';
M.main();"
        ),
        none
    );
    // Review 10 of lane B, B2: a listener for an event nothing proves when (a `.click()` in a
    // cleanup dispatches one): it may run `main` anywhere, so no chain.
    assert_eq!(
        with_other(
            "// @ts-nocheck
import { main } from './main.jsx';
document.addEventListener('click', () => main());"
        ),
        none
    );
    assert_eq!(
        with_other(
            "// @ts-nocheck
import { main } from './main.jsx';
window.addEventListener('load', () => main());"
        ),
        owned_c
    );
    // grabient `apps/web/src/client.tsx`: `hydrate` in an async start after awaits, where the
    // page defines `_$HY` first.
    let bootstrap = r#"window._$HY||(e=>{let t=e=>e&&e.hasAttribute&&(e.hasAttribute("_hk")?e:t(e.host&&e.host.nodeType?e.host:e.parentNode));["click","input"].forEach((o=>document.addEventListener(o,(o=>{if(!e.events)return;let n=o.composedPath&&o.composedPath()[0]||o.target,s=t(n);s&&!e.completed.has(s)&&e.events.push([s,o,n])}))))})(_$HY={events:[],completed:new WeakSet,r:new Proxy({},{set:(r,k,v)=>(v instanceof Promise&&v.catch(()=>{}),r[k]=v,!0)}),fe(){}});"#;
    let page = format!(
        r#"<!doctype html><html><head><script>{bootstrap}</script></head><body><script type="module" src="/src/main.jsx"></script></body></html>"#
    );
    let start = (
        "/app/src/main.jsx",
        "// @ts-nocheck
import { hydrate } from '@solidjs/web';
import { C } from './c.jsx';
async function start() {
  const lang = document.documentElement.lang;
  try {
    const response = await fetch('/catalog/' + lang);
    if (response.ok) await response.json();
  } catch {
    // English
  }
  const router = await Promise.resolve({});
  hydrate(() => <C router={router} />, document, { onError: console.error });
  setTimeout(() => {});
}
void start();",
    );
    assert_eq!(only_c(owned_on_page(&page, &[c, start])), owned_c);
}

/// Review 8 of lane B: F3, a boot function run by a function expression called in place (an
/// IIFE, arrow or `function`) or by `.then` on an intrinsic resolved promise (a microtask)
/// starts a chain (the merge base reported each: lost main reports). B6, a listener a cleanup
/// dispatches to synchronously (Chromium dev and prod print `C wrote`, no error), stays
/// reported as `main` reports it: a narrower listener rule lost `main`'s report where the
/// dispatch runs at the module's top level (the guard throws), so B6 is an issue.
#[test]
fn owned_components_review8_iife_then_and_listeners() {
    let c = (
        "/app/src/c.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
const [v, set] = createSignal(0);
export function C() { set(1); console.log('C wrote'); return <p>{v()}</p>; }",
    );
    let main_of = |main: &str| -> &'static str {
        Box::leak(
            format!(
                "// @ts-nocheck
import {{ render }} from '@solidjs/web';
import {{ createRoot, onCleanup }} from 'solid-js';
import {{ C }} from './c.jsx';
function boot() {{ render(() => <C />, document.getElementById('root')); }}
{main}"
            )
            .into_boxed_str(),
        )
    };
    let owned_c = vec![("/app/src/c.jsx".to_owned(), "function C".to_owned())];
    let none: Vec<(String, String)> = Vec::new();
    let only_c = |mut owned: Vec<(String, String)>| {
        owned.retain(|(path, _)| path == "/app/src/c.jsx");
        owned
    };
    for main in [
        // F3: the review's three lost forms.
        "(() => boot())();",
        "(function () { boot(); })();",
        "Promise.resolve().then(boot);",
        // Their spellings.
        "(function () { boot(); }());",
        "!function () { boot(); }();",
        "void (() => { boot(); })();",
        "(async () => { await 0; boot(); })();",
        "(() => (() => boot())())();",
        "Promise.resolve(1).then(() => boot());",
        "Promise.resolve('x').then(boot);",
        "Promise.resolve(null).then(boot);",
        "(() => { setTimeout(boot); })();",
        // Registered in a cleanup, or past an `await` in a component's setup: run later, from
        // the event loop or a microtask.
        "function D() { (async () => { await 0; boot(); })(); return null; }\ncreateRoot(() => <D />);",
        "function D() { setTimeout(boot); return null; }\ncreateRoot(() => <D />);",
        // Review 10 of lane B, B2: listeners for an event their global target certainly fires
        // after an eagerly loaded module ran.
        "window.addEventListener('load', boot);",
        "document.addEventListener('DOMContentLoaded', boot);",
        "window.addEventListener(`pageshow`, () => boot());",
        "addEventListener('load', boot);",
    ] {
        assert_eq!(
            only_c(owned(&[c, ("/app/src/main.jsx", main_of(main))])),
            owned_c,
            "{main}"
        );
    }
    // Review 9 of lane B, 1–3 and 7: what may not run, or may run at once, is unknown (neither
    // owned nor refuted: `main`'s answer), as the walk's invariant reads it. `.then` on a
    // receiver not proven fulfilled (review 8's spellings included), its second argument, a
    // timer the module may clear, an async function's code past a conditional `await`, an
    // event handler attribute, a function passed or exported.
    let unknown = |main: &'static str| {
        let (owned, refuted) = owned_and_refuted(&[c, ("/app/src/main.jsx", main_of(main))]);
        (only_c(owned), only_c(refuted))
    };
    for main in [
        "fetch('/x').then(boot);",
        "Promise.resolve(window.p).then(boot);",
        "const Promise = { resolve: () => ({ then: (f) => f() }) };\nPromise.resolve().then(boot);",
        "Promise.reject(new Error('offline')).then(boot, () => console.log('rejected'));",
        "Promise.reject(new Error('offline')).then(undefined, boot);",
        "Promise.resolve().then(undefined, boot);",
        "Promise.resolve({ then(f) { f(); } }).then(boot);",
        "const timer = setTimeout(boot);\nclearTimeout(timer);",
        "let timer = setInterval(() => { clearInterval(timer); boot(); }, 0);",
        "const frame = requestAnimationFrame(boot);\ncancelAnimationFrame(frame);",
        "const timer = window.setTimeout(boot);\nwindow.clearTimeout(timer);",
        "(async () => { if (window.x) await 0; boot(); })();",
        "(async () => { for (const x of [1, 2]) { boot(); await x; } })();",
        "(async () => { await using r = null; boot(); })();",
        "render(() => <button onClick={() => boot()}>Open</button>, document.getElementById('root'));",
        "render(() => <button onClick={boot}>Open</button>, document.getElementById('root'));",
        "Promise.resolve().catch(boot);",
        "Promise.resolve().finally(boot);",
        "register(boot);",
        "export { boot };",
        // Review 10 of lane B, B1 and B2: a cleanup of a root nothing disposes (it never runs),
        // a listener for an event nothing proves fired (a custom one, a click), an animation
        // frame (a hidden page never runs it).
        "createRoot(() => { onCleanup(() => { Promise.resolve().then(boot); }); });",
        "window.addEventListener('remount', boot);\nconst dispose = createRoot((d) => { onCleanup(() => window.dispatchEvent(new Event('remount'))); return d; });\ndispose();",
        "window.addEventListener('remount', boot);\nconst dispose = createRoot((d) => d);\ndispose();\nwindow.dispatchEvent(new Event('remount'));",
        "document.body.addEventListener('click', boot);",
        "requestAnimationFrame(() => boot());",
    ] {
        assert_eq!(unknown(main), (none.clone(), none.clone()), "{main}");
    }
    for main in [
        // Certain: a timer the module never clears, a microtask, a fulfilled promise, code
        // after an `await` statement, code before the first `await` where the call is.
        "setInterval(boot, 1000);",
        "queueMicrotask(boot);",
        "Promise.resolve(0).then(boot);",
        "Promise.resolve(undefined).then(boot);",
        "(async () => { const x = await 0; boot(); })();",
        "(async function () { await 0; boot(); })();",
        "(async () => { boot(); await 0; })();",
    ] {
        assert_eq!(unknown(main), (owned_c.clone(), none.clone()), "{main}");
    }
    for main in [
        // F3's limits: a generator's call runs nothing; an IIFE never reached, or called in a
        // cleanup (it runs there, where the guard stands down); a registration never reached.
        "(function* () { boot(); })();",
        "throw new Error('stop');\n(() => boot())();",
        "createRoot(() => { onCleanup(() => (() => boot())()); });",
        "throw new Error('stop');\nsetTimeout(boot);",
    ] {
        assert_eq!(
            only_c(owned(&[c, ("/app/src/main.jsx", main_of(main))])),
            none,
            "{main}"
        );
    }
}

/// Review 9 of lane B: the owned walk is monotone over `main` (the invariant in
/// `builds/owned.rs`). `Builds::owned` answers no only from its refutation allow-list (every
/// invocation in an `onCleanup` callback, in a native element's `ref` callback, or a plain call
/// at the module's top level: twins `rendered in a cleanup`, `rendered in a ref callback`,
/// `called in a ref callback` and `ownerless call` of `solid_equiv`'s `exported_components`),
/// yes only from its owned allow-list, and unknown, `main`'s answer, for every other shape:
/// here each refuted shape's near miss.
#[test]
fn owned_components_review9_refutations() {
    let c = (
        "/app/src/c.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
const [v, set] = createSignal(0);
export function C() { set(1); return <p>{v()}</p>; }",
    );
    let main_of = |main: &str| -> &'static str {
        Box::leak(
            format!(
                "// @ts-nocheck
import {{ render }} from '@solidjs/web';
import {{ createRoot, onCleanup, runWithOwner, getOwner }} from 'solid-js';
import {{ C }} from './c.jsx';
{main}"
            )
            .into_boxed_str(),
        )
    };
    let c_only = vec![("/app/src/c.jsx".to_owned(), "function C".to_owned())];
    let none: Vec<(String, String)> = Vec::new();
    let answer = |main: &'static str| {
        let (owned, refuted) = owned_and_refuted(&[c, ("/app/src/main.jsx", main_of(main))]);
        let keep = |mut list: Vec<(String, String)>| {
            list.retain(|(path, _)| path == "/app/src/c.jsx");
            list
        };
        (keep(owned), keep(refuted))
    };
    // Refuted.
    for main in [
        "C({});",
        "const dispose = createRoot((d) => { onCleanup(() => { render(() => <C />, document.body); }); return d; });\ndispose();",
        "createRoot(() => { onCleanup(() => C({})); });",
        "createRoot(() => { onCleanup(() => { (() => C({}))(); }); });",
        "createRoot(() => { onCleanup(() => { void (async () => { render(() => <C />, document.body); await 0; })(); }); });",
        "render(() => { const o = getOwner(); return <div ref={(node) => runWithOwner(o, () => { render(() => <C />, node); })} />; }, document.body);",
        "render(() => <div ref={() => C({})} />, document.body);",
        "if (false) C({});",
        "C({});\nif (false) render(() => <C />, document.body);",
    ] {
        assert_eq!(answer(main), (none.clone(), c_only.clone()), "{main}");
    }
    // Review 10 of lane B, B1 and B3: a microtask after the cleanup, past an `await`, is not in
    // the cleanup (no refutation), and the cleanup of a root nothing disposes never runs (no
    // chain): unknown.
    let main = "createRoot(() => { onCleanup(() => { void (async () => { await 0; render(() => <C />, document.body); })(); }); });";
    assert_eq!(answer(main), (none.clone(), none.clone()), "{main}");
    // Unknown: each refuted shape's near miss.
    for main in [
        // A plain call in a function, a JSX child, a root, a handler.
        "function boot() { C({}); }\nboot();",
        "render(() => <div>{C({})}</div>, document.body);",
        "render(() => C({}), document.body);",
        "render(() => <button onClick={() => C({})} />, document.body);",
        // A cleanup's function not written in place, a cleanup of another name, a timer or
        // promise registered in a cleanup (later, not in it), a component's `ref`.
        "const f = () => render(() => <C />, document.body);\ncreateRoot(() => { onCleanup(f); });",
        "const onCleanup2 = (f) => f();\ncreateRoot(() => { onCleanup2(() => render(() => <C />, document.body)); });",
        "createRoot(() => { onCleanup(() => { (async () => { if (window.x) await 0; render(() => <C />, document.body); })(); }); });",
        "createRoot(() => { onCleanup(() => setTimeout(() => { clearTimeout(0); C({}); })); });",
        "render(() => <C ref={() => C({})} />, document.body);",
        // Refuted once, rendered otherwise.
        "C({});\nfunction boot() { C({}); }\nwindow.boot = boot;",
        "C({});\nexport const D = C;",
    ] {
        assert_eq!(answer(main), (none.clone(), none.clone()), "{main}");
    }
    // A test's program may render it owned: never refuted where a test module imports it.
    let (owned, refuted) = owned_and_refuted(&[
        c,
        ("/app/src/main.jsx", main_of("C({});")),
        (
            "/app/src/c.test.jsx",
            "// @ts-nocheck\nimport { render } from '@solidjs/web';\nimport { C } from './c.jsx';\nrender(() => <C />, document.body);",
        ),
    ]);
    assert!(
        owned.is_empty() && refuted.is_empty(),
        "{owned:?} {refuted:?}"
    );
}

/// Review 9 of lane B: a published package's component (its `package.json` declares `exports`,
/// `main`, `module`, `browser` or `bin`) may be rendered owned by a consumer outside the
/// project: never refuted, whatever the project's own code does with it.
#[test]
fn owned_refutes_nothing_a_package_publishes_review9() {
    let c = "// @ts-nocheck
import { createSignal } from 'solid-js';
const [v, set] = createSignal(0);
export function C() { set(1); return <p>{v()}</p>; }";
    for (package, refuted) in [
        (SPA_PACKAGE, true),
        (
            r#"{ "name": "ui", "exports": "./src/c.jsx", "scripts": { "dev": "vite" }, "dependencies": { "solid-js": "2.0.4" } }"#,
            false,
        ),
        (
            r#"{ "name": "ui", "main": "./src/c.jsx", "scripts": { "dev": "vite" }, "dependencies": { "solid-js": "2.0.4" } }"#,
            false,
        ),
    ] {
        let project = load(
            &[
                ("/app/src/c.jsx", c),
                (
                    "/app/src/main.jsx",
                    "// @ts-nocheck\nimport { C } from './c.jsx';\nC({});",
                ),
                (
                    "/app/vite.config.js",
                    "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };",
                ),
            ],
            &[
                ("/app/package.json", package),
                (
                    "/app/index.html",
                    r#"<!doctype html><html><body><script type="module" src="/src/main.jsx"></script></body></html>"#,
                ),
            ],
        );
        let file = id(&project, "/app/src/c.jsx");
        assert_eq!(
            !project.builds().refuted_in(file).is_empty(),
            refuted,
            "{package}"
        );
    }
}

/// Review 5 of lane B, R5-F2 and R5-F3: a module only a `lazy` wrapper loads is a client
/// build's module where the owned walk proves the wrapper rendered from a root (its
/// `import()` runs as it renders); an anonymous `export default` component is owned as a
/// named one is.
#[test]
fn owned_lazy_loads_and_anonymous_defaults_r5() {
    let main = |body: &str| {
        format!(
            "// @ts-nocheck
import {{ render }} from '@solidjs/web';
import {{ lazy, Loading }} from 'solid-js';
{body}"
        )
    };
    let counter = "// @ts-nocheck
import { createSignal } from 'solid-js';
export function C() { const [n, setN] = createSignal(0); setN(1); return <p>{n()}</p>; }
export default () => { const [n, setN] = createSignal(0); setN(1); return <p>{n()}</p>; };";
    for (body, loads) in [
        (
            "const L = lazy(() => import('./c.jsx'), { export: 'C' });\nrender(() => <Loading fallback={null}><L /></Loading>, document.body);",
            true,
        ),
        (
            "const L = lazy(() => import('./c.jsx'));\nrender(() => <div><L /></div>, document.body);",
            true,
        ),
        // Never rendered: never loaded.
        (
            "const L = lazy(() => import('./c.jsx'));\nrender(() => <div>{false && <L />}</div>, document.body);",
            false,
        ),
        // Not rendered by a tag (a plain call: unowned).
        (
            "const L = lazy(() => import('./c.jsx'));\nrender(() => <div>{L()}</div>, document.body);",
            false,
        ),
    ] {
        let main = main(body);
        let mut all: Vec<(&str, &str)> = vec![
            ("/app/src/c.jsx", counter),
            ("/app/src/main.jsx", &main),
            (
                "/app/vite.config.js",
                "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };",
            ),
        ];
        all.dedup();
        let project = load(
            &all,
            &[
                ("/app/package.json", SPA_PACKAGE),
                (
                    "/app/index.html",
                    r#"<!doctype html><html><body><script type="module" src="/src/main.jsx"></script></body></html>"#,
                ),
            ],
        );
        assert_eq!(loaded(&project, "/app/src/c.jsx").0, loads, "{body}");
    }
    // The anonymous default, rendered: owned.
    assert_eq!(
        owned(&[
            (
                "/app/src/c.jsx",
                "// @ts-nocheck
import { createSignal } from 'solid-js';
export default () => { const [n, setN] = createSignal(0); setN(1); return <p>{n()}</p>; };"
            ),
            (
                "/app/src/main.jsx",
                "// @ts-nocheck
import { render } from '@solidjs/web';
import C from './c.jsx';
render(() => <C />, document.body);"
            ),
        ]),
        vec![("/app/src/c.jsx".to_owned(), "".to_owned())]
    );
}

/// Review 5 of lane B, R5-B6: a page's module script inside a `<template>` or a `<noscript>`
/// is bundled and never runs (`solid_html::page::running_module_script_sources`, Chromium's
/// answer in `solid_equiv`'s `page_scripts`): no client entry.
#[test]
fn inert_page_scripts_are_no_client_entries_r5_b6() {
    for (html, loads) in [
        (
            r#"<!doctype html><html><body><script type="module" src="/src/main.jsx"></script></body></html>"#,
            true,
        ),
        (
            r#"<!doctype html><html><body><template><script type="module" src="/src/main.jsx"></script></template></body></html>"#,
            false,
        ),
        (
            r#"<!doctype html><html><body><noscript><script type="module" src="/src/main.jsx"></script></noscript></body></html>"#,
            false,
        ),
    ] {
        let project = load(
            &[
                ("/app/src/main.jsx", "// @ts-nocheck\nexport const x = 1;"),
                (
                    "/app/vite.config.js",
                    "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };",
                ),
            ],
            &[
                ("/app/package.json", SPA_PACKAGE),
                ("/app/index.html", html),
            ],
        );
        assert_eq!(loaded(&project, "/app/src/main.jsx").0, loads, "{html}");
    }
}

/// Review 10 of lane B, B1 to B4 and B8: the invariant per fact. Each "affirmative-looking but
/// unproved" shape answers as `main` does (neither owned nor refuted: unknown), each control
/// keeps its proof.
#[test]
fn owned_components_review10_invariants() {
    let c = (
        "/app/src/c.jsx",
        "// @ts-nocheck
import { createSignal } from 'solid-js';
const [v, set] = createSignal(0);
export function C() { set(1); return <p>{v()}</p>; }",
    );
    let main_of = |main: &str| -> &'static str {
        Box::leak(
            format!(
                "// @ts-nocheck
import {{ render }} from '@solidjs/web';
import {{ Show, For, Switch, Match, createRoot, onCleanup }} from 'solid-js';
import {{ C }} from './c.jsx';
{main}"
            )
            .into_boxed_str(),
        )
    };
    let c_only = vec![("/app/src/c.jsx".to_owned(), "function C".to_owned())];
    let none: Vec<(String, String)> = Vec::new();
    let keep = |mut list: Components| {
        list.retain(|(path, _)| path == "/app/src/c.jsx");
        list
    };
    let answer = |main: &'static str| {
        let (owned, refuted) = owned_and_refuted(&[c, ("/app/src/main.jsx", main_of(main))]);
        (keep(owned), keep(refuted))
    };
    // B1: a path to the root no positive evidence proves reached (an empty loop, an unentered
    // `catch`, an unknown or relational test, a preceding `return`, a throwing argument or
    // statement, an unknown slot, a `switch` case, a loop body, an optional call's argument, a
    // conditional `break` out of the block).
    for main in [
        "for (const item of []) render(() => <C />, document.body);",
        "try {} catch (error) { render(() => <C />, document.body); }",
        "if (globalThis.x) render(() => <C />, document.body);",
        "if (globalThis.x > 2) render(() => <C />, document.body);",
        "function mount() { if (globalThis.x) return; render(() => <C />, document.body); }\nmount();",
        "function getMount() { throw new Error('no mount'); }\ntry { render(() => <C />, getMount()); } catch {}",
        "const getMount = () => { throw new Error('no mount'); };\ntry { getMount(); render(() => <C />, document.body); } catch {}",
        "render(() => <Show when={globalThis.x > 2}><C /></Show>, document.body);",
        "render(() => <For each={globalThis.xs}>{() => <C />}</For>, document.body);",
        "render(() => <Switch><Match when={globalThis.x}><p /></Match><Match when={true}><C /></Match></Switch>, document.body);",
        "render(() => <Switch fallback={<C />}><Match when={globalThis.x}><p /></Match></Switch>, document.body);",
        "switch (globalThis.x) { case 1: render(() => <C />, document.body); }",
        "while (globalThis.x) { render(() => <C />, document.body); break; }",
        "globalThis.x?.(render(() => <C />, document.body));",
        "out: { if (globalThis.x) break out; render(() => <C />, document.body); }",
    ] {
        assert_eq!(answer(main).0, none, "{main}");
    }
    // B2: a registration nothing proves runs its callback later (an object of the module's, an
    // event its target never fires, a handle that flows anywhere, an animation frame, a
    // listener a signal may remove, one registered past a top-level `await`).
    for main in [
        "const bus = { addEventListener() {} };\nbus.addEventListener('load', () => render(() => <C />, document.body));",
        "window.addEventListener('never-fired', () => render(() => <C />, document.body));",
        "document.addEventListener('load', () => render(() => <C />, document.body));",
        "document.body.addEventListener('click', () => render(() => <C />, document.body));",
        "const t = setTimeout(() => render(() => <C />, document.body));\nwindow['clearTimeout'](t);",
        "globalThis.stop(setTimeout(() => render(() => <C />, document.body)));",
        "export const handle = setTimeout(() => render(() => <C />, document.body));",
        "requestAnimationFrame(() => render(() => <C />, document.body));",
        "window.addEventListener('load', () => render(() => <C />, document.body), { signal: globalThis.s });",
        "await 0;\nwindow.addEventListener('load', () => render(() => <C />, document.body));",
    ] {
        assert_eq!(answer(main).0, none, "{main}");
    }
    // Controls: each proven reached.
    for main in [
        "render(() => <C />, document.body);",
        "if (true) render(() => <C />, document.body);",
        "const root = document.getElementById('root');\nif (root) render(() => <C />, root);",
        "const root = document.getElementById('root');\nif (!root) throw new Error('no root');\nrender(() => <C />, root);",
        "render(() => <Show when={true}><C /></Show>, document.body);",
        "render(() => <Switch><Match when={false}><p /></Match><Match when={true}><C /></Match></Switch>, document.body);",
        "render(() => <Switch fallback={<C />}><Match when={false}><p /></Match></Switch>, document.body);",
        "setTimeout(() => render(() => <C />, document.body));",
        "queueMicrotask(() => render(() => <C />, document.body));",
        "window.addEventListener('load', () => render(() => <C />, document.body));",
        "document.addEventListener('DOMContentLoaded', () => render(() => <C />, document.body), { once: true });",
        "function getMount() { return document.body; }\ntry { render(() => <C />, getMount()); } catch {}",
        "try { globalThis.boot(); } catch {}\nrender(() => <C />, document.body);",
    ] {
        assert_eq!(answer(main).0, c_only, "{main}");
    }
    // B2: a `load` listener of a module the page loads by `import()` (perhaps after the event),
    // or of an `async` module script.
    let late = (
        "/app/src/late.jsx",
        "// @ts-nocheck
import { render } from '@solidjs/web';
import { C } from './c.jsx';
window.addEventListener('load', () => render(() => <C />, document.body));",
    );
    let (owned, _) = owned_and_refuted(&[c, late, ("/app/src/main.jsx", "import('./late.jsx');")]);
    assert_eq!(keep(owned), none, "a lazy module's listener");
    let (owned, _) = owned_and_refuted(&[c, late, ("/app/src/main.jsx", "import './late.jsx';")]);
    assert_eq!(keep(owned), c_only, "control: an eager module's listener");
    let (owned, _) = answers_on_page(
        r#"<!doctype html><html><body><script type="module" async src="/src/late.jsx"></script></body></html>"#,
        &[c, late],
        &[],
    );
    assert_eq!(keep(owned), none, "an async module script's listener");
    // B3: no refutation past an `await` of a cleanup or a ref callback.
    for main in [
        "createRoot(() => { onCleanup(async () => { await 0; C({}); }); });",
        "render(() => <div ref={async (el) => { await 0; C({}); }} />, document.body);",
        "createRoot(() => { onCleanup(async () => { await 0; render(() => <C />, document.body); }); });",
    ] {
        assert_eq!(answer(main), (none.clone(), none.clone()), "{main}");
    }
    assert_eq!(
        answer("createRoot(() => { onCleanup(() => C({})); });"),
        (none.clone(), c_only.clone()),
        "control: written in place in the cleanup"
    );
    // B4: a consumer the walk does not read whole: a script that is no file of the walk, an
    // inline module, another HTML page, a test module (through a barrel too).
    let plain = ("/app/src/main.jsx", main_of("C({});"));
    let page = |scripts: &str| -> String {
        format!(
            r#"<!doctype html><html><body><script type="module" src="/src/main.jsx"></script>{scripts}</body></html>"#
        )
    };
    for (name, html, disk) in [
        (
            "a script no file of the walk",
            page(r#"<script type="module" src="/src/extra.mjs"></script>"#),
            vec![(
                "/app/src/extra.mjs",
                "import { C } from './c.jsx';\nC({});\n",
            )],
        ),
        (
            "an inline module",
            page(r#"<script type="module">import('/src/c.jsx');</script>"#),
            vec![],
        ),
        (
            "a classic script",
            page(r#"<script src="/legacy.js"></script>"#),
            vec![],
        ),
        (
            "an unknown script type",
            page(r#"<script type="text/x-later" src="/src/c.jsx"></script>"#),
            vec![],
        ),
        (
            "another HTML page",
            page(""),
            vec![(
                "/app/other.html",
                r#"<script type="module" src="/src/other.jsx"></script>"#,
            )],
        ),
    ] {
        let (_, refuted) = answers_on_page(&html, &[c, plain], &disk);
        assert_eq!(keep(refuted), none, "{name}");
    }
    let (_, refuted) = answers_on_page(&page(""), &[c, plain], &[]);
    assert_eq!(
        keep(refuted),
        c_only,
        "control: the page's one module script"
    );
    let (_, refuted) = owned_and_refuted(&[
        c,
        plain,
        ("/app/src/barrel.js", "export { C } from './c.jsx';"),
        (
            "/app/src/c.test.jsx",
            "// @ts-nocheck\nimport { render } from '@solidjs/web';\nimport { C } from './barrel.js';\nrender(() => <C />, document.body);",
        ),
    ]);
    assert_eq!(keep(refuted), none, "a test module through a barrel");
    // B8: a Babel configuration may compile the app: neither proof.
    for (name, file) in [
        ("babel.config.cjs", "/app/babel.config.cjs"),
        (".babelrc", "/app/.babelrc"),
        ("above", "/babel.config.json"),
    ] {
        for main in ["render(() => <C />, document.body);", "C({});"] {
            let (owned, refuted) = answers_on_page(
                r#"<!doctype html><html><body><script type="module" src="/src/main.jsx"></script></body></html>"#,
                &[c, ("/app/src/main.jsx", main_of(main))],
                &[(file, "module.exports = { presets: ['solid'] };\n")],
            );
            assert_eq!(
                (keep(owned), keep(refuted)),
                (none.clone(), none.clone()),
                "{name}: {main}"
            );
        }
    }
}
