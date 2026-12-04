//! The build fact (`solid_project::builds`): which builds load each module, from a Vite app's
//! `index.html` and the SSR entries its config names (Solid 2's server renderers called there),
//! over the imports every bundler keeps; and the two rules that ask it
//! (`solid/no-single-arg-create-effect`, `solid/no-module-scope-reactive-primitive`) reporting
//! only where it proves the build.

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

const SSR_PACKAGE: &str =
    r#"{ "type": "module", "dependencies": { "solid-js": "2.0.4", "@solidjs/web": "2.0.4" } }"#;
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
    // A `sideEffects` field, no `package.json`, no `index.html` and a config built in a
    // function: nothing proven.
    let function_config = "export default defineConfig(({ command }) => ({ build: { ssr: 'src/entry-server.jsx' } }));";
    for (config, disk) in [
        (
            SSR_CONFIG,
            vec![
                ("/ssr/package.json", r#"{ "sideEffects": false }"#),
                ("/ssr/index.html", SSR_HTML),
            ],
        ),
        (SSR_CONFIG, vec![("/ssr/index.html", SSR_HTML)]),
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
const SPA_PACKAGE: &str = r#"{ "dependencies": { "solid-js": "2.0.4" } }"#;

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
