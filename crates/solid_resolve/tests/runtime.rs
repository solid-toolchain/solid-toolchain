//! The runtime link fact (`Resolver::runtime_export`, `src/runtime.rs`): what it proves, the
//! reason of each answer it does not prove, that an edit of a config or of the packages reaches
//! it, and its cost (each module and name once: exact step counts at n, 2n and 4n).
//! `solid_equiv`'s `tests/imports.rs` runs the same shapes against Node.

mod support;

use solid_project::{Resolver, RuntimeExport, RuntimeUnknown};
use solid_resolve::{NodeResolver, ResolveOptions};
use support::Fixture;

const MODULE: &str = r#"{ "type": "module" }"#;

fn package(name: &str, exports: &str) -> String {
    format!(r#"{{ "name": "{name}", "version": "1.0.0", "type": "module", "exports": {exports} }}"#)
}

/// A repository (`.git`) with `files`, and its resolver.
fn fixture(files: &[(&str, &str)]) -> (Fixture, NodeResolver) {
    let fixture = Fixture::new(&[
        (".git/HEAD", "ref: refs/heads/main\n"),
        ("package.json", MODULE),
    ]);
    for (path, text) in files {
        fixture.write(path, text);
    }
    let resolver = NodeResolver::default().with_workspace(vec![fixture.root.clone()]);
    (fixture, resolver)
}

fn link(fixture: &Fixture, resolver: &NodeResolver, name: &str) -> RuntimeExport {
    resolver.runtime_export(&fixture.path("src/main.js"), "pkg", name)
}

#[test]
fn exported_and_missing_under_every_condition() {
    let exports = r#"{ ".": { "types": "./index.d.ts", "require": "./index.cjs", "browser": { "development": "./dev.js", "default": "./index.js" }, "default": "./index.js" }, "./sub": "./sub.js" }"#;
    let (fixture, resolver) = fixture(&[
        ("node_modules/pkg/package.json", &package("pkg", exports)),
        (
            "node_modules/pkg/index.js",
            "export const both = 1;\nexport const prod = 1;\nexport * from \"./star.js\";\nexport { inner as renamed, default as fromDefault } from \"./star.js\";\nexport * as space from \"dep\";\nexport { gone } from \"./star.js\";\n",
        ),
        (
            "node_modules/pkg/dev.js",
            "export const both = 2;\nexport * from \"./star.js\";\nexport { inner as renamed } from \"./star.js\";\nexport * as space from \"dep\";\nexport { inner as fromDefault } from \"./star.js\";\n",
        ),
        (
            "node_modules/pkg/star.js",
            "export const starred = 1;\nexport const inner = 1;\nexport default 1;\nexport * from \"dep\";\n",
        ),
        ("node_modules/pkg/sub.js", "export const sub = 1;\n"),
        ("node_modules/pkg/index.cjs", "exports.onlyRequire = 1;\n"),
        (
            "node_modules/pkg/index.d.ts",
            "export declare const onlyTypes: 1;\n",
        ),
        (
            "node_modules/dep/package.json",
            &package("dep", r#""./index.js""#),
        ),
        ("node_modules/dep/index.js", "export const fromDep = 1;\n"),
    ]);
    for name in [
        "both",
        "starred",
        "inner",
        "renamed",
        "space",
        "fromDep",
        "fromDefault",
    ] {
        assert_eq!(
            link(&fixture, &resolver, name),
            RuntimeExport::Exported,
            "{name}"
        );
    }
    // In no build; only in the files no `import` loads; a star never forwards `default`; a
    // re-export of a name its module lacks.
    for name in ["nothing", "onlyRequire", "onlyTypes", "default", "gone"] {
        assert_eq!(
            link(&fixture, &resolver, name),
            RuntimeExport::Missing,
            "{name}"
        );
    }
    // In one build only.
    assert_eq!(
        link(&fixture, &resolver, "prod"),
        RuntimeExport::Unknown(RuntimeUnknown::Conditions)
    );
    let main = fixture.path("src/main.js");
    assert_eq!(
        resolver.runtime_export(&main, "pkg/sub", "sub"),
        RuntimeExport::Exported
    );
    assert_eq!(
        resolver.runtime_export(&main, "pkg/sub", "both"),
        RuntimeExport::Missing
    );
    // A `.jsx` importer runs as written too (a bundler compiles its JSX, not its imports).
    assert_eq!(
        resolver.runtime_export(&fixture.path("src/view.jsx"), "pkg", "both"),
        RuntimeExport::Exported
    );
}

/// Every answer that is not proven says why.
#[test]
fn unknown_with_its_reason() {
    use RuntimeUnknown::*;
    let entry = package("pkg", r#""./index.js""#);
    /// What it is, its files, the reason.
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], RuntimeUnknown);
    let cases: &[Case<'_>] = &[
        ("not installed", &[], NotInstalled),
        (
            "a workspace package",
            &[
                ("packages/pkg/package.json", &entry),
                ("packages/pkg/index.js", "export const x = 1;\n"),
                ("node_modules/pkg", "@link ../packages/pkg"),
            ],
            WorkspacePackage,
        ),
        (
            "no exports",
            &[
                (
                    "node_modules/pkg/package.json",
                    r#"{ "name": "pkg", "type": "module", "main": "./index.js" }"#,
                ),
                ("node_modules/pkg/index.js", "export const x = 1;\n"),
            ],
            Manifest,
        ),
        (
            "an exports pattern",
            &[
                (
                    "node_modules/pkg/package.json",
                    &package("pkg", r#"{ "./*": "./*.js" }"#),
                ),
                ("node_modules/pkg/index.js", "export const x = 1;\n"),
            ],
            Manifest,
        ),
        (
            "a condition set that selects nothing",
            &[
                (
                    "node_modules/pkg/package.json",
                    &package("pkg", r#"{ "browser": "./index.js" }"#),
                ),
                ("node_modules/pkg/index.js", "export const x = 1;\n"),
            ],
            Manifest,
        ),
        (
            "a target outside the package",
            &[
                (
                    "node_modules/pkg/package.json",
                    &package("pkg", r#""./../other/index.js""#),
                ),
                ("node_modules/other/index.js", "export const x = 1;\n"),
            ],
            Manifest,
        ),
        (
            "a browser field object",
            &[
                (
                    "node_modules/pkg/package.json",
                    r#"{ "name": "pkg", "type": "module", "exports": "./index.js", "browser": { "./index.js": "./b.js" } }"#,
                ),
                ("node_modules/pkg/index.js", "export const x = 1;\n"),
            ],
            BrowserField,
        ),
        (
            "an entry that is no file",
            &[("node_modules/pkg/package.json", &entry)],
            File,
        ),
        (
            "a re-export that is no file as written",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export * from \"./leaf\";\n"),
                ("node_modules/pkg/leaf.js", "export const y = 1;\n"),
            ],
            File,
        ),
        (
            "a CommonJS entry",
            &[
                (
                    "node_modules/pkg/package.json",
                    r#"{ "name": "pkg", "exports": "./index.js" }"#,
                ),
                ("node_modules/pkg/index.js", "exports.x = 1;\n"),
            ],
            Format,
        ),
        (
            "a CommonJS module behind a star",
            &[
                ("node_modules/pkg/package.json", &entry),
                (
                    "node_modules/pkg/index.js",
                    "export * from \"./legacy.cjs\";\nexport const y = 1;\n",
                ),
                ("node_modules/pkg/legacy.cjs", "exports.x = 1;\n"),
            ],
            Format,
        ),
        (
            "a module that does not parse",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export const = ;\n"),
            ],
            Unreadable,
        ),
        (
            "two stars with the name",
            &[
                ("node_modules/pkg/package.json", &entry),
                (
                    "node_modules/pkg/index.js",
                    "export * from \"./a.js\";\nexport * from \"./b.js\";\n",
                ),
                ("node_modules/pkg/a.js", "export const x = 1;\n"),
                ("node_modules/pkg/b.js", "export const x = 2;\n"),
            ],
            AmbiguousStar,
        ),
        (
            "stars that lead back",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export * from \"./a.js\";\n"),
                ("node_modules/pkg/a.js", "export * from \"./index.js\";\n"),
            ],
            Cycle,
        ),
        (
            "a package imports map",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export * from \"#inner\";\n"),
            ],
            Specifier,
        ),
        (
            "a package importing its own name",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export * from \"pkg\";\n"),
            ],
            Specifier,
        ),
        (
            "a builtin's name",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export * from \"fs\";\n"),
                (
                    "node_modules/fs/package.json",
                    &package("fs", r#""./index.js""#),
                ),
                ("node_modules/fs/index.js", "export const x = 1;\n"),
            ],
            Specifier,
        ),
        (
            "a paths pattern",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export const y = 1;\n"),
                (
                    "jsconfig.json",
                    r#"{ "compilerOptions": { "paths": { "pk*": ["./shim.js"] } } }"#,
                ),
            ],
            PathMapping,
        ),
        (
            "a config that does not load",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export const y = 1;\n"),
                ("src/tsconfig.json", r#"{ "compilerOptions": { "paths": "#),
            ],
            PathMapping,
        ),
        (
            "a program that may emit JavaScript",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export const y = 1;\n"),
                (
                    "tools/tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true } }"#,
                ),
            ],
            TypeScriptEmit,
        ),
        (
            "a program that checks JavaScript",
            &[
                ("node_modules/pkg/package.json", &entry),
                ("node_modules/pkg/index.js", "export const y = 1;\n"),
                (
                    "tools/tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#,
                ),
            ],
            TypeScriptEmit,
        ),
    ];
    for (what, files, reason) in cases {
        let (fixture, resolver) = fixture(files);
        assert_eq!(
            link(&fixture, &resolver, "x"),
            RuntimeExport::Unknown(*reason),
            "{what}"
        );
    }
    let installed: &[(&str, &str)] = &[
        ("node_modules/pkg/package.json", &entry),
        ("node_modules/pkg/index.js", "export const y = 1;\n"),
    ];
    let (fixture, resolver) = fixture(installed);
    assert_eq!(link(&fixture, &resolver, "x"), RuntimeExport::Missing);
    // A TypeScript dialect, a package's own file: not JavaScript that runs as written.
    for importer in [
        "src/main.ts",
        "src/main.tsx",
        "src/main.tsrx",
        "src/main.mts",
        "node_modules/pkg/index.js",
    ] {
        assert_eq!(
            resolver.runtime_export(&fixture.path(importer), "pkg", "x"),
            RuntimeExport::Unknown(Transformed),
            "{importer}"
        );
    }
    // What is no package by every loader's rule.
    for specifier in [
        "./local.js",
        "#inner",
        "node:fs",
        "fs",
        "https://esm.sh/pkg",
        "/abs/pkg.js",
    ] {
        assert_eq!(
            resolver.runtime_export(&fixture.path("src/main.js"), specifier, "x"),
            RuntimeExport::Unknown(Specifier),
            "{specifier}"
        );
    }
    // No workspace (its configs are not known), packages off, no resolution at all.
    assert_eq!(
        link(&fixture, &NodeResolver::default(), "x"),
        RuntimeExport::Unknown(TypeScriptEmit)
    );
    for options in [
        ResolveOptions {
            packages: false,
            ..ResolveOptions::default()
        },
        ResolveOptions::disabled(),
    ] {
        let resolver = NodeResolver::new(options).with_workspace(vec![fixture.root.clone()]);
        assert_eq!(
            link(&fixture, &resolver, "x"),
            RuntimeExport::Unknown(NotAttested)
        );
    }
    // The graph's conditions and platform change nothing: every condition set is answered.
    for options in [
        ResolveOptions {
            platform: solid_resolve::Platform::Node,
            ..ResolveOptions::default()
        },
        ResolveOptions {
            conditions: Some(vec!["worker".to_owned(), "development".to_owned()]),
            ..ResolveOptions::default()
        },
    ] {
        let resolver = NodeResolver::new(options).with_workspace(vec![fixture.root.clone()]);
        assert_eq!(link(&fixture, &resolver, "x"), RuntimeExport::Missing);
        assert_eq!(link(&fixture, &resolver, "y"), RuntimeExport::Exported);
    }
}

/// Every installed copy the workspace holds is answered: Node loads the nearest, a build that
/// dedupes the one at its own root, which may be any directory of the workspace (sol-pr32 2);
/// a package's own dependency likewise.
#[test]
fn every_installed_copy() {
    let entry = package("pkg", r#""./index.js""#);
    let (fixture, resolver) = fixture(&[
        ("node_modules/pkg/package.json", &entry),
        (
            "node_modules/pkg/index.js",
            "export const x = 1;\nexport const root = 1;\nexport * from \"dep\";\n",
        ),
        ("app/node_modules/pkg/package.json", &entry),
        (
            "app/node_modules/pkg/index.js",
            "export const x = 2;\nexport * from \"dep\";\n",
        ),
        (
            "node_modules/dep/package.json",
            &package("dep", r#""./index.js""#),
        ),
        (
            "node_modules/dep/index.js",
            "export const d = 1;\nexport const outer = 1;\n",
        ),
        (
            "app/node_modules/pkg/node_modules/dep/package.json",
            &package("dep", r#""./index.js""#),
        ),
        (
            "app/node_modules/pkg/node_modules/dep/index.js",
            "export const d = 2;\n",
        ),
    ]);
    let main = fixture.path("app/src/main.js");
    assert_eq!(
        resolver.runtime_export(&main, "pkg", "x"),
        RuntimeExport::Exported
    );
    assert_eq!(
        resolver.runtime_export(&main, "pkg", "d"),
        RuntimeExport::Exported
    );
    assert_eq!(
        resolver.runtime_export(&main, "pkg", "nothing"),
        RuntimeExport::Missing
    );
    for name in ["root", "outer"] {
        assert_eq!(
            resolver.runtime_export(&main, "pkg", name),
            RuntimeExport::Unknown(RuntimeUnknown::Conditions),
            "{name}"
        );
    }
    // From the root too: Node reaches only the root's copy there, but a build rooted in `app`
    // that dedupes `pkg` loads `app`'s for this file.
    let main = fixture.path("src/main.js");
    assert_eq!(
        resolver.runtime_export(&main, "pkg", "root"),
        RuntimeExport::Unknown(RuntimeUnknown::Conditions)
    );
    assert_eq!(
        resolver.runtime_export(&main, "pkg", "x"),
        RuntimeExport::Exported
    );
    assert_eq!(
        resolver.runtime_export(&main, "pkg", "nothing"),
        RuntimeExport::Missing
    );
}

/// sol-pr32 2: an app of the workspace with its own copy of the package. Vite, rooted in the
/// app with `resolve.dedupe`, resolves the shared package's import from the app's copy, which
/// the shared file's own ancestors never reach: the copies disagree, so nothing is proven.
/// Without that copy (the hoisted one alone), and with the pnpm layout (every package's
/// `node_modules` linking the one real copy), the answer is the hoisted copy's.
#[cfg(unix)]
#[test]
fn a_copy_another_root_of_the_workspace_holds() {
    use solid_project::RuntimeModule;
    let hoisted = package("solid-js", r#"{ ".": "./index.js" }"#);
    let local = package("solid-js", r#"{ ".": "./index.js", "./web": "./web.js" }"#);
    let shared_files: [(&str, &str); 4] = [
        ("node_modules/solid-js/package.json", &hoisted),
        (
            "node_modules/solid-js/index.js",
            "export const isEqual = 1;\n",
        ),
        ("apps/web/package.json", MODULE),
        ("packages/shared/package.json", MODULE),
    ];
    let shared = "packages/shared/shared.js";
    // The hoisted copy alone.
    let (fixture, resolver) = fixture(&shared_files);
    let importer = fixture.path(shared);
    assert_eq!(
        resolver.runtime_module(&importer, "solid-js/web"),
        RuntimeModule::NotExported
    );
    assert_eq!(
        resolver.runtime_export(&importer, "solid-js", "equalFn"),
        RuntimeExport::Missing
    );
    // An app with its own copy, which exports the subpath and the name.
    fixture.write("apps/web/node_modules/solid-js/package.json", &local);
    fixture.write(
        "apps/web/node_modules/solid-js/index.js",
        "export const isEqual = 1;\nexport const equalFn = 1;\n",
    );
    fixture.write(
        "apps/web/node_modules/solid-js/web.js",
        "export const render = 1;\n",
    );
    resolver.invalidate_all();
    assert_eq!(
        resolver.runtime_module(&importer, "solid-js/web"),
        RuntimeModule::Unknown(RuntimeUnknown::Conditions)
    );
    assert_eq!(
        resolver.runtime_export(&importer, "solid-js", "equalFn"),
        RuntimeExport::Unknown(RuntimeUnknown::Conditions)
    );
    // What every copy agrees on is still proven, both ways.
    assert_eq!(
        resolver.runtime_export(&importer, "solid-js", "isEqual"),
        RuntimeExport::Exported
    );
    assert_eq!(
        resolver.runtime_export(&importer, "solid-js", "createResource"),
        RuntimeExport::Missing
    );
    // A copy in a hidden or ignored directory is one too (a build may be rooted anywhere).
    let (fixture, resolver) = self::fixture(&shared_files);
    fixture.write(".gitignore", "examples/\n");
    fixture.write("examples/demo/node_modules/solid-js/package.json", &local);
    fixture.write(
        "examples/demo/node_modules/solid-js/index.js",
        "export const isEqual = 1;\n",
    );
    fixture.write(
        "examples/demo/node_modules/solid-js/web.js",
        "export const render = 1;\n",
    );
    assert_eq!(
        resolver.runtime_module(&fixture.path(shared), "solid-js/web"),
        RuntimeModule::Unknown(RuntimeUnknown::Conditions)
    );
    // pnpm's layout: each package's `node_modules/solid-js` links the one real copy.
    let (fixture, resolver) = self::fixture(&[
        (
            "node_modules/.pnpm/solid-js@2/node_modules/solid-js/package.json",
            &hoisted,
        ),
        (
            "node_modules/.pnpm/solid-js@2/node_modules/solid-js/index.js",
            "export const isEqual = 1;\n",
        ),
        ("apps/web/package.json", MODULE),
        ("packages/shared/package.json", MODULE),
    ]);
    let real = fixture
        .root
        .join("node_modules/.pnpm/solid-js@2/node_modules/solid-js");
    for directory in [
        "node_modules",
        "apps/web/node_modules",
        "packages/shared/node_modules",
    ] {
        let directory = fixture.root.join(directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::os::unix::fs::symlink(&real, directory.join("solid-js")).unwrap();
    }
    let importer = fixture.path(shared);
    assert_eq!(
        resolver.runtime_module(&importer, "solid-js/web"),
        RuntimeModule::NotExported
    );
    assert_eq!(
        resolver.runtime_export(&importer, "solid-js", "equalFn"),
        RuntimeExport::Missing
    );
    assert_eq!(
        resolver.runtime_export(&importer, "solid-js", "isEqual"),
        RuntimeExport::Exported
    );
}

/// A config another references (Vite's `tsconfig.app.json`, named by a `tsconfig.json` of
/// `references` alone) is read where it is written, beside the config that names it: its
/// `paths` may redirect the specifier, and a config whose `paths` do not match leaves the link
/// proven (opus-pr23-r2 B1: the reference was once read against the working directory, never
/// found, and every specifier under any config with `references` counted as mapped).
#[test]
fn a_referenced_config_s_paths() {
    let entry = package("pkg", r#""./index.js""#);
    let files = |paths: &'static str| {
        vec![
            ("node_modules/pkg/package.json".to_owned(), entry.clone()),
            (
                "node_modules/pkg/index.js".to_owned(),
                "export const y = 1;\n".to_owned(),
            ),
            (
                "tsconfig.json".to_owned(),
                r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }, { "path": "./tools" }] }"#.to_owned(),
            ),
            (
                "tsconfig.app.json".to_owned(),
                format!(r#"{{ "compilerOptions": {{ "noEmit": true, "paths": {paths} }}, "include": ["src/**/*.ts"] }}"#),
            ),
            (
                "tools/tsconfig.json".to_owned(),
                r#"{ "compilerOptions": { "noEmit": true }, "include": ["*.ts"] }"#.to_owned(),
            ),
        ]
    };
    for (paths, expected) in [
        (r#"{ "@/*": ["./src/*"] }"#, RuntimeExport::Missing),
        (
            r#"{ "pkg": ["./shim.js"] }"#,
            RuntimeExport::Unknown(RuntimeUnknown::PathMapping),
        ),
        (
            r#"{ "*": ["./shims/*"] }"#,
            RuntimeExport::Unknown(RuntimeUnknown::PathMapping),
        ),
    ] {
        let files = files(paths);
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let (fixture, resolver) = fixture(&files);
        assert_eq!(link(&fixture, &resolver, "x"), expected, "{paths}");
    }
}

/// One view of where a Solid specifier goes from a file (`Resolver::solid_redirects`): where
/// the resolver does not send it to the package's installed copy (here a workspace directory
/// linked under the name), the link facts prove nothing of it, with that reason; a package
/// that is not Solid's is answered by the copies themselves.
#[cfg(unix)]
#[test]
fn a_redirected_solid_specifier_is_unknown() {
    use solid_project::RuntimeModule;
    let (fixture, resolver) = fixture(&[
        (
            "packages/fork/package.json",
            &package("solid-js", r#"{ ".": "./index.js", "./web": "./web.js" }"#),
        ),
        ("packages/fork/index.js", "export const equalFn = 1;\n"),
        ("packages/fork/web.js", "export const render = 1;\n"),
        ("app/package.json", MODULE),
    ]);
    let modules = fixture.root.join("app/node_modules");
    std::fs::create_dir_all(&modules).unwrap();
    std::os::unix::fs::symlink(fixture.root.join("packages/fork"), modules.join("solid-js"))
        .unwrap();
    let main = fixture.path("app/src/main.js");
    assert!(resolver.solid_redirects(&main).contains("solid-js"));
    assert_eq!(
        resolver.runtime_export(&main, "solid-js", "equalFn"),
        RuntimeExport::Unknown(RuntimeUnknown::Redirected)
    );
    assert_eq!(
        resolver.runtime_module(&main, "solid-js/web"),
        RuntimeModule::Unknown(RuntimeUnknown::Redirected)
    );
}

/// What was read is dropped with the resolver's caches: a config edit, an install.
#[test]
fn invalidated_with_the_resolver() {
    let entry = package("pkg", r#""./index.js""#);
    let (fixture, resolver) = fixture(&[
        ("node_modules/pkg/package.json", &entry),
        ("node_modules/pkg/index.js", "export const y = 1;\n"),
    ]);
    assert_eq!(link(&fixture, &resolver, "x"), RuntimeExport::Missing);
    fixture.write("node_modules/pkg/index.js", "export const x = 1;\n");
    assert_eq!(
        link(&fixture, &resolver, "x"),
        RuntimeExport::Missing,
        "kept until told"
    );
    resolver.invalidate_all();
    assert_eq!(link(&fixture, &resolver, "x"), RuntimeExport::Exported);
    fixture.write(
        "jsconfig.json",
        r#"{ "compilerOptions": { "paths": { "pkg": ["./shim.js"] } } }"#,
    );
    resolver.invalidate(&[&fixture.path("jsconfig.json")]);
    assert_eq!(
        link(&fixture, &resolver, "x"),
        RuntimeExport::Unknown(RuntimeUnknown::PathMapping)
    );
}

/// sol-pr34 3, exactly: the steps an answer takes at n, 2n and 4n modules are linear (the
/// same number more for each n more), whatever the graph's shape: a chain of stars, a chain of
/// re-exports by name, one module with n stars, two modules per level with stars to both of the
/// next (2^n paths), every module with a second build under a condition, and n names asked of
/// one graph. A chain of 20,000 needs no stack.
#[test]
fn linear_in_the_modules_and_names() {
    type Graph = fn(usize) -> Vec<(String, String)>;
    let star_chain: Graph = |n| {
        let file = |name: String, text: String| (format!("node_modules/pkg/{name}"), text);
        let mut files = vec![file(
            "index.js".into(),
            "export * from \"./m0.js\";\n".into(),
        )];
        files.extend((0..n).map(|i| {
            file(
                format!("m{i}.js"),
                format!("export * from \"./m{}.js\";\n", i + 1),
            )
        }));
        files.push(file(format!("m{n}.js"), "export const other = 1;\n".into()));
        files
    };
    let named_chain: Graph = |n| {
        let file = |name: String, text: String| (format!("node_modules/pkg/{name}"), text);
        let mut files = vec![file(
            "index.js".into(),
            "export { x0 as x } from \"./m0.js\";\n".into(),
        )];
        files.extend((0..n).map(|i| {
            file(
                format!("m{i}.js"),
                format!(
                    "export {{ x{} as x{i} }} from \"./m{}.js\";\n",
                    i + 1,
                    i + 1
                ),
            )
        }));
        files.push(file(format!("m{n}.js"), "export const other = 1;\n".into()));
        files
    };
    let wide: Graph = |n| {
        let file = |name: String, text: String| (format!("node_modules/pkg/{name}"), text);
        let stars: String = (0..n)
            .map(|i| format!("export * from \"./m{i}.js\";\n"))
            .collect();
        let mut files = vec![file("index.js".into(), stars)];
        files.extend((0..n).map(|i| file(format!("m{i}.js"), format!("export const w{i} = 1;\n"))));
        files
    };
    let ladder: Graph = |n| {
        let file = |name: String, text: String| (format!("node_modules/pkg/{name}"), text);
        let both = |level: usize| {
            format!("export * from \"./a{level}.js\";\nexport * from \"./b{level}.js\";\n")
        };
        let mut files = vec![file("index.js".into(), both(0))];
        for level in 0..n {
            let text = if level + 1 == n {
                "export const other = 1;\n".to_owned()
            } else {
                both(level + 1)
            };
            files.push(file(format!("a{level}.js"), text.clone()));
            files.push(file(format!("b{level}.js"), text));
        }
        files
    };
    let steps = |graph: Graph, n: usize, exports: &str, names: usize| -> u64 {
        let mut files = graph(n);
        files.push((
            "node_modules/pkg/package.json".to_owned(),
            package("pkg", exports),
        ));
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let (fixture, resolver) = fixture(&files);
        for name in 0..names {
            let name = if name == 0 {
                "x".to_owned()
            } else {
                format!("x{name}")
            };
            assert_eq!(
                resolver.runtime_export(&fixture.path("src/main.js"), "pkg", &name),
                RuntimeExport::Missing,
                "{n} modules"
            );
        }
        resolver.runtime_work()
    };
    let one = r#""./index.js""#;
    let linear = |what: &str, small: u64, medium: u64, large: u64| {
        assert!(small > 0, "{what}");
        assert_eq!(
            large - medium,
            2 * (medium - small),
            "{what}: {small}, {medium}, {large}"
        );
    };
    for (what, graph) in [
        ("star chain", star_chain),
        ("named chain", named_chain),
        ("wide", wide),
        ("ladder", ladder),
    ] {
        linear(
            what,
            steps(graph, 16, one, 1),
            steps(graph, 32, one, 1),
            steps(graph, 64, one, 1),
        );
    }
    // Names: each one more walk of the same graph, nothing shared but the modules read.
    linear(
        "names",
        steps(ladder, 16, one, 16),
        steps(ladder, 16, one, 32),
        steps(ladder, 16, one, 64),
    );
    // A second entry under a condition: both builds star the same ladder.
    let two = r#"{ "development": "./dev.js", "default": "./index.js" }"#;
    let with_dev: Graph = |n| {
        let mut files: Vec<(String, String)> = (0..n)
            .flat_map(|level| {
                let text = if level + 1 == n {
                    "export const other = 1;\n".to_owned()
                } else {
                    format!(
                        "export * from \"./a{}.js\";\nexport * from \"./b{}.js\";\n",
                        level + 1,
                        level + 1
                    )
                };
                [
                    (format!("node_modules/pkg/a{level}.js"), text.clone()),
                    (format!("node_modules/pkg/b{level}.js"), text),
                ]
            })
            .collect();
        for entry in ["index.js", "dev.js"] {
            files.push((
                format!("node_modules/pkg/{entry}"),
                "export * from \"./a0.js\";\nexport * from \"./b0.js\";\n".to_owned(),
            ));
        }
        files
    };
    linear(
        "two builds",
        steps(with_dev, 16, two, 1),
        steps(with_dev, 32, two, 1),
        steps(with_dev, 64, two, 1),
    );
    assert!(steps(star_chain, 20_000, one, 1) > 20_000);
    assert!(steps(named_chain, 20_000, one, 1) > 20_000);
}

// removed-api:begin
/// The module half (`Resolver::runtime_module`): a subpath no installed copy's `exports`
/// names, with no pattern that could, loads nowhere (`solid-js/web` under Solid 2.0.4); a
/// subpath every copy maps to existing files loads; anything else is unknown with its reason,
/// under the same importer conditions as the names.
#[test]
fn a_module_no_copy_exports() {
    use solid_project::RuntimeModule::{Loads, NotExported, Unknown};
    let solid = package(
        "solid-js",
        r#"{ ".": { "browser": "./dist/solid.js", "default": "./dist/server.js" }, "./internal": "./dist/internal.js", "./package.json": "./package.json" }"#,
    );
    let (fixture, resolver) = fixture(&[
        ("node_modules/solid-js/package.json", &solid),
        (
            "node_modules/solid-js/dist/solid.js",
            "export const a = 1;\n",
        ),
        (
            "node_modules/solid-js/dist/server.js",
            "export const a = 1;\n",
        ),
        (
            "node_modules/solid-js/dist/internal.js",
            "export const i = 1;\n",
        ),
        (
            "node_modules/patterned/package.json",
            &package("patterned", r#"{ ".": "./index.js", "./*": "./lib/*.js" }"#),
        ),
        ("node_modules/patterned/index.js", "export const p = 1;\n"),
        (
            "node_modules/single/package.json",
            &package("single", r#""./index.js""#),
        ),
        ("node_modules/single/index.js", "export const s = 1;\n"),
        (
            "node_modules/gone/package.json",
            &package("gone", r#"{ ".": "./index.js", "./web": "./missing.js" }"#),
        ),
        ("node_modules/gone/index.js", "export const g = 1;\n"),
    ]);
    let main = fixture.path("src/main.js");
    for (specifier, expected) in [
        ("solid-js/web", NotExported),
        ("solid-js/store", NotExported),
        ("solid-js/h", NotExported),
        ("solid-js", Loads),
        ("solid-js/internal", Loads),
        ("single/web", NotExported),
        ("single", Loads),
        ("patterned/web", Unknown(RuntimeUnknown::Manifest)),
        // A file the manifest names but no one installed.
        ("gone/web", Unknown(RuntimeUnknown::File)),
        ("absent/web", Unknown(RuntimeUnknown::NotInstalled)),
        ("./local.js", Unknown(RuntimeUnknown::Specifier)),
    ] {
        assert_eq!(
            resolver.runtime_module(&main, specifier),
            expected,
            "{specifier}"
        );
    }
    // The importer's own conditions: a TypeScript dialect, a path mapping.
    assert_eq!(
        resolver.runtime_module(&fixture.path("src/main.ts"), "solid-js/web"),
        Unknown(RuntimeUnknown::Transformed)
    );
    fixture.write(
        "jsconfig.json",
        r#"{ "compilerOptions": { "paths": { "solid-js/*": ["./shim/*"] } } }"#,
    );
    resolver.invalidate(&[&fixture.path("jsconfig.json")]);
    assert_eq!(
        resolver.runtime_module(&main, "solid-js/web"),
        Unknown(RuntimeUnknown::PathMapping)
    );
}

/// Every installed copy must agree: one that exports the subpath and one that does not leave it
/// unknown; read again once the resolver's caches are dropped.
#[test]
fn a_module_every_copy_agrees_on() {
    use solid_project::RuntimeModule::{Loads, NotExported, Unknown};
    let without = package("pkg", r#"{ ".": "./index.js" }"#);
    let with = package("pkg", r#"{ ".": "./index.js", "./web": "./web.js" }"#);
    let (fixture, resolver) = fixture(&[
        ("node_modules/pkg/package.json", &without),
        ("node_modules/pkg/index.js", "export const x = 1;\n"),
        ("app/node_modules/pkg/package.json", &with),
        ("app/node_modules/pkg/index.js", "export const x = 1;\n"),
        ("app/node_modules/pkg/web.js", "export const w = 1;\n"),
    ]);
    assert_eq!(
        resolver.runtime_module(&fixture.path("app/src/main.js"), "pkg/web"),
        Unknown(RuntimeUnknown::Conditions)
    );
    // From the root too, whose own ancestors hold one copy: a build rooted in `app` may load
    // the other for it (sol-pr32 2).
    let main = fixture.path("src/main.js");
    assert_eq!(
        resolver.runtime_module(&main, "pkg/web"),
        Unknown(RuntimeUnknown::Conditions)
    );
    fixture.write("node_modules/pkg/package.json", &with);
    fixture.write("node_modules/pkg/web.js", "export const w = 1;\n");
    assert_eq!(
        resolver.runtime_module(&main, "pkg/web"),
        Unknown(RuntimeUnknown::Conditions),
        "kept until told"
    );
    resolver.invalidate_all();
    assert_eq!(resolver.runtime_module(&main, "pkg/web"), Loads);
    // And when no copy has it.
    fixture.write("node_modules/pkg/package.json", &without);
    fixture.write("app/node_modules/pkg/package.json", &without);
    resolver.invalidate_all();
    assert_eq!(resolver.runtime_module(&main, "pkg/web"), NotExported);
}
// removed-api:end
