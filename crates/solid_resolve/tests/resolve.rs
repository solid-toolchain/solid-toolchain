//! `NodeResolver` per feature: `paths`/`baseUrl`, `extends`, the nearest config per file,
//! `jsconfig.json`, `exports`/`imports` conditions, `module`/`main`, `.js` → `.ts`, workspace
//! symlinks and their build outputs mapped to sources, and invalidation on config edits.

mod support;

use solid_project::{Project, Target};
use solid_resolve::{NodeResolver, Platform, ResolveOptions};
use support::Fixture;

fn load(fixture: &Fixture, options: ResolveOptions) -> Project<NodeResolver> {
    let mut project = Project::new(NodeResolver::new(options));
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    project
}

/// What `specifier` in `importer` resolves to: `file <path>` (a project file), `unloaded
/// <path>` (a file the project does not hold), `external` or `unresolved`; paths relative to
/// the fixture.
fn target(
    project: &Project<NodeResolver>,
    fixture: &Fixture,
    importer: &str,
    specifier: &str,
) -> String {
    let graph = project.graph();
    let file = graph
        .file(&fixture.path(importer))
        .unwrap_or_else(|| panic!("{importer} is not loaded"));
    let relative = |path: &str| {
        path.strip_prefix(&format!("{}/", fixture.path("")).replace("//", "/"))
            .or_else(|| path.strip_prefix(&format!("{}/", fixture.root.to_string_lossy())))
            .unwrap_or(path)
            .to_owned()
    };
    if let Some((_, answer)) = graph.unloaded(file).find(|(r, _)| r.specifier == specifier) {
        return format!("unloaded {}", relative(answer));
    }
    let (_, found) = graph
        .imports(file)
        .find(|(record, _)| record.specifier == specifier)
        .unwrap_or_else(|| panic!("{importer} has no import of {specifier}"));
    match found {
        Target::File(target) => format!("file {}", relative(graph.path(target).unwrap())),
        Target::External => "external".to_owned(),
        Target::Unresolved => "unresolved".to_owned(),
    }
}

#[test]
fn tsconfig_paths_and_base_url() {
    let fixture = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{
                // comments and trailing commas, as tsc accepts them
                "compilerOptions": {
                    "baseUrl": ".",
                    "paths": { "@core/*": ["./src/core/*"], "~/*": ["./src/*"], "exact": ["./src/exact.ts"], },
                },
                "include": ["src"],
            }"#,
        ),
        (
            "src/app.ts",
            r#"import "@core/a"; import "~/b/c"; import "exact"; import "src/core/a"; import "@core/missing"; import "solid-js";"#,
        ),
        ("src/core/a.ts", "export const a = 1;"),
        ("src/b/c/index.tsx", "export const c = 1;"),
        ("src/exact.ts", "export const e = 1;"),
    ]);
    let project = load(&fixture, ResolveOptions::default());
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@core/a"),
        "file src/core/a.ts"
    );
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "~/b/c"),
        "file src/b/c/index.tsx"
    );
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "exact"),
        "file src/exact.ts"
    );
    // `baseUrl` resolves bare specifiers from the project root too.
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "src/core/a"),
        "file src/core/a.ts"
    );
    // An alias whose file does not exist: unresolved (and watched), not a package.
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@core/missing"),
        "unresolved"
    );
    // A package not installed: external, as before.
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "solid-js"),
        "external"
    );
}

#[test]
fn extends_and_the_nearest_config() {
    let fixture = Fixture::new(&[
        (
            "tsconfig.base.json",
            r#"{ "compilerOptions": { "paths": { "@shared/*": ["./shared/*"] } } }"#,
        ),
        (
            "apps/one/tsconfig.json",
            r#"{ "extends": "../../tsconfig.base.json", "compilerOptions": { "paths": { "@/*": ["./src/*"], "@shared/*": ["../../shared/*"] } } }"#,
        ),
        (
            "apps/two/tsconfig.json",
            r#"{ "extends": "../../tsconfig.base", "compilerOptions": { "baseUrl": "../.." } }"#,
        ),
        (
            "apps/one/src/app.ts",
            r#"import "@/x"; import "@shared/s";"#,
        ),
        ("apps/one/src/x.ts", ""),
        (
            "apps/two/src/app.ts",
            r#"import "@/x"; import "@shared/s";"#,
        ),
        ("apps/two/src/x.ts", ""),
        ("shared/s.ts", "export const s = 1;"),
    ]);
    let project = load(&fixture, ResolveOptions::default());
    assert_eq!(
        target(&project, &fixture, "apps/one/src/app.ts", "@/x"),
        "file apps/one/src/x.ts"
    );
    assert_eq!(
        target(&project, &fixture, "apps/one/src/app.ts", "@shared/s"),
        "file shared/s.ts"
    );
    // `two` has no `@/*` of its own; it inherits `@shared/*` (relative to the base config's
    // directory, as TypeScript resolves inherited `paths` without a `baseUrl` of the child...
    // here `baseUrl` is set, so they resolve from it).
    assert_eq!(
        target(&project, &fixture, "apps/two/src/app.ts", "@/x"),
        "external"
    );
    assert_eq!(
        target(&project, &fixture, "apps/two/src/app.ts", "@shared/s"),
        "file shared/s.ts"
    );
}

#[test]
fn jsconfig_paths() {
    let fixture = Fixture::new(&[
        (
            "jsconfig.json",
            r##"{ "compilerOptions": { "paths": { "#lib/*": ["./lib/*"] } } }"##,
        ),
        ("src/app.jsx", r##"import { f } from "#lib/f";"##),
        ("lib/f.js", "export function f() {}"),
    ]);
    let project = load(&fixture, ResolveOptions::default());
    assert_eq!(
        target(&project, &fixture, "src/app.jsx", "#lib/f"),
        "file lib/f.js"
    );
}

fn conditions_fixture() -> Fixture {
    Fixture::new(&[
        (
            "src/app.ts",
            r##"import "pkg"; import "pkg/sub"; import "plain"; import "mod"; import "#internal"; import "pkg/missing";"##,
        ),
        ("src/internal.ts", ""),
        (
            "package.json",
            r##"{ "name": "app", "imports": { "#internal": { "node": "./src/internal-node.ts", "default": "./src/internal.ts" } } }"##,
        ),
        (
            "node_modules/pkg/package.json",
            r#"{ "name": "pkg", "version": "1.2.3", "exports": {
                ".": { "types": "./index.d.ts", "solid": "./src/index.jsx", "browser": "./dist/browser.js", "node": "./dist/node.js", "require": "./dist/index.cjs", "default": "./dist/index.js" },
                "./sub": { "import": "./dist/sub.mjs", "require": "./dist/sub.cjs" },
                "./package.json": "./package.json"
            } }"#,
        ),
        (
            "node_modules/pkg/src/index.jsx",
            "export const A = () => <div />;",
        ),
        ("node_modules/pkg/dist/browser.js", ""),
        ("node_modules/pkg/dist/node.js", ""),
        ("node_modules/pkg/dist/index.js", ""),
        ("node_modules/pkg/dist/index.cjs", ""),
        ("node_modules/pkg/dist/sub.mjs", ""),
        ("node_modules/pkg/dist/sub.cjs", ""),
        (
            "node_modules/plain/package.json",
            r#"{ "name": "plain", "main": "./lib/main.js" }"#,
        ),
        ("node_modules/plain/lib/main.js", ""),
        (
            "node_modules/mod/package.json",
            r#"{ "name": "mod", "main": "./cjs.js", "module": "./esm.js" }"#,
        ),
        ("node_modules/mod/cjs.js", ""),
        ("node_modules/mod/esm.js", ""),
    ])
}

#[test]
fn exports_conditions() {
    let fixture = conditions_fixture();
    let project = load(&fixture, ResolveOptions::default());
    // The default set prefers `solid`, then the platform's.
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "pkg"),
        "unloaded node_modules/pkg/src/index.jsx"
    );
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "pkg/sub"),
        "unloaded node_modules/pkg/dist/sub.mjs"
    );
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "plain"),
        "unloaded node_modules/plain/lib/main.js"
    );
    // `module` before `main`.
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "mod"),
        "unloaded node_modules/mod/esm.js"
    );
    // `imports` of the importer's package.
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "#internal"),
        "file src/internal.ts"
    );
    // A subpath the package does not export: external.
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "pkg/missing"),
        "external"
    );

    let browser = load(
        &fixture,
        ResolveOptions {
            conditions: Some(vec!["browser".into(), "import".into(), "default".into()]),
            ..ResolveOptions::default()
        },
    );
    assert_eq!(
        target(&browser, &fixture, "src/app.ts", "pkg"),
        "unloaded node_modules/pkg/dist/browser.js"
    );
    let node = load(
        &fixture,
        ResolveOptions {
            platform: Platform::Node,
            conditions: Some(vec!["node".into(), "import".into(), "default".into()]),
            ..ResolveOptions::default()
        },
    );
    assert_eq!(
        target(&node, &fixture, "src/app.ts", "pkg"),
        "unloaded node_modules/pkg/dist/node.js"
    );
    assert_eq!(
        ResolveOptions {
            platform: Platform::Node,
            ..ResolveOptions::default()
        }
        .conditions(),
        ["solid", "node", "import", "module", "default"]
    );
    // Packages off: their files are external.
    let off = load(
        &fixture,
        ResolveOptions {
            packages: false,
            ..ResolveOptions::default()
        },
    );
    assert_eq!(target(&off, &fixture, "src/app.ts", "pkg"), "external");
    assert_eq!(
        target(&off, &fixture, "src/app.ts", "#internal"),
        "file src/internal.ts"
    );
    // Resolution off: everything but relative specifiers is external.
    let disabled = load(&fixture, ResolveOptions::disabled());
    assert_eq!(target(&disabled, &fixture, "src/app.ts", "pkg"), "external");
    assert_eq!(
        target(&disabled, &fixture, "src/app.ts", "#internal"),
        "external"
    );
    // ... and a relative import of a file the project does not hold still names it on disk.
    let mut partial = Project::new(NodeResolver::new(ResolveOptions::disabled()));
    partial.update(
        &fixture.path("src/app.ts"),
        r#"import "./internal"; import "./none";"#,
    );
    assert_eq!(
        target(&partial, &fixture, "src/app.ts", "./internal"),
        "unloaded src/internal.ts"
    );
    assert_eq!(
        target(&partial, &fixture, "src/app.ts", "./none"),
        "unresolved"
    );
}

#[test]
fn js_extension_maps_to_typescript() {
    let fixture = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "paths": { "@/*": ["./src/*"] } } }"#,
        ),
        (
            "src/app.ts",
            r#"import "@/util.js"; import "@/view.jsx"; import "./util.js";"#,
        ),
        ("src/util.ts", ""),
        ("src/view.tsx", ""),
    ]);
    let project = load(&fixture, ResolveOptions::default());
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@/util.js"),
        "file src/util.ts"
    );
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@/view.jsx"),
        "file src/view.tsx"
    );
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "./util.js"),
        "file src/util.ts"
    );
}

fn workspace_fixture() -> Fixture {
    Fixture::new(&[
        (
            "package.json",
            r#"{ "name": "root", "private": true, "workspaces": ["apps/*", "packages/*"] }"#,
        ),
        (
            "apps/web/package.json",
            r#"{ "name": "web", "dependencies": { "@ws/ui": "workspace:*", "@ws/state": "workspace:*", "@ws/lib": "workspace:*" } }"#,
        ),
        (
            "apps/web/node_modules/@ws/ui",
            "@link ../../../../packages/ui",
        ),
        (
            "apps/web/node_modules/@ws/state",
            "@link ../../../../packages/state",
        ),
        (
            "apps/web/node_modules/@ws/lib",
            "@link ../../../../packages/lib",
        ),
        (
            "apps/web/src/app.tsx",
            r#"import { Button } from "@ws/ui"; import { Dark } from "@ws/ui/themes/dark"; import { count } from "@ws/state"; import { util } from "@ws/lib"; import { helper } from "@ws/lib/helper";"#,
        ),
        // `exports` into an unbuilt `dist/`, with a `source` field.
        (
            "packages/ui/package.json",
            r#"{ "name": "@ws/ui", "source": "./src/index.tsx", "types": "./dist/types/index.d.ts",
                 "exports": { ".": { "types": "./dist/types/index.d.ts", "import": "./dist/esm/index.js" },
                              "./themes/*": { "import": "./dist/esm/themes/*.js" } } }"#,
        ),
        (
            "packages/ui/tsconfig.json",
            r#"{ "compilerOptions": { "rootDir": "./src", "outDir": "./dist" } }"#,
        ),
        (
            "packages/ui/src/index.tsx",
            "export const Button = () => <button />;",
        ),
        ("packages/ui/src/themes/dark.ts", "export const Dark = 1;"),
        // `main`/`module` into a format directory, no `source`.
        (
            "packages/state/package.json",
            r#"{ "name": "@ws/state", "main": "./dist/cjs/index.js", "module": "./dist/esm/index.mjs" }"#,
        ),
        (
            "packages/state/src/index.ts",
            "export { count } from './signals';",
        ),
        (
            "packages/state/src/signals.ts",
            "import { createSignal } from 'solid-js'; export const [count, setCount] = createSignal(0);",
        ),
        // A built package whose outputs exist: still mapped to sources.
        (
            "packages/lib/package.json",
            r#"{ "name": "@ws/lib", "exports": { ".": "./build/index.js", "./*": "./build/*.js" } }"#,
        ),
        ("packages/lib/build/index.js", "export const util = 1;"),
        ("packages/lib/src/index.ts", "export const util = 1;"),
        ("packages/lib/src/helper.ts", "export const helper = 1;"),
    ])
}

#[test]
fn workspace_packages_resolve_to_sources() {
    let fixture = workspace_fixture();
    let project = load(&fixture, ResolveOptions::default());
    let app = "apps/web/src/app.tsx";
    assert_eq!(
        target(&project, &fixture, app, "@ws/ui"),
        "file packages/ui/src/index.tsx"
    );
    assert_eq!(
        target(&project, &fixture, app, "@ws/ui/themes/dark"),
        "file packages/ui/src/themes/dark.ts"
    );
    assert_eq!(
        target(&project, &fixture, app, "@ws/state"),
        "file packages/state/src/index.ts"
    );
    assert_eq!(
        target(&project, &fixture, app, "@ws/lib"),
        "file packages/lib/src/index.ts"
    );
    assert_eq!(
        target(&project, &fixture, app, "@ws/lib/helper"),
        "file packages/lib/src/helper.ts"
    );

    // Without the mapping, the unbuilt outputs do not exist and the built one is what loads.
    let literal = load(
        &fixture,
        ResolveOptions {
            workspace_sources: false,
            ..ResolveOptions::default()
        },
    );
    assert_eq!(target(&literal, &fixture, app, "@ws/ui"), "external");
    assert_eq!(
        target(&literal, &fixture, app, "@ws/lib"),
        "file packages/lib/build/index.js"
    );
}

#[test]
fn config_edits_reresolve_the_imports_that_read_them() {
    let fixture = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "paths": { "@/*": ["./src/a/*"] } } }"#,
        ),
        ("src/app.ts", r#"import "@/x"; import "./a/x";"#),
        ("src/other.ts", r#"import "./a/x";"#),
        ("src/a/x.ts", ""),
        ("src/b/x.ts", ""),
    ]);
    let mut project = load(&fixture, ResolveOptions::default());
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@/x"),
        "file src/a/x.ts"
    );

    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "paths": { "@/*": ["./src/b/*"] } } }"#,
    );
    let update = project.invalidate(&[&fixture.path("tsconfig.json")]);
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@/x"),
        "file src/b/x.ts"
    );
    let app = project.graph().file(&fixture.path("src/app.ts")).unwrap();
    let other = project.graph().file(&fixture.path("src/other.ts")).unwrap();
    assert_eq!(
        update.change.roots,
        vec![app],
        "only the importer that read the config"
    );
    assert!(!update.dirty.files.contains(&other));

    // A file created on disk and added to the project satisfies a waiting alias.
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "paths": { "@/*": ["./src/c/*"] } } }"#,
    );
    project.invalidate(&[&fixture.path("tsconfig.json")]);
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@/x"),
        "unresolved"
    );
    fixture.write("src/c/x.ts", "");
    project.update(&fixture.path("src/c/x.ts"), "");
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@/x"),
        "file src/c/x.ts"
    );
    // ... and removing it moves the import back.
    fixture.remove("src/c/x.ts");
    project.remove(&fixture.path("src/c/x.ts"));
    assert_eq!(
        target(&project, &fixture, "src/app.ts", "@/x"),
        "unresolved"
    );
}

#[test]
fn package_json_edits_reresolve() {
    let fixture = workspace_fixture();
    let mut project = load(&fixture, ResolveOptions::default());
    let app = "apps/web/src/app.tsx";
    fixture.write("packages/state/src/next.ts", "export const count = 1;");
    project.update(
        &fixture.path("packages/state/src/next.ts"),
        "export const count = 1;",
    );
    assert_eq!(
        target(&project, &fixture, app, "@ws/state"),
        "file packages/state/src/index.ts"
    );
    fixture.write(
        "packages/state/package.json",
        r#"{ "name": "@ws/state", "exports": { ".": "./dist/next.js" } }"#,
    );
    let update = project.invalidate(&[&fixture.path("packages/state/package.json")]);
    assert_eq!(
        target(&project, &fixture, app, "@ws/state"),
        "file packages/state/src/next.ts"
    );
    assert_eq!(update.change.roots.len(), 1);
    // An unrelated path changes nothing.
    let update = project.invalidate(&[&fixture.path("packages/ui/README.md")]);
    assert!(update.change.roots.is_empty());
}

/// A relative import of a file on disk that is no module (a stylesheet) is external; one of a
/// path that names no file is unresolved (nothing found: a module may appear there), so the
/// import closure it is in stays incomplete (research F1, `ConstantQuery::acyclic`).
#[test]
fn a_missing_relative_file_is_unresolved() {
    use solid_project::query::{ConstantQuery, initialized_key};
    use solid_summary::Fact;
    let fixture = Fixture::new(&[
        ("package.json", r#"{ "type": "module" }"#),
        (
            "src/i.js",
            "import { C } from \"./t.js\";\nexport const D = C;\n",
        ),
        ("src/t.js", "import \"./style.css\";\nexport const C = 1;\n"),
        (
            "src/u.js",
            "import \"./missing.js\";\nexport const C = 1;\n",
        ),
        (
            "src/v.js",
            "import { C } from \"./u.js\";\nexport const D = C;\n",
        ),
        ("src/style.css", "p {}\n"),
    ]);
    let project = load(&fixture, ResolveOptions::default());
    assert_eq!(
        target(&project, &fixture, "src/t.js", "./style.css"),
        "external"
    );
    assert_eq!(
        target(&project, &fixture, "src/u.js", "./missing.js"),
        "unresolved"
    );
    let initialized = |importer: &str, specifier: &str| {
        let file = project.graph().file(&fixture.path(importer)).unwrap();
        ConstantQuery::new(project.graph(), &project).fact(file, specifier, &initialized_key("C"))
    };
    assert_eq!(initialized("src/i.js", "./t.js"), Some(Fact::Evaluated));
    assert_eq!(initialized("src/v.js", "./u.js"), None);
}
