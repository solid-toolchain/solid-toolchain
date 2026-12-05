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
export function App(props) {
  createEffect(() => console.log('app'));
  return <main><Greeting who={props.who} /><Counter /><button onClick={() => save(1)}>s</button></main>;
}",
        ),
        (
            "/ssr/src/lib/client-only.js",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
export function track() { createEffect(() => document.title); }",
        ),
        (
            "/ssr/src/lib/server-only.js",
            "// @ts-nocheck
import { createEffect } from 'solid-js';
export function logRequest() { createEffect(() => 1); }",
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
export function Counter() { const [c] = createSignal(0); createEffect(() => c()); return <b>{c()}</b>; }",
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
        vec!["createEffect(() => console.log('app'))"]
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
            vec!["createEffect(() => console.log('app'))"]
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
/// `vite-ignore`; a `<template>`'s and a `<noscript>`'s scripts are (Vite hoists them).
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
        ("/p1/src/tpl.js", true),
        ("/p1/src/nos.js", true),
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
    let legacy = "// @ts-nocheck\nimport { createEffect } from 'solid-js';\nglobalThis.__legacy = 1;\ncreateEffect(() => 0);\n";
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
            "{ solid: { staticMarker: '@once' } }",
            "{ solid: { builtIns: [] } }",
            "{ solid: { moduleName: './r', generate: 'universal' } }",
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

/// #210: the walk reads nothing a live session does not watch. Ignore files only inside the
/// repository (not `.git/info/exclude`, the global one, nor one above it), no linked config or
/// ignore file, the plugin installed inside the repository: each refuses where it alone would
/// have hidden a second app or held what is read.
#[test]
fn the_walk_reads_only_what_a_live_session_watches() {
    use solid_project::builds::compile::root_compile;
    const CONFIG: &str =
        "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };\n";
    const PLUGIN: &str = r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#;
    let base = std::env::temp_dir().join(format!("solid-live-walk-{}", std::process::id()));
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
    let app = |extra: &[(&'static str, &'static str)]| {
        let mut files = vec![
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("vite.config.js", CONFIG),
            ("node_modules/@solidjs/vite-plugin/package.json", PLUGIN),
        ];
        files.extend_from_slice(extra);
        files
    };
    assert!(root_compile(&project("plain", &app(&[]))).is_some());
    // A second app the repository's `.gitignore` hides: still attested.
    let ignored = project(
        "ignored",
        &app(&[
            (".gitignore", "web/\n"),
            ("web/vite.config.ts", "export default {};\n"),
        ]),
    );
    assert!(root_compile(&ignored).is_some());
    // The same, hidden by `.git/info/exclude`, or by an ignore file above the repository.
    let excluded = project(
        "excluded",
        &app(&[
            (".git/info/exclude", "web/\n"),
            ("web/vite.config.ts", "export default {};\n"),
        ]),
    );
    assert_eq!(root_compile(&excluded), None);
    let above = project(
        "above",
        &[
            (".gitignore", "web/\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            ("repo/vite.config.js", CONFIG),
            (
                "repo/node_modules/@solidjs/vite-plugin/package.json",
                PLUGIN,
            ),
            ("repo/web/vite.config.ts", "export default {};\n"),
        ],
    );
    assert_eq!(root_compile(&above.join("repo")), None);
    // The plugin installed above the repository only.
    let outside = project(
        "plugin-outside",
        &[
            ("node_modules/@solidjs/vite-plugin/package.json", PLUGIN),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            ("repo/vite.config.js", CONFIG),
        ],
    );
    assert_eq!(root_compile(&outside.join("repo")), None);
    // A linked config, manifest or ignore file.
    let shared = project(
        "shared",
        &[
            ("vite.config.js", CONFIG),
            ("ignore", "web/\n"),
            ("package.json", "{}"),
        ],
    );
    for (name, link, target) in [
        ("linked-config", "vite.config.js", "vite.config.js"),
        ("linked-manifest", "package.json", "package.json"),
        ("linked-ignore", "web/.gitignore", "ignore"),
    ] {
        let mut files = vec![
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("node_modules/@solidjs/vite-plugin/package.json", PLUGIN),
        ];
        if link != "vite.config.js" {
            files.push(("vite.config.js", CONFIG));
        }
        let dir = project(name, &files);
        std::fs::create_dir_all(dir.join(link).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(shared.join(target), dir.join(link)).unwrap();
        assert_eq!(root_compile(&dir), None, "{name}");
    }
    std::fs::remove_dir_all(&base).unwrap();
}

/// #210: which events may move what the root's Vite config proves (`builds::live::Inputs`),
/// for a root inside its repository: the repository's second app, configs and manifests above
/// the root, the plugin installed, the root moved; not a gitignored build's output, nor
/// `node_modules` or `.git` otherwise.
#[test]
fn a_live_session_hears_what_the_walk_reads() {
    use solid_project::builds::live::{Change, Inputs};
    let base = std::env::temp_dir().join(format!("solid-live-inputs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let write = |path: &str, text: &str| {
        let path = base.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("repo/.git/HEAD", "ref: refs/heads/main\n");
    write("repo/.gitignore", "target/\ndist\n");
    write("repo/app/vite.config.js", "export default {};\n");
    write("repo/app/src/App.jsx", "export const A = 1;\n");
    write("repo/target/debug/out.js", "import 'vite';\n");
    write("repo/app/dist/assets/index.js", "import 'vite';\n");
    write("repo/docs/build.mjs", "import { build } from 'vite';\n");
    write("repo/docs/notes.mjs", "export const a = 1;\n");
    std::fs::create_dir_all(base.join("repo/web")).unwrap();
    std::fs::create_dir_all(base.join("repo/target/debug/deps")).unwrap();
    let base = std::fs::canonicalize(&base).unwrap();
    let at = |path: &str| base.join(path);
    let mut inputs = Inputs::new(&at("repo/app"));
    // The repository whole, each directory above it alone.
    assert_eq!(inputs.whole(), at("repo"));
    assert_eq!(inputs.above()[0], base);
    assert!(!inputs.stale());
    // What lies above, stamped: a manifest written there moves it, a file of no interest
    // does not.
    let stamp = inputs.stamp_above();
    std::fs::write(at("notes.txt"), "x").unwrap();
    assert_eq!(inputs.stamp_above(), stamp);
    std::fs::write(at("package.json"), "{}").unwrap();
    assert_ne!(inputs.stamp_above(), stamp);
    let mut moves = |path: &str, change: Change| inputs.moves(&at(path), change);
    // Beside the root: a second app, a directory moved in, a code file naming Vite.
    assert!(moves("repo/web/vite.config.ts", Change::Created));
    assert!(moves("repo/web", Change::Created));
    assert!(moves("repo/docs/build.mjs", Change::Written));
    assert!(!moves("repo/docs/notes.mjs", Change::Written));
    assert!(moves("repo/other.gitignore.d/.gitignore", Change::Written));
    assert!(moves("repo/web.v2", Change::Removed { folder: true }));
    assert!(moves("repo/gone", Change::Renamed));
    assert!(!moves("repo/gone.txt", Change::Removed { folder: false }));
    // In the root, the same.
    assert!(moves("repo/app/src/vite.config.ts", Change::Created));
    assert!(moves("repo/app/package.json", Change::Written));
    assert!(!moves("repo/app/src/App.jsx", Change::Written));
    // A gitignored directory: neither its code, nor its directories, nor a config in it.
    assert!(!moves("repo/target/debug/out.js", Change::Written));
    assert!(!moves("repo/target/debug/deps", Change::Created));
    assert!(!moves("repo/target/vite.config.ts", Change::Created));
    assert!(!moves("repo/app/dist/assets/index.js", Change::Created));
    // Above the root: its configs, manifests, markers, repository; nothing deeper.
    assert!(moves("repo/package.json", Change::Written));
    assert!(moves("repo/pnpm-workspace.yaml", Change::Created));
    assert!(moves("package.json", Change::Written));
    assert!(moves("vite.config.ts", Change::Created));
    assert!(moves(".git", Change::Created));
    assert!(moves("repo/.npmrc", Change::Written));
    assert!(!moves("notes.txt", Change::Written));
    assert!(!moves("elsewhere/vite.config.ts", Change::Created));
    // The plugin Node resolves, installed again (npm, pnpm's link to another version).
    assert!(moves(
        "repo/app/node_modules/@solidjs/vite-plugin/package.json",
        Change::Written
    ));
    assert!(moves(
        "repo/node_modules/@solidjs/vite-plugin",
        Change::Renamed
    ));
    assert!(moves(
        "repo/app/node_modules",
        Change::Removed { folder: true }
    ));
    assert!(moves(
        "repo/app/node_modules/.pnpm/@solidjs+vite-plugin@3.1.0/node_modules/@solidjs/vite-plugin/package.json",
        Change::Created
    ));
    assert!(!moves(
        "repo/app/node_modules/react/index.js",
        Change::Written
    ));
    assert!(!moves(
        "node_modules/@solidjs/vite-plugin/package.json",
        Change::Written
    ));
    // Inside a `.git`: neither the repository's exclude file nor its objects.
    assert!(!moves("repo/.git/info/exclude", Change::Written));
    assert!(!moves("repo/.git/index", Change::Written));
    // The root, or a directory above it, moved.
    assert!(moves("repo/app", Change::Renamed));
    assert!(moves("repo", Change::Removed { folder: true }));
    // Events dropped.
    assert!(moves("", Change::Rescan));
    // An ignore file moved: what was hidden is decided again.
    std::fs::write(at("repo/.gitignore"), "dist\n").unwrap();
    assert!(inputs.moves(&at("repo/.gitignore"), Change::Written));
    assert!(inputs.moves(&at("repo/target/vite.config.ts"), Change::Created));
    // A project with no Vite config, or a workspace's package: nothing can be proven, and the
    // root alone is watched whole.
    assert_eq!(Inputs::new(&at("repo/docs")).whole(), at("repo/docs"));
    std::fs::write(at("repo/pnpm-workspace.yaml"), "packages: ['app']\n").unwrap();
    assert!(inputs.stale());
    assert_eq!(Inputs::new(&at("repo/app")).whole(), at("repo/app"));
    std::fs::remove_file(at("repo/pnpm-workspace.yaml")).unwrap();
    assert!(!inputs.stale());
    // A repository created between the root and the one read: the inputs are made again.
    std::fs::create_dir_all(at("repo/app/.git")).unwrap();
    assert!(inputs.stale());
    std::fs::remove_dir_all(&base).unwrap();
}
