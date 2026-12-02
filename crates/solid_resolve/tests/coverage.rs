//! The coverage fact (`solid_project::JsPrograms`, `Project::programs`; ARCHITECTURE.md D12):
//! whether TypeScript checks a JavaScript file with no pragma, from every config of the
//! workspace and the import graph. Each layout is the gate reports' (gate2-pr32 §1, gate2-pr27
//! B1): a sibling directory's program importing the file, a solution's referenced projects, a
//! named `tsconfig.app.json`, a file an `exclude` leaves out but a checked import brings in,
//! `jsconfig.json`, `checkJs` without `allowJs`. Every "checked" and "unchecked" below was
//! recorded from `typescript@7.0.2`: `tsc -p <config>` for each config of the layout, a
//! JavaScript file holding `const n = 1; n.foo;` counted checked when some config reports
//! TS2339 in it.

mod support;

use solid_project::{Checks, JsPrograms, Project, Resolver, TypeScope};
use solid_resolve::{NodeResolver, ResolveOptions};
use support::Fixture;

const BAD: &str = "const n = 1; n.foo;\nexport {};\n";

/// The coverage of `files`' JavaScript files in a project holding the fixture's files, the
/// fixture's root the workspace (`None`: no workspace given).
fn coverage(files: &[(&str, &str)], workspace: bool) -> Vec<(String, TypeScope)> {
    coverage_with(
        files,
        if workspace {
            Given::Roots
        } else {
            Given::Nothing
        },
    )
}

/// How the host gives the workspace.
#[derive(Clone, Copy)]
enum Given {
    Nothing,
    /// Its roots: the resolver walks them for configs when a JavaScript file first asks.
    Roots,
    /// Its roots and the configs the host's own walk found (`solid-check`): read on a thread
    /// of their own from the start, a JavaScript file asked before that is done answered
    /// provisionally and asked again when the load propagates.
    Configs,
}

fn coverage_with(files: &[(&str, &str)], given: Given) -> Vec<(String, TypeScope)> {
    let fixture = Fixture::new(files);
    let resolver = NodeResolver::new(ResolveOptions::default());
    let resolver = match given {
        Given::Nothing => resolver,
        Given::Roots => resolver.with_workspace(vec![fixture.root.clone()]),
        Given::Configs => {
            let configs = files
                .iter()
                .filter(|(path, _)| {
                    solid_resolve::is_config_name(path.rsplit('/').next().unwrap_or(path))
                })
                .map(|(path, _)| fixture.root.join(path))
                .collect();
            resolver.with_workspace_configs(vec![fixture.root.clone()], configs, Vec::new())
        }
    };
    let mut project = Project::with_checks(resolver, Checks::default());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut found: Vec<(String, TypeScope)> = files
        .iter()
        .filter(|(path, _)| path.ends_with(".js"))
        .map(|(path, _)| ((*path).to_owned(), project.programs(&fixture.path(path))))
        .collect();
    found.sort();
    found
}

fn expect(pairs: &[(&str, TypeScope)]) -> Vec<(String, TypeScope)> {
    let mut pairs: Vec<(String, TypeScope)> = pairs
        .iter()
        .map(|(path, scope)| ((*path).to_owned(), *scope))
        .collect();
    pairs.sort();
    pairs
}

use TypeScope::{Checked, Unchecked, Unknown};

/// A layout's name, its files, and each JavaScript file's coverage.
type Layout = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    Vec<(&'static str, TypeScope)>,
);

#[test]
fn layouts_agree_with_tsc() {
    let cases: Vec<Layout> = vec![
        (
            "a sibling directory's program imports the file (through another JS file too)",
            vec![
                (
                    "app/tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("app/src/main.ts", "import '../../shared/used.js';\n"),
                (
                    "shared/used.js",
                    "import './deep.js';\nconst n = 1; n.foo;\nexport {};\n",
                ),
                ("shared/deep.js", BAD),
                ("shared/alone.js", BAD),
            ],
            vec![
                ("shared/used.js", Checked),
                ("shared/deep.js", Checked),
                // tsc: unchecked; only an import the graph may not hold could bring it in.
                ("shared/alone.js", Unknown),
            ],
        ),
        (
            "a solution's referenced projects",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./packages/a" }, { "path": "./packages/b" }] }"#,
                ),
                (
                    "packages/a/tsconfig.json",
                    r#"{ "compilerOptions": { "composite": true, "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("packages/a/src/x.js", BAD),
                (
                    "packages/b/tsconfig.json",
                    r#"{ "compilerOptions": { "composite": true, "allowJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("packages/b/src/z.js", BAD),
            ],
            vec![
                ("packages/a/src/x.js", Checked),
                // tsc: unchecked (b does not check JavaScript); unknown as above.
                ("packages/b/src/z.js", Unknown),
            ],
        ),
        (
            "a named tsconfig.app.json, no tsconfig.json",
            vec![
                (
                    "tsconfig.app.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("src/a.js", BAD),
                ("other/b.js", BAD),
            ],
            // tsc: `other/b.js` unchecked; unknown as above.
            vec![("src/a.js", Checked), ("other/b.js", Unknown)],
        ),
        (
            "excluded, but a checked file imports it",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "exclude": ["src/legacy"] }"#,
                ),
                ("src/main.ts", "import './legacy/x.js';\n"),
                ("src/legacy/x.js", BAD),
                ("src/legacy/y.js", BAD),
            ],
            // tsc: `y.js` unchecked; unknown as above.
            vec![("src/legacy/x.js", Checked), ("src/legacy/y.js", Unknown)],
        ),
        (
            "jsconfig.json without checkJs",
            vec![
                (
                    "jsconfig.json",
                    r#"{ "compilerOptions": { "noEmit": true } }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Unchecked)],
        ),
        (
            "jsconfig.json with checkJs",
            vec![
                (
                    "jsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Checked)],
        ),
        (
            "checkJs without allowJs",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Checked)],
        ),
        (
            "allowJs alone: a TypeScript file's import is not checked",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("src/main.ts", "import '../lib/x.js';\n"),
                ("lib/x.js", BAD),
            ],
            vec![("lib/x.js", Unchecked)],
        ),
        (
            "no config at all",
            vec![("src/a.js", BAD)],
            vec![("src/a.js", Unchecked)],
        ),
    ];
    for (name, files, expected) in cases {
        assert_eq!(coverage(&files, true), expect(&expected), "{name}");
        assert_eq!(
            coverage_with(&files, Given::Configs),
            expect(&expected),
            "{name}, the configs given"
        );
    }
}

/// What a host cannot know stays unknown: without a workspace, a file no checking config
/// includes; with one, a file only a program whose files lie outside the workspace may import.
#[test]
fn unknown_where_the_host_cannot_tell() {
    // No workspace given: the nearest config still proves "checked", nothing proves the rest.
    let files = [
        (
            "app/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true }, "include": ["src"] }"#,
        ),
        ("app/src/main.ts", "import '../../shared/used.js';\n"),
        ("app/src/a.js", BAD),
        ("shared/used.js", BAD),
    ];
    assert_eq!(
        coverage(&files, false),
        expect(&[("app/src/a.js", Checked), ("shared/used.js", Unknown)])
    );
    assert_eq!(
        coverage(&[("src/a.js", BAD)], false),
        expect(&[("src/a.js", Unknown)])
    );
    // A checking program in the workspace that includes files outside it.
    let files = [
        (
            "ws/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true }, "include": ["src", "../outside"] }"#,
        ),
        ("ws/src/main.ts", "export {};\n"),
        ("ws/lib/x.js", BAD),
        ("outside/y.ts", "import '../ws/lib/x.js';\n"),
    ];
    let fixture = Fixture::new(&files);
    let resolver =
        NodeResolver::new(ResolveOptions::default()).with_workspace(vec![fixture.root.join("ws")]);
    assert_eq!(
        resolver.js_programs(&fixture.path("ws/lib/x.js")),
        JsPrograms::Unknown
    );
}

/// A host that does not hold the import graph (the Vite plugin's `checksJs`, per file): where
/// a checking program exists that does not include the file, its imports decide
/// (`JsPrograms::Imported`), which such a host reads as unknown.
#[test]
fn per_file_answers() {
    let files = [
        (
            "app/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true }, "include": ["src"] }"#,
        ),
        ("app/src/main.ts", "import '../../shared/used.js';\n"),
        ("app/src/a.js", BAD),
        ("shared/used.js", BAD),
        ("node_modules/pkg/index.js", BAD),
    ];
    let fixture = Fixture::new(&files);
    let resolver =
        NodeResolver::new(ResolveOptions::default()).with_workspace(vec![fixture.root.clone()]);
    let answer = |path: &str| resolver.js_programs(&fixture.path(path));
    assert_eq!(answer("app/src/a.js"), JsPrograms::Checked);
    assert_eq!(answer("shared/used.js"), JsPrograms::Imported);
    assert_eq!(answer("node_modules/pkg/index.js"), JsPrograms::Unchecked);
    // No checking program: known unchecked, per file too.
    let fixture = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "strict": true } }"#,
        ),
        ("src/a.js", BAD),
    ]);
    let resolver =
        NodeResolver::new(ResolveOptions::default()).with_workspace(vec![fixture.root.clone()]);
    assert_eq!(
        resolver.js_programs(&fixture.path("src/a.js")),
        JsPrograms::Unchecked
    );
}

/// A config edit is read again: `Project::invalidate` with the config's path rescopes the
/// JavaScript files (here, `checkJs` turned on makes an imported file checked).
#[test]
fn a_config_edit_rescopes() {
    let fixture = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true }, "include": ["src"] }"#,
        ),
        ("src/main.ts", "import '../lib/x.js';\n"),
        ("lib/x.js", BAD),
    ]);
    let resolver =
        NodeResolver::new(ResolveOptions::default()).with_workspace(vec![fixture.root.clone()]);
    let mut project = Project::with_checks(resolver, Checks::default());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let x = fixture.path("lib/x.js");
    assert_eq!(project.programs(&x), Unchecked);
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true }, "include": ["src"] }"#,
    );
    let config = fixture.path("tsconfig.json");
    project.invalidate(&[config.as_str()]);
    assert_eq!(project.programs(&x), Checked);
}

/// A base config that others only `extends` (`tsconfig.base.json`) is not a program: its
/// `checkJs` reaches the files of the configs extending it, not every file under it (`tools/b.js`
/// is unchecked for tsc, and unknown here since a checking program exists).
#[test]
fn a_base_config_is_no_program() {
    let files = [
        (
            "tsconfig.base.json",
            r#"{ "compilerOptions": { "checkJs": true } }"#,
        ),
        (
            "app/tsconfig.json",
            r#"{ "extends": "../tsconfig.base.json", "include": ["src"] }"#,
        ),
        ("app/src/a.js", BAD),
        ("tools/b.js", BAD),
    ];
    assert_eq!(
        coverage(&files, true),
        expect(&[("app/src/a.js", Checked), ("tools/b.js", Unknown)])
    );
}

/// The coverage of the fixture's JavaScript files with the workspace's roots at `roots`
/// (relative to the fixture), the project holding the files under them.
fn coverage_at(files: &[(&str, &str)], roots: &[&str]) -> Vec<(String, TypeScope)> {
    let fixture = Fixture::new(files);
    let roots: Vec<_> = roots.iter().map(|root| fixture.root.join(root)).collect();
    let resolver = NodeResolver::new(ResolveOptions::default()).with_workspace(roots.clone());
    let mut project = Project::with_checks(resolver, Checks::default());
    let sources: Vec<(String, String)> = fixture
        .sources()
        .into_iter()
        .filter(|(path, _)| {
            roots
                .iter()
                .any(|root| path.starts_with(&*root.to_string_lossy()))
        })
        .collect();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut found: Vec<(String, TypeScope)> = files
        .iter()
        .filter(|(path, _)| path.ends_with(".js"))
        .map(|(path, _)| ((*path).to_owned(), project.programs(&fixture.path(path))))
        .collect();
    found.sort();
    found
}

/// Review fixes round 2 (rev-pr38 U1–U8): a layout where `tsc` checks a JavaScript file that
/// the import graph or the configs read cannot show is never answered unchecked. Each `tsc`
/// verdict was recorded with `typescript@7.0.2` (`tsc -p <config> --noEmit` for every config of
/// the layout, TS2339 in the file): every file below is checked by some config.
#[test]
fn never_unchecked_where_tsc_checks() {
    let cases: Vec<Layout> = vec![
        (
            // U1: `tsc -p .` opens `tsconfig.json`, whatever extends it.
            "an extended tsconfig.json is a program",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"], "exclude": ["src/vendor"] }"#,
                ),
                ("tsconfig.build.json", r#"{ "extends": "./tsconfig.json" }"#),
                (
                    "src/main.js",
                    "import './vendor/v.js';\nconst n = 1; n.foo;\nexport {};\n",
                ),
                ("src/vendor/v.js", BAD),
            ],
            vec![("src/main.js", Checked), ("src/vendor/v.js", Checked)],
        ),
        (
            // U1, extended from another directory (`../tsconfig.json`).
            "an extended tsconfig.json is a program, extended from below",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"], "exclude": ["src/vendor"] }"#,
                ),
                (
                    "build/tsconfig.json",
                    r#"{ "extends": "../tsconfig.json" }"#,
                ),
                (
                    "src/main.js",
                    "import './vendor/v.js';\nconst n = 1; n.foo;\nexport {};\n",
                ),
                ("src/vendor/v.js", BAD),
            ],
            vec![("src/main.js", Checked), ("src/vendor/v.js", Checked)],
        ),
        (
            // U2: the project graph loads no `.mts`.
            "a .mts importer",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true, "module": "nodenext" }, "include": ["src"] }"#,
                ),
                ("src/main.mts", "import '../lib/x.js';\n"),
                ("lib/x.js", BAD),
            ],
            vec![("lib/x.js", Unknown)],
        ),
        (
            // U2: nor a `.d.ts`.
            "a .d.ts importer through typeof import()",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("src/env.d.ts", "type X = typeof import('../lib/x.js');\n"),
                ("lib/x.js", BAD),
            ],
            vec![("lib/x.js", Unknown)],
        ),
        (
            // U3: the scanner records no JSDoc import.
            "a JSDoc @import",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                (
                    "src/a.js",
                    "/** @import { Y } from '../lib/x.js' */\nexport {};\n",
                ),
                ("lib/x.js", BAD),
            ],
            vec![("src/a.js", Checked), ("lib/x.js", Unknown)],
        ),
        (
            // U4: a `paths` alias the graph resolves: followed.
            "a paths alias",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true, "paths": { "@lib/*": ["./lib/*"] } }, "include": ["src"] }"#,
                ),
                ("src/main.ts", "import '@lib/x.js';\n"),
                ("lib/x.js", BAD),
            ],
            vec![("lib/x.js", Checked)],
        ),
        (
            // U4: a symlinked workspace package, resolved to its real path: followed (left
            // deferred, as `solid-check` leaves it without `--eager-packages`, it stays unknown:
            // `solid_project`'s `tests/checks.rs`).
            "a symlinked workspace package",
            vec![
                (
                    "app/tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true, "module": "esnext", "moduleResolution": "bundler" }, "include": ["src"] }"#,
                ),
                ("app/src/main.ts", "import '@w/b';\n"),
                (
                    "packages/b/package.json",
                    r#"{ "name": "@w/b", "version": "1.0.0", "main": "index.js" }"#,
                ),
                ("packages/b/index.js", BAD),
                ("app/node_modules/@w/b", "@link ../../../packages/b"),
            ],
            vec![("packages/b/index.js", Checked)],
        ),
        (
            // U6: tsc reports TS6053 and still checks the files.
            "an extends of a missing package",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "extends": "@missing/config", "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Unknown)],
        ),
        (
            // U6: TS18000, and still checked.
            "an extends cycle",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "extends": "./tsconfig.b.json", "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("tsconfig.b.json", r#"{ "extends": "./tsconfig.json" }"#),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Unknown)],
        ),
        (
            // U6: TypeScript reads a package's `"tsconfig"` field.
            "an extends through a package's tsconfig field",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "extends": "@cfg/base", "include": ["src"] }"#,
                ),
                (
                    "node_modules/@cfg/base/package.json",
                    r#"{ "name": "@cfg/base", "version": "1.0.0", "tsconfig": "./base.json" }"#,
                ),
                (
                    "node_modules/@cfg/base/base.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Unknown)],
        ),
        (
            // `tsc -p tsconfig.base.json` checks both; the program that extends it does not.
            "a base that checks JavaScript, its program not",
            vec![
                (
                    "tsconfig.base.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#,
                ),
                (
                    "app/tsconfig.json",
                    r#"{ "extends": "../tsconfig.base.json", "compilerOptions": { "checkJs": false }, "include": ["src"] }"#,
                ),
                ("app/src/a.js", BAD),
                ("tools/b.js", BAD),
            ],
            vec![("app/src/a.js", Unknown), ("tools/b.js", Unknown)],
        ),
        (
            // A config in a hidden directory (the tools' walk skips hidden files).
            "a config in a hidden directory",
            vec![
                (
                    ".storybook/tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["../src"] }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Checked)],
        ),
        (
            // An extended file with another name (U10's layout, read at load).
            "an extended base named base.json",
            vec![
                (
                    "base.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#,
                ),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "include": ["src"] }"#,
                ),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Checked)],
        ),
    ];
    for (name, files, expected) in cases {
        assert_eq!(coverage(&files, true), expect(&expected), "{name}");
        assert_eq!(
            coverage_with(&files, Given::Configs),
            expect(&expected),
            "{name}, the configs given"
        );
    }
}

/// U7: TypeScript compares file names without case on macOS and Windows, so an `include` of
/// `Src` holds `src/a.js` there (`typescript@7.0.2` on macOS: checked).
#[test]
fn include_case_follows_the_platform() {
    let files = [
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["Src"] }"#,
        ),
        ("src/a.js", BAD),
    ];
    let expected = if cfg!(any(target_os = "macos", target_os = "windows")) {
        Checked
    } else {
        // A case-sensitive file system: no program includes it, and only an import could.
        Unknown
    };
    assert_eq!(coverage(&files, true), expect(&[("src/a.js", expected)]));
}

/// U8: a monorepo package checked alone (`solid-check packages/shared`, an editor with only that
/// folder open): a sibling package's config that includes it is read from the workspace's root
/// (`pnpm-workspace.yaml`), so the file is not answered unchecked (`typescript@7.0.2`: `tsc -p
/// packages/a` checks `packages/shared/x.js`). A sibling that only imports it stays unknown.
#[test]
fn a_sibling_package_config_is_read_from_the_workspace_root() {
    let files = [
        ("pnpm-workspace.yaml", "packages:\n  - packages/*\n"),
        (
            "packages/a/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src", "../shared"] }"#,
        ),
        ("packages/a/src/m.ts", "export {};\n"),
        ("packages/shared/x.js", BAD),
    ];
    assert_eq!(
        coverage_at(&files, &["packages/shared"]),
        expect(&[("packages/shared/x.js", Checked)])
    );
    let files = [
        ("pnpm-workspace.yaml", "packages:\n  - packages/*\n"),
        (
            "packages/a/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
        ),
        ("packages/a/src/m.ts", "import '../../shared/x.js';\n"),
        ("packages/shared/x.js", BAD),
    ];
    assert_eq!(
        coverage_at(&files, &["packages/shared"]),
        expect(&[("packages/shared/x.js", Unknown)])
    );
    // A repository's root (`.git`) widens the same way.
    let files = [
        (".git/HEAD", "ref: refs/heads/main\n"),
        (
            "app/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src", "../shared"] }"#,
        ),
        ("shared/x.js", BAD),
    ];
    assert_eq!(
        coverage_at(&files, &["shared"]),
        expect(&[("shared/x.js", Checked)])
    );
}

/// U4: with `lazy` resolution (`solid-check` and the LSP without `--eager-packages`), a `paths`
/// alias and a workspace package are deferred imports the graph holds no edge for: the files
/// they name stay unknown (`typescript@7.0.2` checks both), not unchecked.
#[test]
fn deferred_imports_stay_unknown() {
    let alias = vec![
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true, "noEmit": true, "paths": { "@lib/*": ["./lib/*"] } }, "include": ["src"] }"#,
        ),
        ("src/main.ts", "import '@lib/x.js';\n"),
        ("lib/x.js", BAD),
    ];
    let package = vec![
        (
            "app/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true, "noEmit": true, "module": "esnext", "moduleResolution": "bundler" }, "include": ["src"] }"#,
        ),
        ("app/src/main.ts", "import '@w/b';\n"),
        (
            "packages/b/package.json",
            r#"{ "name": "@w/b", "version": "1.0.0", "main": "index.js" }"#,
        ),
        ("packages/b/index.js", BAD),
        ("app/node_modules/@w/b", "@link ../../../packages/b"),
    ];
    for (files, file) in [(alias, "lib/x.js"), (package, "packages/b/index.js")] {
        let fixture = Fixture::new(&files);
        let options = ResolveOptions {
            lazy: true,
            ..ResolveOptions::default()
        };
        let resolver = NodeResolver::new(options).with_workspace(vec![fixture.root.clone()]);
        let mut project = Project::with_checks(resolver, Checks::default());
        let sources = fixture.sources();
        project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
        assert_eq!(project.programs(&fixture.path(file)), Unknown, "{file}");
    }
}
