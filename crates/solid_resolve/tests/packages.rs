//! `Packages`: node_modules packages summarized lazily (bounded to what project files import,
//! transitively through re-exports), `.d.ts`-only packages opaque, the (path, version) cache,
//! pruning; and the end-to-end monorepo: `solid/no-accessor-as-prop` across a workspace package
//! and a published package.

mod support;

use solid_project::config::Config;
use solid_project::{ExportKind, Imported, Project, Resolved};
use solid_resolve::{NodeResolver, Packages, ResolveOptions, Source};
use support::Fixture;

fn load(fixture: &Fixture) -> (Project<NodeResolver>, Packages) {
    // The fixture is the workspace, as `solid-check` gives its root (the coverage fact).
    let resolver = NodeResolver::default().with_workspace(vec![fixture.root.clone()]);
    let mut project = Project::with_checks(resolver, Config::default().checks());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut packages = Packages::new();
    let files: Vec<_> = project.graph().files().collect();
    packages.load(&mut project, files, |_| Source::Library);
    (project, packages)
}

fn resolve(
    project: &Project<NodeResolver>,
    fixture: &Fixture,
    importer: &str,
    specifier: &str,
    name: &str,
) -> Resolved {
    let file = project.graph().file(&fixture.path(importer)).unwrap();
    project.resolve_import(file, specifier, &Imported::Name(name.to_owned()))
}

fn rules(project: &Project<NodeResolver>, fixture: &Fixture, file: &str) -> Vec<String> {
    let file = project.graph().file(&fixture.path(file)).unwrap();
    project
        .diagnostics(file)
        .into_iter()
        .map(|diagnostic| diagnostic.code.to_string())
        .collect()
}

fn packages_fixture() -> Fixture {
    Fixture::new(&[
        (
            "src/app.tsx",
            r#"import { count, Button } from "sig"; import type { T } from "typed-only"; import { x } from "typed";
               export const App = () => <div data-class={count}><Button /></div>;"#,
        ),
        // A Solid package publishing its sources under `solid`, installed pnpm-style.
        ("node_modules/sig", "@link .pnpm/sig@1.0.0/node_modules/sig"),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/package.json",
            r#"{ "name": "sig", "version": "1.0.0", "exports": { ".": { "solid": "./src/index.js", "default": "./dist/index.js" } } }"#,
        ),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/index.js",
            r#"import { helper } from "./helper.js"; export { count } from "./state.js"; export * from "./ui.jsx"; helper();"#,
        ),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/state.js",
            r#"import { createSignal } from "solid-js"; export const [count, setCount] = createSignal(0);"#,
        ),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/ui.jsx",
            r#"export const Button = (props) => <button>{props.children}</button>;"#,
        ),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/helper.js",
            "export function helper() {}",
        ),
        // Types only.
        (
            "node_modules/typed/package.json",
            r#"{ "name": "typed", "version": "2.0.0", "types": "./index.d.ts" }"#,
        ),
        (
            "node_modules/typed/index.d.ts",
            "export declare const x: number;",
        ),
        (
            "node_modules/typed-only/package.json",
            r#"{ "name": "typed-only", "main": "./index.js" }"#,
        ),
        ("node_modules/typed-only/index.js", "export const T = 1;"),
    ])
}

#[test]
fn packages_are_summarized_through_their_reexports() {
    let fixture = packages_fixture();
    let (project, packages) = load(&fixture);
    let app = "src/app.tsx";
    let real = "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src";
    match resolve(&project, &fixture, app, "sig", "count") {
        Resolved::Export { file, kind, .. } => {
            assert_eq!(kind, ExportKind::Signal);
            assert_eq!(
                project.graph().path(file).unwrap(),
                fixture.path(&format!("{real}/state.js"))
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        resolve(&project, &fixture, app, "sig", "Button").kind(),
        Some(ExportKind::Component)
    );
    // A `.d.ts`: opaque.
    assert!(matches!(
        resolve(&project, &fixture, app, "typed", "x"),
        Resolved::Opaque(_)
    ));
    // Loaded: the entry, what it re-exports, and the declaration file; not the entry's plain
    // import (`helper.js`), not the type-only import's package.
    let mut loaded: Vec<String> = project
        .graph()
        .files()
        .map(|file| project.graph().path(file).unwrap().to_owned())
        .filter(|path| packages.is_library(path))
        .map(|path| path.rsplit("node_modules/").next().unwrap().to_owned())
        .collect();
    loaded.sort();
    assert_eq!(
        loaded,
        [
            "sig/src/index.js",
            "sig/src/state.js",
            "sig/src/ui.jsx",
            "typed/index.d.ts"
        ]
    );
    // Libraries carry no checks.
    let entry = project
        .graph()
        .file(&fixture.path(&format!("{real}/index.js")))
        .unwrap();
    assert!(project.diagnostics(entry).is_empty() && project.analysis(entry).is_none());
    // The cross-module rule sees through the package.
    assert_eq!(
        rules(&project, &fixture, app),
        ["solid/no-accessor-as-prop"]
    );
}

#[test]
fn packages_off_keeps_them_external() {
    let fixture = packages_fixture();
    let mut project = Project::with_checks(
        NodeResolver::new(ResolveOptions {
            packages: false,
            ..ResolveOptions::default()
        }),
        Config::default().checks(),
    );
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut packages = Packages::new();
    let files: Vec<_> = project.graph().files().collect();
    assert!(
        packages
            .load(&mut project, files, |_| Source::Library)
            .is_empty()
    );
    assert!(matches!(
        resolve(&project, &fixture, "src/app.tsx", "sig", "count"),
        Resolved::External { .. }
    ));
    assert!(rules(&project, &fixture, "src/app.tsx").is_empty());
}

#[test]
fn prune_and_the_version_cache() {
    let fixture = packages_fixture();
    let (mut project, mut packages) = load(&fixture);
    assert_eq!(packages.len(), 4);
    // The importer stops importing the package: its modules go.
    let app = fixture.path("src/app.tsx");
    project.update(&app, "export const App = () => <div />;");
    packages.prune(&mut project);
    assert_eq!(packages.len(), 0);
    assert_eq!(project.graph().len(), 1);
    // Imported again with its files gone from disk: the same version comes from the cache.
    for file in ["index.js", "state.js", "ui.jsx"] {
        fixture.remove(&format!(
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/{file}"
        ));
    }
    project.update(
        &app,
        r#"import { count } from "sig"; export const A = () => <div data-title={count} />;"#,
    );
    let file = project.graph().file(&app).unwrap();
    packages.load(&mut project, [file], |_| Source::Library);
    assert_eq!(packages.len(), 3);
    assert_eq!(
        rules(&project, &fixture, "src/app.tsx"),
        ["solid/no-accessor-as-prop"]
    );
}

/// The end-to-end monorepo: an app importing a workspace package (linked into its
/// `node_modules`, `exports` pointing at an unbuilt `dist/`) whose barrel re-exports a signal.
#[test]
fn no_accessor_as_prop_across_a_workspace_package() {
    let fixture = Fixture::new(&[
        ("package.json", r#"{ "name": "root", "private": true }"#),
        ("pnpm-workspace.yaml", "packages: ['apps/*', 'packages/*']"),
        (
            "apps/web/package.json",
            r#"{ "name": "web", "dependencies": { "@ws/state": "workspace:*" } }"#,
        ),
        (
            "apps/web/tsconfig.json",
            r#"{ "compilerOptions": { "jsx": "preserve", "paths": { "~/*": ["./src/*"] } }, "include": ["src"] }"#,
        ),
        (
            "apps/web/node_modules/@ws/state",
            "@link ../../../../packages/state",
        ),
        (
            "apps/web/src/app.tsx",
            r#"import { count, theme } from "@ws/state"; import { Title } from "~/title";
               export const App = () => <div data-class={count}><Title /></div>;"#,
        ),
        (
            "apps/web/src/title.tsx",
            "export const Title = () => <h1 />;",
        ),
        (
            "packages/state/package.json",
            r#"{ "name": "@ws/state", "exports": { ".": { "types": "./dist/index.d.ts", "import": "./dist/index.js" } } }"#,
        ),
        (
            "packages/state/src/index.ts",
            r#"export * from "./signals"; export { theme } from "./theme.js";"#,
        ),
        (
            "packages/state/src/signals.ts",
            r#"import { createSignal } from "solid-js"; export const [count, setCount] = createSignal(0);"#,
        ),
        (
            "packages/state/src/theme.ts",
            r#"export const theme = "dark";"#,
        ),
    ]);
    // A host checking `apps/web` alone: the workspace package is outside it, so it is loaded
    // as a library (summarized, not checked).
    // The fixture is the workspace, as `solid-check` gives its root (the coverage fact).
    let resolver = NodeResolver::default().with_workspace(vec![fixture.root.clone()]);
    let mut project = Project::with_checks(resolver, Config::default().checks());
    let sources: Vec<_> = fixture
        .sources()
        .into_iter()
        .filter(|(path, _)| path.starts_with(&fixture.path("apps/web/")))
        .collect();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut packages = Packages::new();
    let files: Vec<_> = project.graph().files().collect();
    let mut asked = Vec::new();
    packages.load(&mut project, files, |path| {
        asked.push(path.to_owned());
        Source::Library
    });
    assert_eq!(asked, [fixture.path("packages/state/src/index.ts")]);
    assert_eq!(
        rules(&project, &fixture, "apps/web/src/app.tsx"),
        ["solid/no-accessor-as-prop"]
    );
    assert_eq!(
        resolve(
            &project,
            &fixture,
            "apps/web/src/app.tsx",
            "@ws/state",
            "theme"
        )
        .kind(),
        Some(ExportKind::Value)
    );

    // The whole repository as the project: the package's files are project files.
    let (project, packages) = load(&fixture);
    assert!(packages.is_empty());
    assert_eq!(
        rules(&project, &fixture, "apps/web/src/app.tsx"),
        ["solid/no-accessor-as-prop"]
    );
    let signals = project
        .graph()
        .file(&fixture.path("packages/state/src/signals.ts"))
        .unwrap();
    match resolve(
        &project,
        &fixture,
        "apps/web/src/app.tsx",
        "@ws/state",
        "count",
    ) {
        Resolved::Export { file, .. } => assert_eq!(file, signals),
        other => panic!("{other:?}"),
    }
}

/// `checkJs` read from the JavaScript file's `tsconfig.json`, through `extends`: under it,
/// `solid/no-accessor-as-prop` leaves typed attributes to TypeScript; turned off (the config
/// edited and invalidated), the file is rechecked and the facts decide every attribute.
#[test]
fn check_js_comes_from_the_tsconfig() {
    let fixture = Fixture::new(&[
        // A repository: with no config checking JavaScript, its search proves unchecked.
        (".git/HEAD", "ref: refs/heads/main\n"),
        ("package.json", r#"{ "name": "app" }"#),
        (
            "tsconfig.base.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
        ),
        (
            "tsconfig.json",
            r#"{ "extends": "./tsconfig.base.json", "compilerOptions": { "jsx": "preserve" }, "include": ["src"] }"#,
        ),
        (
            "src/view.jsx",
            r#"import { createSignal } from "solid-js";
const [count] = createSignal(0);
export const V = () => <div title={count} data-count={count} />;"#,
        ),
        (
            "other/view.jsx",
            r#"import { createSignal } from "solid-js";
const [count] = createSignal(0);
export const V = () => <div title={count} />;"#,
        ),
    ]);
    let (mut project, _) = load(&fixture);
    let count = |project: &Project<NodeResolver>, file: &str| {
        rules(project, &fixture, file)
            .iter()
            .filter(|rule| *rule == "solid/no-accessor-as-prop")
            .count()
    };
    // Under `checkJs` (through `extends`): only `data-count`. No config includes `other/`, but
    // a checking program exists, and an import the graph does not hold could bring it in: its
    // coverage is unknown, so typed attributes are left to TypeScript there too.
    assert_eq!(count(&project, "src/view.jsx"), 1);
    assert_eq!(count(&project, "other/view.jsx"), 0);
    // `checkJs` turned off in the base config.
    std::fs::write(
        fixture.path("tsconfig.base.json"),
        r#"{ "compilerOptions": { "allowJs": true } }"#,
    )
    .unwrap();
    let update = project.invalidate(&[&fixture.path("tsconfig.base.json")]);
    let view = project.graph().file(&fixture.path("src/view.jsx")).unwrap();
    assert!(update.dirty.contains(view));
    assert_eq!(count(&project, "src/view.jsx"), 2);
}

/// `checkJs` without `allowJs`: TypeScript's `allowJs` defaults to `checkJs`, so the config
/// includes and checks `src/view.jsx` (tsc 7 reports its errors), and the rules leave typed
/// attributes to it, as under an explicit `allowJs`.
#[test]
fn check_js_without_allow_js() {
    for config in [
        r#"{ "compilerOptions": { "checkJs": true, "jsx": "preserve" }, "include": ["src"] }"#,
        r#"{ "compilerOptions": { "checkJs": true, "jsx": "preserve" } }"#,
        r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }"#,
    ] {
        let fixture = Fixture::new(&[
            ("package.json", r#"{ "name": "app" }"#),
            ("tsconfig.json", config),
            (
                "tsconfig.app.json",
                r#"{ "compilerOptions": { "composite": true, "checkJs": true, "jsx": "preserve" }, "include": ["src"] }"#,
            ),
            (
                "src/view.jsx",
                r#"import { createSignal } from "solid-js";
const [count] = createSignal(0);
export const V = () => <div title={count} data-count={count} />;"#,
            ),
        ]);
        let (project, _) = load(&fixture);
        let count = rules(&project, &fixture, "src/view.jsx")
            .iter()
            .filter(|rule| *rule == "solid/no-accessor-as-prop")
            .count();
        assert_eq!(count, 1, "{config}");
    }
}
