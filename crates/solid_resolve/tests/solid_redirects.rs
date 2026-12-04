//! `Resolver::solid_redirects` (opus-pr23-r2 B1): the Solid specifiers that, written in a
//! file, `NodeResolver` does not send to that package's installed copy. Every way a project
//! names another module `solid-js`: `paths` (exact, wildcard, in an extended, referenced or
//! ancestor config, in a `jsconfig.json`), `baseUrl`, a workspace package, a linked directory,
//! a package installed under the name, a `browser` field; and what is no redirect: the
//! package as npm, pnpm and a hoisting workspace install it, an alias of the project's own
//! sources, and a package that is not installed (the host's premise stands).

mod support;

use solid_project::Resolver;
use solid_resolve::{NodeResolver, Platform, ResolveOptions};
use solid_semantic::calls::{Redirected, SolidPackage};
use support::Fixture;

const SOLID_JS: &str = r#"{ "name": "solid-js", "version": "2.0.4", "type": "module",
    "exports": { ".": { "worker": "./dist/server.js", "browser": "./dist/solid.js", "node": "./dist/server.js", "default": "./dist/solid.js" } } }"#;
const SIGNALS: &str = r#"{ "name": "@solidjs/signals", "version": "2.0.4", "type": "module",
    "exports": { ".": "./dist/prod/index.js" } }"#;
const WEB: &str = r#"{ "name": "@solidjs/web", "version": "2.0.4", "type": "module",
    "exports": { ".": { "worker": "./dist/server.js", "browser": "./dist/web.js", "node": "./dist/server.js", "default": "./dist/web.js" } } }"#;
const VIEW: &str = "import { createEffect } from 'solid-js';\ncreateEffect(() => 1);\n";

/// Solid 2.0.4's three packages as npm installs them under `prefix`, then `files`.
fn installed(prefix: &str, files: &[(&str, &str)]) -> Fixture {
    let at = |path: &str| format!("{prefix}node_modules/{path}");
    let mut all: Vec<(String, &str)> = vec![
        (at("solid-js/package.json"), SOLID_JS),
        (at("solid-js/dist/solid.js"), "export {};"),
        (at("solid-js/dist/server.js"), "export {};"),
        (at("@solidjs/signals/package.json"), SIGNALS),
        (at("@solidjs/signals/dist/prod/index.js"), "export {};"),
        (at("@solidjs/web/package.json"), WEB),
        (at("@solidjs/web/dist/web.js"), "export {};"),
        (at("@solidjs/web/dist/server.js"), "export {};"),
    ];
    all.extend(files.iter().map(|(path, text)| ((*path).to_owned(), *text)));
    let all: Vec<(&str, &str)> = all
        .iter()
        .map(|(path, text)| (path.as_str(), *text))
        .collect();
    Fixture::new(&all)
}

fn redirects(fixture: &Fixture, options: ResolveOptions, file: &str) -> Redirected {
    NodeResolver::new(options).solid_redirects(&fixture.path(file))
}

fn of(packages: &[SolidPackage]) -> Redirected {
    packages
        .iter()
        .fold(Redirected::NONE, |set, package| set.with(*package))
}

/// Under every option set the hosts use: the command line's lazy resolution, either platform,
/// packages off.
fn every(fixture: &Fixture, file: &str, expected: Redirected, why: &str) {
    for options in [
        ResolveOptions::default(),
        ResolveOptions {
            lazy: true,
            ..ResolveOptions::default()
        },
        ResolveOptions {
            platform: Platform::Node,
            ..ResolveOptions::default()
        },
        ResolveOptions {
            conditions: Some(vec!["development".to_owned()]),
            ..ResolveOptions::default()
        },
        ResolveOptions {
            packages: false,
            ..ResolveOptions::default()
        },
    ] {
        assert_eq!(
            redirects(fixture, options.clone(), file),
            expected,
            "{why}: {file} under {options:?}"
        );
    }
}

#[test]
fn the_installed_packages_are_solid_s() {
    let fixture = installed(
        "",
        &[
            ("src/view.jsx", VIEW),
            ("src/view.tsx", VIEW),
            ("src/deep/er/view.jsx", VIEW),
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true } }"#,
            ),
        ],
    );
    for file in ["src/view.jsx", "src/view.tsx", "src/deep/er/view.jsx"] {
        every(&fixture, file, Redirected::NONE, "installed");
    }
    // An alias of the project's own sources is not Solid's.
    let fixture = installed(
        "",
        &[
            ("src/view.jsx", VIEW),
            ("src/lib/a.js", "export {};"),
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "baseUrl": ".", "paths": { "@/*": ["./src/*"], "~/*": ["./src/*"], "solid-jsx": ["./src/lib/a.js"], "@solidjs/router": ["./src/lib/a.js"] } } }"#,
            ),
        ],
    );
    every(&fixture, "src/view.jsx", Redirected::NONE, "own aliases");
}

/// Not installed (a checkout before `npm install`, the corpus): nothing says the import is
/// not Solid's, and the host's premise is that it is.
#[test]
fn a_package_that_is_not_installed_keeps_the_premise() {
    let fixture = Fixture::new(&[("src/view.jsx", VIEW), ("package.json", "{}")]);
    every(&fixture, "src/view.jsx", Redirected::NONE, "not installed");
    // Resolution off: this resolver reads nothing.
    assert_eq!(
        redirects(&fixture, ResolveOptions::disabled(), "src/view.jsx"),
        Redirected::NONE
    );
}

/// pnpm's layout (the package's real path is under `.pnpm/<name>@<version>/node_modules`), and
/// a workspace whose root holds the packages.
#[test]
fn pnpm_and_hoisted_installs_are_solid_s() {
    let fixture = Fixture::new(&[
        (
            "node_modules/.pnpm/solid-js@2.0.4/node_modules/solid-js/package.json",
            SOLID_JS,
        ),
        (
            "node_modules/.pnpm/solid-js@2.0.4/node_modules/solid-js/dist/solid.js",
            "export {};",
        ),
        (
            "node_modules/.pnpm/solid-js@2.0.4/node_modules/solid-js/dist/server.js",
            "export {};",
        ),
        (
            "node_modules/solid-js",
            "@link .pnpm/solid-js@2.0.4/node_modules/solid-js",
        ),
        (
            "node_modules/.pnpm/@solidjs+web@2.0.4/node_modules/@solidjs/web/package.json",
            WEB,
        ),
        (
            "node_modules/.pnpm/@solidjs+web@2.0.4/node_modules/@solidjs/web/dist/web.js",
            "export {};",
        ),
        (
            "node_modules/.pnpm/@solidjs+web@2.0.4/node_modules/@solidjs/web/dist/server.js",
            "export {};",
        ),
        (
            "node_modules/@solidjs/web",
            "@link ../.pnpm/@solidjs+web@2.0.4/node_modules/@solidjs/web",
        ),
        ("apps/web/package.json", r#"{ "name": "web" }"#),
        ("apps/web/src/view.jsx", VIEW),
        ("src/view.jsx", VIEW),
    ]);
    for file in ["src/view.jsx", "apps/web/src/view.jsx"] {
        every(&fixture, file, Redirected::NONE, "pnpm");
    }
}

/// opus-pr23-r2 B1's reproducer, and its siblings: every way a `tsconfig.json` or
/// `jsconfig.json` maps the specifier.
#[test]
fn path_mappings_redirect() {
    let solid_js = of(&[SolidPackage::SolidJs]);
    let compat = ("compat.js", "export {};");
    for (why, files, expected) in [
        (
            "B1: an exact `paths` key",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "baseUrl": ".", "paths": { "solid-js": ["./compat.js"], "solid-real": ["./node_modules/solid-js/dist/solid.js"] } } }"#,
            )],
            solid_js,
        ),
        (
            "`paths` without `baseUrl`",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-js": ["./compat.js"] } } }"#,
            )],
            solid_js,
        ),
        (
            "a config that does not hold the JavaScript file (no `allowJs`): a bundler applies it all the same",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "paths": { "solid-js": ["./compat.js"] } } }"#,
            )],
            solid_js,
        ),
        (
            "a wildcard that matches every Solid specifier",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "paths": { "*": ["./shims/*"] } } }"#,
            )],
            Redirected::ALL,
        ),
        (
            "a scope wildcard",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "paths": { "@solidjs/*": ["./shims/*"] } } }"#,
            )],
            of(&[SolidPackage::Signals, SolidPackage::Web]),
        ),
        (
            "`@solidjs/web` alone",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "paths": { "@solidjs/web": ["./compat.js"] } } }"#,
            )],
            of(&[SolidPackage::Web]),
        ),
        (
            "a `jsconfig.json`",
            vec![(
                "jsconfig.json",
                r#"{ "compilerOptions": { "paths": { "solid-js": ["./compat.js"] } } }"#,
            )],
            solid_js,
        ),
        (
            "an extended config's `paths`",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "extends": "./config/base.json", "compilerOptions": { "allowJs": true } }"#,
                ),
                (
                    "config/base.json",
                    r#"{ "compilerOptions": { "paths": { "solid-js": ["../compat.js"] } } }"#,
                ),
            ],
            solid_js,
        ),
        (
            "a referenced config's `paths` (Vite's `tsconfig.app.json`)",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }"#,
                ),
                (
                    "tsconfig.app.json",
                    r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-js": ["./compat.js"] } }, "include": ["src"] }"#,
                ),
            ],
            solid_js,
        ),
        (
            "`baseUrl` with a file of that name",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "baseUrl": "./shims" } }"#,
                ),
                ("shims/solid-js.js", "export {};"),
            ],
            solid_js,
        ),
        (
            "`baseUrl` with a directory of that name",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "baseUrl": "./shims" } }"#,
                ),
                ("shims/@solidjs/web/index.js", "export {};"),
            ],
            of(&[SolidPackage::Web]),
        ),
        (
            "`baseUrl` that holds no such name",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "baseUrl": "./src" } }"#,
            )],
            Redirected::NONE,
        ),
    ] {
        let mut all = vec![("src/view.jsx", VIEW), ("src/view.tsx", VIEW), compat];
        all.extend(files);
        let fixture = installed("", &all);
        for file in ["src/view.jsx", "src/view.tsx"] {
            every(&fixture, file, expected, why);
        }
    }
}

/// Per file: the config above one package of a workspace says nothing of its sibling.
#[test]
fn a_redirect_is_the_importer_s() {
    let fixture = installed(
        "",
        &[
            ("apps/compat/src/view.jsx", VIEW),
            ("apps/compat/compat.js", "export {};"),
            (
                "apps/compat/tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-js": ["./compat.js"] } } }"#,
            ),
            ("apps/web/src/view.jsx", VIEW),
            (
                "apps/web/tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true } }"#,
            ),
        ],
    );
    let resolver = NodeResolver::new(ResolveOptions::default());
    assert_eq!(
        resolver.solid_redirects(&fixture.path("apps/compat/src/view.jsx")),
        of(&[SolidPackage::SolidJs])
    );
    assert_eq!(
        resolver.solid_redirects(&fixture.path("apps/web/src/view.jsx")),
        Redirected::NONE
    );
    // A package's own file is never asked of: no rule runs there.
    assert_eq!(
        resolver.solid_redirects(&fixture.path("node_modules/solid-js/dist/solid.js")),
        Redirected::NONE
    );
}

/// A module of that name that is not the installed package: a workspace package, a linked
/// directory, another package installed under the name (`"solid-js": "npm:other@1"`), a copy
/// nested in another package, a `browser` field's replacement.
#[test]
fn another_module_under_the_name_redirects() {
    let solid_js = of(&[SolidPackage::SolidJs]);
    // A workspace package named `solid-js` (a fork, a shim, Solid's own repository): its
    // sources, which a build compiles.
    let fixture = installed(
        "",
        &[
            (
                "package.json",
                r#"{ "private": true, "workspaces": ["packages/*"] }"#,
            ),
            ("packages/app/package.json", r#"{ "name": "app" }"#),
            ("packages/app/src/view.jsx", VIEW),
            ("packages/app/node_modules/solid-js", "@link ../../solid"),
            (
                "packages/solid/package.json",
                r#"{ "name": "solid-js", "type": "module", "exports": { ".": "./src/index.js" } }"#,
            ),
            ("packages/solid/src/index.js", "export {};"),
            ("src/view.jsx", VIEW),
        ],
    );
    every(
        &fixture,
        "packages/app/src/view.jsx",
        solid_js,
        "workspace package",
    );
    every(
        &fixture,
        "src/view.jsx",
        Redirected::NONE,
        "the root's is installed",
    );

    // `npm link` / `"solid-js": "link:../my-solid"`: the real path is outside `node_modules`.
    let fixture = Fixture::new(&[
        ("app/src/view.jsx", VIEW),
        ("app/node_modules/solid-js", "@link ../../my-solid"),
        ("my-solid/package.json", SOLID_JS),
        ("my-solid/dist/solid.js", "export {};"),
        ("my-solid/dist/server.js", "export {};"),
    ]);
    every(&fixture, "app/src/view.jsx", solid_js, "linked directory");

    // `"solid-js": "npm:solid-compat@1"`: installed under the name, another package.
    let fixture = Fixture::new(&[
        ("src/view.jsx", VIEW),
        (
            "node_modules/solid-js/package.json",
            r#"{ "name": "solid-compat", "version": "1.0.0", "type": "module", "exports": { ".": "./index.js" } }"#,
        ),
        ("node_modules/solid-js/index.js", "export {};"),
    ]);
    every(&fixture, "src/view.jsx", solid_js, "npm alias");

    // A manifest with no name.
    let fixture = Fixture::new(&[
        ("src/view.jsx", VIEW),
        (
            "node_modules/solid-js/package.json",
            r#"{ "main": "./index.js" }"#,
        ),
        ("node_modules/solid-js/index.js", "export {};"),
    ]);
    every(&fixture, "src/view.jsx", solid_js, "unnamed manifest");
}

/// A `browser` field replacing the package, in the importer's own `package.json`: a browser
/// build loads the replacement (this resolver's browser platform follows it).
#[test]
fn a_browser_field_replacement_redirects() {
    let fixture = installed(
        "",
        &[
            (
                "package.json",
                r#"{ "name": "app", "browser": { "solid-js": "./compat.js" } }"#,
            ),
            ("compat.js", "export {};"),
            ("src/view.jsx", VIEW),
        ],
    );
    assert_eq!(
        redirects(&fixture, ResolveOptions::default(), "src/view.jsx"),
        of(&[SolidPackage::SolidJs])
    );
}

/// The answer is kept per directory and config until the caches are dropped: a config edit
/// (the host's `Project::invalidate`) is seen.
#[test]
fn a_config_edit_is_seen() {
    let fixture = installed(
        "",
        &[
            ("src/view.jsx", VIEW),
            ("compat.js", "export {};"),
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true } }"#,
            ),
        ],
    );
    let resolver = NodeResolver::new(ResolveOptions::default());
    let view = fixture.path("src/view.jsx");
    assert_eq!(resolver.solid_redirects(&view), Redirected::NONE);
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-js": ["./compat.js"] } } }"#,
    );
    resolver.invalidate(&[&fixture.path("tsconfig.json")]);
    assert_eq!(
        resolver.solid_redirects(&view),
        of(&[SolidPackage::SolidJs])
    );
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "allowJs": true } }"#,
    );
    resolver.invalidate(&[&fixture.path("tsconfig.json")]);
    assert_eq!(resolver.solid_redirects(&view), Redirected::NONE);
}

/// Cost: one answer per (directory, config), whatever the number of files: the resolutions
/// asked and the file-system probes (`solid_kernel::work` counts each, never timed) for 2,000
/// files of one directory are those for 8,000.
#[test]
fn one_answer_per_directory() {
    let fixture = installed("", &[("src/view.jsx", VIEW)]);
    let probes = |count: usize| {
        let resolver = NodeResolver::new(ResolveOptions::default());
        solid_kernel::work::counted(|| {
            for index in 0..count {
                assert_eq!(
                    resolver.solid_redirects(&fixture.path(&format!("src/view{index}.jsx"))),
                    Redirected::NONE
                );
            }
        })
        .0
    };
    let (small, large) = (probes(2_000), probes(8_000));
    eprintln!("scaling: solid_redirects, one directory | 2,000 / 8,000 files | {small} | {large}");
    assert!(small > 0, "no probe counted");
    assert_eq!(small, large, "probes for 2,000 files, then for 8,000");
}
