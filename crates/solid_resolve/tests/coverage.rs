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

/// A repository's root marker: the configs' search there is complete (`crate::programs`).
const GIT: (&str, &str) = (".git/HEAD", "ref: refs/heads/main\n");

/// The coverage of `files`' JavaScript files in a project holding the fixture's files, a
/// repository, the fixture's root the workspace (`None`: no workspace given).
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
    /// Its roots, the configs read on a thread of their own from the start (`solid-check`): a
    /// JavaScript file asked before that is done answered provisionally and asked again when
    /// the load propagates.
    Background,
}

fn coverage_with(files: &[(&str, &str)], given: Given) -> Vec<(String, TypeScope)> {
    let mut all = files.to_vec();
    all.push(GIT);
    let fixture = Fixture::new(&all);
    let resolver = NodeResolver::new(ResolveOptions::default());
    let resolver = match given {
        Given::Nothing => resolver,
        Given::Roots => {
            resolver.set_workspace(vec![fixture.root.clone()]);
            resolver
        }
        Given::Background => resolver.with_workspace(vec![fixture.root.clone()]),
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

/// A resolver of the workspace at `roots`, its configs read on the first question (per-file
/// answers never `Pending`).
fn resolver_at(roots: Vec<std::path::PathBuf>) -> NodeResolver {
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(roots);
    resolver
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
        (
            // Every JSON file is read, whatever its name's characters.
            "JSON files with non-ASCII names",
            vec![
                ("i18n/국가.json", r#"{ "name": "국가" }"#),
                ("i18n/데이터", "{}"),
                ("src/a.js", BAD),
            ],
            vec![("src/a.js", Unchecked)],
        ),
    ];
    for (name, files, expected) in cases {
        assert_eq!(coverage(&files, true), expect(&expected), "{name}");
        assert_eq!(
            coverage_with(&files, Given::Background),
            expect(&expected),
            "{name}, read in the background"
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
    let resolver = resolver_at(vec![fixture.root.join("ws")]);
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
        GIT,
    ];
    let fixture = Fixture::new(&files);
    let resolver = resolver_at(vec![fixture.root.clone()]);
    let answer = |path: &str| resolver.js_programs(&fixture.path(path));
    assert_eq!(answer("app/src/a.js"), JsPrograms::Checked);
    assert_eq!(answer("shared/used.js"), JsPrograms::Imported);
    // A `files` entry or `maxNodeModuleJsDepth` can bring a package's file in.
    assert_eq!(answer("node_modules/pkg/index.js"), JsPrograms::Unknown);
    // No checking program: known unchecked, per file too, a package's file as any.
    let fixture = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "strict": true } }"#,
        ),
        ("src/a.js", BAD),
        ("node_modules/pkg/index.js", BAD),
        GIT,
    ]);
    let resolver = resolver_at(vec![fixture.root.clone()]);
    assert_eq!(
        resolver.js_programs(&fixture.path("src/a.js")),
        JsPrograms::Unchecked
    );
    assert_eq!(
        resolver.js_programs(&fixture.path("node_modules/pkg/index.js")),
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
        GIT,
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
            vec![("src/a.js", Checked)],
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
            vec![("src/a.js", Checked)],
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
            vec![("src/a.js", Checked)],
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
            coverage_with(&files, Given::Background),
            expect(&expected),
            "{name}, read in the background"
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

/// Review fixes round 3 (rev2-pr38): JavaScript is known unchecked only when no JSON file of a
/// completely searched repository sets `checkJs`, so every layout where `tsc` checks the file
/// (`typescript@7.0.2`, as the review recorded it, TS2339 or TS18048 in the file) answers
/// checked or unknown, never unchecked; and the two `include` globs the review found too wide
/// answer unknown where `tsc` leaves the file out.
#[test]
fn rev2_layouts_are_never_wrongly_unchecked() {
    let program =
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#;
    let case_folds = cfg!(any(target_os = "macos", target_os = "windows"));
    let cases: Vec<Layout> = vec![
        (
            "a config in a gitignored directory includes the file",
            vec![
                (".gitignore", "invisible/\n"),
                (
                    "invisible/tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["../src"] }"#,
                ),
                ("src/x.js", BAD),
            ],
            vec![("src/x.js", Checked)],
        ),
        (
            "a named config that is a symbolic link",
            vec![
                ("project.json", program),
                ("tsconfig.app.json", "@link project.json"),
                ("src/x.js", BAD),
            ],
            vec![("src/x.js", Checked)],
        ),
        (
            "a config of any name, opened with tsc -p",
            vec![("project.json", program), ("src/x.js", BAD)],
            vec![("src/x.js", Unknown)],
        ),
        (
            "an upper-case config name",
            vec![("TSCONFIG.APP.JSON", program), ("src/x.js", BAD)],
            vec![("src/x.js", if case_folds { Checked } else { Unknown })],
        ),
        (
            "an option name in another case (TypeScript reads \"CheckJs\")",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "CheckJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("src/x.js", BAD),
            ],
            vec![("src/x.js", Unknown)],
        ),
        (
            "an extended base.json checks, the config extending it does not",
            vec![
                (
                    "base.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "compilerOptions": { "checkJs": false } }"#,
                ),
                ("src/x.js", BAD),
            ],
            vec![("src/x.js", Unknown)],
        ),
        (
            "a package script runs tsc --checkJs",
            vec![
                (
                    "package.json",
                    r#"{ "name": "a", "scripts": { "typecheck": "tsc --checkJs --allowJs --noEmit -p ." } }"#,
                ),
                ("tsconfig.json", r#"{ "include": ["src"] }"#),
                ("src/x.js", BAD),
            ],
            vec![("src/x.js", Unknown)],
        ),
        (
            // `tsc` lists the file and reports nothing: a checked answer would be wrong.
            "noCheck",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noCheck": true, "noEmit": true }, "include": ["src"] }"#,
                ),
                ("src/x.js", BAD),
            ],
            vec![("src/x.js", Unknown)],
        ),
        (
            // `tsc` skips a hidden directory under a wildcard.
            "a wildcard include and a hidden directory",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src/**/*"] }"#,
                ),
                ("src/x.js", BAD),
                ("src/.nested/y.js", BAD),
            ],
            vec![("src/x.js", Checked), ("src/.nested/y.js", Unknown)],
        ),
        (
            // `[1]` is literal for `tsc`.
            "a literal bracket in an include",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src/x[1].js"] }"#,
                ),
                ("src/x[1].js", BAD),
                ("src/x1.js", BAD),
            ],
            vec![("src/x[1].js", Checked), ("src/x1.js", Unknown)],
        ),
    ];
    for (name, files, expected) in cases {
        assert_eq!(coverage(&files, true), expect(&expected), "{name}");
        assert_eq!(
            coverage_with(&files, Given::Background),
            expect(&expected),
            "{name}, read in the background"
        );
    }
}

/// rev2-pr38: a sibling's config can include the checked directory's files wherever the search
/// cannot be complete: a nested repository inside a package manager's workspace, or no marker
/// at all. `tsc -p packages/a` checks `packages/shared/x.js` in both.
#[test]
fn an_incomplete_search_is_never_unchecked() {
    let sibling = (
        "packages/a/tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src", "../shared"] }"#,
    );
    let nested = [
        ("pnpm-workspace.yaml", "packages:\n  - packages/*\n"),
        sibling,
        ("packages/a/src/m.ts", "export {};\n"),
        ("packages/shared/.git/HEAD", "ref: refs/heads/main\n"),
        ("packages/shared/x.js", BAD),
    ];
    assert_eq!(
        coverage_at(&nested, &["packages/shared"]),
        expect(&[("packages/shared/x.js", Unknown)])
    );
    let unmarked = [
        sibling,
        ("packages/a/src/m.ts", "export {};\n"),
        ("packages/shared/x.js", BAD),
    ];
    assert_eq!(
        coverage_at(&unmarked, &["packages/shared"]),
        expect(&[("packages/shared/x.js", Unknown)])
    );
    // Neither checks: still not proven, the search being incomplete.
    let unmarked = [("src/x.js", BAD)];
    assert_eq!(
        coverage_at(&unmarked, &[""]),
        expect(&[("src/x.js", Unknown)])
    );
}

/// #148 and its review (opus-pr155 B1–B5): with no repository the configs' search has no
/// boundary, whatever the directory holds (`tsc -p` of a sibling, a JSON config of another name
/// above it, a Mercurial checkout or a Rush monorepo's root may each check the files). No
/// JavaScript file there is proven unchecked; the resolver says why and what lifts it
/// ([`NodeResolver::coverage_notice`]), and that remedy does lift it. A `package.json` above
/// the root (an `npm i` once run in `$HOME`) never widens the search to it.
#[test]
fn no_repository_is_never_unchecked_and_says_so() {
    let plain = r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "noEmit": true } }"#;
    let checking = |include: &str| {
        format!(
            r#"{{ "compilerOptions": {{ "allowJs": true, "checkJs": true, "strict": true, "noEmit": true }}, "include": ["{include}"] }}"#
        )
    };
    let app = [
        ("app/package.json", r#"{ "name": "app" }"#),
        ("app/tsconfig.json", plain),
        ("app/lib/x.js", BAD),
    ];
    let ask = |extra: &[(&str, &str)], root: &str| {
        let mut files = app.to_vec();
        files.extend_from_slice(extra);
        let fixture = Fixture::new(&files);
        // What the answers rest on: no repository or workspace above the fixture.
        assert!(
            fixture.root.ancestors().all(|above| {
                !above.join(".git").exists()
                    && !above.join("pnpm-workspace.yaml").exists()
                    && !above.join("lerna.json").exists()
            }),
            "the scratch directory lies in a repository or a workspace"
        );
        let resolver = resolver_at(vec![fixture.root.join(root)]);
        let answer = resolver.js_programs(&fixture.path("app/lib/x.js"));
        (answer, resolver.coverage_notice(), fixture)
    };
    let e2e = checking("../app/lib/**/*");
    let build = checking("app/lib");
    let cases: [(&str, Vec<(&str, &str)>); 6] = [
        ("the package alone", vec![]),
        // B1 (p1): a sibling's config includes the package's files.
        ("p1 sibling", vec![("e2e/tsconfig.json", e2e.as_str())]),
        // B1 (p3, p4): a Mercurial checkout's root, a Rush monorepo's root.
        (
            "p3 hg",
            vec![
                (".hg/store/00changelog.i", ""),
                ("e2e/tsconfig.json", e2e.as_str()),
            ],
        ),
        (
            "p4 rush",
            vec![
                ("rush.json", "{}"),
                ("e2e/package.json", "{}"),
                ("e2e/tsconfig.json", e2e.as_str()),
            ],
        ),
        // B2 (p2): a config of another name above it (`tsc -p build.json`).
        (
            "p2 build.json",
            vec![
                ("build.json", build.as_str()),
                ("Makefile", "check:\n\ttsc -p build.json\n"),
            ],
        ),
        // B5 (p8): a stray `package.json` above the package.
        ("p8 package above", vec![("package.json", "{}")]),
    ];
    for (name, extra) in &cases {
        let (answer, notice, fixture) = ask(extra, "app");
        assert_eq!(answer, JsPrograms::Unknown, "{name}");
        let notice = notice.unwrap_or_else(|| panic!("{name}: no notice"));
        // The search stays at the root (B5: never widened to a `package.json` above it).
        assert!(
            notice.why.contains(&format!(
                "no repository (`.git`) holds {}",
                fixture.root.join("app").display()
            )),
            "{name}: {notice:?}"
        );
        assert!(notice.remedy.contains("git init"), "{name}: {notice:?}");
    }
    // B5: from a directory under a `package.json` with no package of its own (`$HOME/scratch`).
    let (answer, notice, fixture) =
        ask(&[("package.json", "{}"), ("scratch/y.js", BAD)], "scratch");
    assert_eq!(answer, JsPrograms::Unknown);
    assert!(notice.is_some_and(|notice| {
        notice
            .why
            .contains(&format!("holds {}", fixture.root.join("scratch").display()))
    }),);
    // The remedy lifts it: `git init` at the package's root.
    let (answer, notice, _) = ask(&[("app/.git/HEAD", "ref: refs/heads/main\n")], "app");
    assert_eq!((answer, notice), (JsPrograms::Unchecked, None));
    // B4 (p5): an ancestor that cannot be listed, a config above it naming the files.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let files = [(
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "files": ["app/lib/x.js"] }"#,
        )];
        let mut all = app.to_vec();
        all.extend_from_slice(&files);
        let fixture = Fixture::new(&all);
        std::fs::set_permissions(&fixture.root, std::fs::Permissions::from_mode(0o311)).unwrap();
        let resolver = resolver_at(vec![fixture.root.join("app")]);
        let answer = resolver.js_programs(&fixture.path("app/lib/x.js"));
        std::fs::set_permissions(&fixture.root, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_ne!(answer, JsPrograms::Unchecked);
        assert!(resolver.coverage_notice().is_some());
    }
}

/// #148 review B3: a root reached through a symbolic link (an editor's folder, a Vite root
/// `~/work/app -> ~/mono/packages/app`) whose real path's repository has a root config that
/// checks it: never unchecked, for a single run and a live host alike, and the notice names the
/// real path to check. From the real path the answer is the repository's: checked.
#[cfg(unix)]
#[test]
fn a_symlinked_root_is_never_unchecked() {
    let fixture = Fixture::new(&[
        (".git/HEAD", "ref: refs/heads/main\n"),
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["packages/**/*"] }"#,
        ),
        ("packages/app/package.json", r#"{ "name": "app" }"#),
        (
            "packages/app/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "noEmit": true } }"#,
        ),
        ("packages/app/lib/x.js", BAD),
    ]);
    let outside = Fixture::new(&[]);
    let link = outside.root.join("app");
    std::os::unix::fs::symlink(fixture.root.join("packages/app"), &link).unwrap();
    for observed in [None, Some(vec![link.clone()])] {
        let resolver = NodeResolver::new(ResolveOptions::default());
        resolver.set_observed_workspace(vec![link.clone()], observed.clone());
        for path in [
            link.join("lib/x.js"),
            fixture.root.join("packages/app/lib/x.js"),
        ] {
            let answer = resolver.js_programs(&path.to_string_lossy());
            assert_ne!(answer, JsPrograms::Unchecked, "{observed:?} {path:?}");
        }
        let notice = resolver.coverage_notice().expect("a notice");
        assert!(notice.why.contains("symbolic link"), "{notice:?}");
        assert!(
            notice
                .remedy
                .contains(&*fixture.root.join("packages/app").to_string_lossy()),
            "{notice:?}"
        );
    }
    let real = resolver_at(vec![fixture.root.join("packages/app")]);
    assert_eq!(
        real.js_programs(&fixture.path("packages/app/lib/x.js")),
        JsPrograms::Checked
    );
}

/// #148: a repository inside another one has no boundary of its own; the notice's remedy,
/// checking from the outer repository's root, lifts it.
#[test]
fn a_nested_repository_names_the_outer_root() {
    let fixture = Fixture::new(&[
        (".git/HEAD", "ref: refs/heads/main\n"),
        ("inner/.git/HEAD", "ref: refs/heads/main\n"),
        ("inner/x.js", BAD),
    ]);
    let inner = resolver_at(vec![fixture.root.join("inner")]);
    assert_eq!(
        inner.js_programs(&fixture.path("inner/x.js")),
        JsPrograms::Unknown
    );
    let notice = inner.coverage_notice().expect("a notice");
    assert!(
        notice.why.contains("inside another repository"),
        "{notice:?}"
    );
    assert!(
        notice.remedy.contains(&format!(
            "outer repository's root, {}",
            fixture.root.display()
        )),
        "{notice:?}"
    );
    let outer = resolver_at(vec![fixture.root.clone()]);
    assert_eq!(
        outer.js_programs(&fixture.path("inner/x.js")),
        JsPrograms::Unchecked
    );
    assert_eq!(outer.coverage_notice(), None);
}

/// #98: a worktree checked out inside another checkout (its `.git` a file) inside a pnpm
/// workspace. `tsc` stops at no `.git` (`tsc -p .` in the outer directory checks `inner/x.js`),
/// and the enclosing checkout's other configs are not searched, so the inner repository's
/// search is never complete on its own: JavaScript no config holds is of unknown coverage. A harness that attests
/// the repository stands alone (`set_standalone_workspace`) gets the answer of the same
/// repository checked out anywhere else.
#[test]
fn a_nested_checkout_is_complete_only_when_attested_standalone() {
    let outer_checking = (
        "tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["**/*"] }"#,
    );
    let layout = |outer: Option<(&'static str, &'static str)>| {
        let mut files = vec![
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("pnpm-workspace.yaml", "packages:\n  - packages/*\n"),
            ("inner/.git", "gitdir: ../.git/worktrees/inner\n"),
            ("inner/package.json", r#"{ "name": "inner" }"#),
            ("inner/x.js", BAD),
        ];
        files.extend(outer);
        files
    };
    let ask = |files: &[(&str, &str)], standalone: bool| {
        let fixture = Fixture::new(files);
        let inner = fixture.root.join("inner");
        let resolver = NodeResolver::new(ResolveOptions::default());
        if standalone {
            resolver.set_standalone_workspace(vec![inner.clone()]);
        } else {
            resolver.set_workspace(vec![inner.clone()]);
        }
        let mut project = Project::with_checks(resolver, Checks::default());
        let path = fixture.path("inner/x.js");
        project.update_many([(path.as_str(), BAD)]);
        project.programs(&path)
    };
    // The nearest config above the file is the outer directory's, past the inner `.git`, as
    // `tsc` finds it: checked, attested or not.
    assert_eq!(ask(&layout(Some(outer_checking)), false), Checked);
    assert_eq!(ask(&layout(Some(outer_checking)), true), Checked);
    // The outer directory sets nothing: the nested search alone cannot tell (a sibling's
    // config may include the file), so no proof of unchecked leaks out of it.
    assert_eq!(ask(&layout(None), false), Unknown);
    // Attested standalone: the outer directory is not searched, as from a checkout elsewhere.
    assert_eq!(ask(&layout(None), true), Unchecked);
    // An inner checking config is still read.
    let mut checking = layout(None);
    checking.push((
        "inner/tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#,
    ));
    assert_eq!(ask(&checking, true), Checked);
}

/// rev2-pr38: a `files` entry under `node_modules`, or `maxNodeModuleJsDepth`, brings a
/// package's JavaScript file into a checking program (`tsc` reports TS18048 there).
#[test]
fn a_package_file_is_never_unchecked_beside_a_checking_program() {
    for config in [
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "files": ["node_modules/local/x.js"] }"#,
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true, "maxNodeModuleJsDepth": 1 }, "include": ["src"] }"#,
    ] {
        let fixture = Fixture::new(&[
            ("tsconfig.json", config),
            ("src/main.js", "import 'local';\n"),
            (
                "node_modules/local/package.json",
                r#"{ "name": "local", "version": "1.0.0", "main": "x.js" }"#,
            ),
            ("node_modules/local/x.js", BAD),
            GIT,
        ]);
        let resolver = resolver_at(vec![fixture.root.clone()]);
        assert_eq!(
            resolver.js_programs(&fixture.path("node_modules/local/x.js")),
            JsPrograms::Unknown,
            "{config}"
        );
    }
}

/// rev2-pr38: an `extends` chain 800 configs deep (`tsc` checks every file under it) aborted the
/// background read with a stack overflow. Read iteratively now, and no program is built through
/// a chain deeper than the bound, so the answer is unknown.
#[test]
fn a_deep_extends_chain_is_read_without_recursion() {
    let mut files: Vec<(String, String)> = vec![
        (
            "tsconfig.json".to_owned(),
            r#"{ "extends": "./conf/b0.json", "include": ["src"] }"#.to_owned(),
        ),
        ("src/x.js".to_owned(), BAD.to_owned()),
        (GIT.0.to_owned(), GIT.1.to_owned()),
    ];
    for at in 0..800 {
        let text = if at == 799 {
            r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#.to_owned()
        } else {
            format!(r#"{{ "extends": "./b{}.json" }}"#, at + 1)
        };
        files.push((format!("conf/b{at}.json"), text));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let fixture = Fixture::new(&files);
    // On a thread of its own (`solid-check`'s background read), as in the review.
    let resolver =
        NodeResolver::new(ResolveOptions::default()).with_workspace(vec![fixture.root.clone()]);
    resolver.settle_programs();
    assert_ne!(
        resolver.js_programs(&fixture.path("src/x.js")),
        JsPrograms::Unchecked
    );
}

/// rev2-pr38: a live host (`--watch`, the language server) hears no event outside what it
/// observes, so a search widened past it is never complete, and what it read outside it (an
/// ancestor directory's configs and markers) is checked before each update.
#[test]
fn a_live_host_keeps_the_coverage_current() {
    // Started at `packages/shared`: a sibling's config the host cannot watch.
    let files = [
        GIT,
        (
            "packages/a/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "noEmit": true }, "include": ["src", "../shared"] }"#,
        ),
        ("packages/shared/x.js", BAD),
    ];
    let fixture = Fixture::new(&files);
    let shared = fixture.root.join("packages/shared");
    let x = fixture.path("packages/shared/x.js");
    let live = NodeResolver::new(ResolveOptions::default());
    live.set_observed_workspace(vec![shared.clone()], Some(vec![shared.clone()]));
    assert_eq!(live.js_programs(&x), JsPrograms::Unknown);
    let once = resolver_at(vec![shared]);
    assert_eq!(once.js_programs(&x), JsPrograms::Unchecked);

    // Observing the repository, inside a directory it does not observe.
    let fixture = Fixture::new(&[
        ("repo/.git/HEAD", "ref: refs/heads/main\n"),
        ("repo/src/x.js", BAD),
    ]);
    let repo = fixture.root.join("repo");
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![repo.clone()], vec![repo.clone()])
        .with_refresh_window(std::time::Duration::ZERO);
    let mut project = Project::with_checks(resolver, Checks::default());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let x = fixture.path("repo/src/x.js");
    assert_eq!(project.programs(&x), Unchecked);
    // A checking config created above it: no event, read before the next update.
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["repo/src"] }"#,
    );
    project.update(&fixture.path("repo/src/other.ts"), "export {};\n");
    assert_eq!(project.programs(&x), Checked);
    fixture.remove("tsconfig.json");
    project.update(&fixture.path("repo/src/other.ts"), "export const a = 1;\n");
    assert_eq!(project.programs(&x), Unchecked);
    // A package manager's workspace created above it: the search is no longer complete.
    fixture.write("pnpm-workspace.yaml", "packages:\n  - repo\n");
    project.update(&fixture.path("repo/src/other.ts"), "export const b = 1;\n");
    assert_eq!(project.programs(&x), Unknown);
}

/// rev2-pr38: an edit of a package's base config reached through a workspace symlink (`extends:
/// "@w/config/base.json"`) is an edit of a JSON file under the root, so the coverage is decided
/// again (both hosts kept the old report).
#[test]
fn a_symlinked_package_base_edit_rescopes() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "packages/config/package.json",
            r#"{ "name": "@w/config", "version": "1.0.0" }"#,
        ),
        (
            "packages/config/base.json",
            r#"{ "compilerOptions": { "checkJs": false, "noEmit": true } }"#,
        ),
        (
            "app/tsconfig.json",
            r#"{ "extends": "@w/config/base.json", "include": ["src"] }"#,
        ),
        (
            "app/node_modules/@w/config",
            "@link ../../../packages/config",
        ),
        ("app/src/x.js", BAD),
    ]);
    let root = fixture.root.clone();
    let resolver = NodeResolver::new(ResolveOptions::default())
        .with_observed_workspace(vec![root.clone()], vec![root])
        .with_refresh_window(std::time::Duration::ZERO);
    let mut project = Project::with_checks(resolver, Checks::default());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let x = fixture.path("app/src/x.js");
    assert_eq!(project.programs(&x), Unchecked);
    fixture.write(
        "packages/config/base.json",
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true } }"#,
    );
    project.invalidate(&[fixture.path("packages/config/base.json").as_str()]);
    assert_eq!(project.programs(&x), Checked);
    fixture.write(
        "packages/config/base.json",
        r#"{ "compilerOptions": { "checkJs": false, "noEmit": true } }"#,
    );
    project.invalidate(&[fixture.path("packages/config/base.json").as_str()]);
    assert_eq!(project.programs(&x), Unchecked);
}

/// The cache directory tag (<https://bford.info/cachedir/>).
const CACHEDIR_TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n";

/// Round 4: a cache directory (`CACHEDIR.TAG`, as the compiler corpus's fetched sources are
/// tagged) is outside the search, a symbolic link to one included: its configs' `checkJs` is not
/// the repository's, and the link is no escape. A file inside one is never known unchecked
/// (its own configs are not read); the nearest config still proves one checked. Untagged, the
/// same directory's `checkJs` (or the link out of the repository) leaves everything unknown.
#[test]
fn a_cache_directory_is_outside_the_search() {
    use solid_project::JsPrograms;
    let checking = r#"{ "compilerOptions": { "checkJs": true, "allowJs": true } }"#;
    for tagged in [true, false] {
        let mut files = vec![
            GIT,
            ("src/a.js", BAD),
            ("corpus/.cache/repo/tsconfig.json", checking),
            ("corpus/.cache/repo/src/b.js", BAD),
            ("corpus/.cache/loose/c.js", BAD),
        ];
        if tagged {
            files.push(("corpus/.cache/CACHEDIR.TAG", CACHEDIR_TAG));
        }
        let fixture = Fixture::new(&files);
        let resolver = resolver_at(vec![fixture.root.clone()]);
        let answer = |path: &str| resolver.js_programs(&fixture.path(path));
        if tagged {
            assert_eq!(answer("src/a.js"), JsPrograms::Unchecked);
            assert_eq!(answer("corpus/.cache/loose/c.js"), JsPrograms::Unknown);
        } else {
            // The cache's program checks JavaScript: an import from it may bring the file in.
            assert_eq!(answer("src/a.js"), JsPrograms::Imported);
            assert_eq!(answer("corpus/.cache/loose/c.js"), JsPrograms::Imported);
        }
        assert_eq!(
            answer("corpus/.cache/repo/src/b.js"),
            JsPrograms::Checked,
            "tagged: {tagged}"
        );
    }
    // Linked from another checkout (a symbolic link out of the repository).
    for tagged in [true, false] {
        let mut cache = vec![("repo/tsconfig.json", checking), ("loose/c.js", BAD)];
        if tagged {
            cache.push(("CACHEDIR.TAG", CACHEDIR_TAG));
        }
        let cache = Fixture::new(&cache);
        let link = format!("@link {}", cache.root.display());
        let fixture = Fixture::new(&[GIT, ("src/a.js", BAD), ("corpus/.cache", &link)]);
        let resolver = resolver_at(vec![fixture.root.clone()]);
        let expected = if tagged {
            JsPrograms::Unchecked
        } else {
            JsPrograms::Unknown
        };
        assert_eq!(
            resolver.js_programs(&fixture.path("src/a.js")),
            expected,
            "linked, tagged: {tagged}"
        );
        // Through the link or at its real path: inside the cache, never unchecked.
        assert_eq!(
            resolver.js_programs(&fixture.path("corpus/.cache/loose/c.js")),
            JsPrograms::Unknown
        );
        assert_eq!(
            resolver.js_programs(&cache.path("loose/c.js")),
            JsPrograms::Unknown
        );
    }
}

/// sol-pr32 3: an editor's inferred project is one more program, with options no file of the
/// workspace holds (VS Code's `js/ts.implicitProjectConfig.checkJs`). It takes a JavaScript
/// file no config holds, so there the coverage follows what the host attests
/// (`InferredProject`): unknown when the editor said nothing, checked or unchecked when it
/// did; a file a config holds is that config's project's in the editor too. Recorded from
/// `typescript@6.0.3`'s `tsserver` (`compilerOptionsForInferredProjects`): with `checkJs`,
/// TS2339 in the file no config holds, none in the `jsconfig.json`'s; without it, none.
#[test]
fn an_editors_inferred_project() {
    use solid_project::InferredProject::{Absent, CheckJs, Unattested};
    let files = [
        GIT,
        ("loose/a.js", BAD),
        ("held/jsconfig.json", r#"{ "include": ["."] }"#),
        ("held/b.js", BAD),
        // A TypeScript config holds no JavaScript file without `allowJs`.
        ("typed/tsconfig.json", r#"{ "include": ["."] }"#),
        ("typed/c.js", BAD),
        ("typed/d.ts", "export {};\n"),
        (
            "allowed/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "noEmit": true }, "include": ["."] }"#,
        ),
        ("allowed/e.js", BAD),
    ];
    let fixture = Fixture::new(&files);
    let answers = |inferred| {
        let resolver = resolver_at(vec![fixture.root.clone()]).with_inferred_project(inferred);
        ["loose/a.js", "held/b.js", "typed/c.js", "allowed/e.js"]
            .map(|path| resolver.js_programs(&fixture.path(path)))
    };
    use JsPrograms::{Checked as Yes, Unchecked as No, Unknown as Maybe};
    // No editor (`solid-check`, a build): as `tsc -p` of every config.
    assert_eq!(answers(Absent), [No, No, No, No]);
    assert_eq!(answers(CheckJs(false)), [No, No, No, No]);
    assert_eq!(answers(Unattested), [Maybe, No, Maybe, No]);
    assert_eq!(answers(CheckJs(true)), [Yes, No, Yes, No]);
    // A program that checks JavaScript by a config is checked whatever the editor says.
    fixture.write(
        "held/jsconfig.json",
        r#"{ "compilerOptions": { "checkJs": true }, "include": ["."] }"#,
    );
    for inferred in [Absent, Unattested, CheckJs(false), CheckJs(true)] {
        let resolver = resolver_at(vec![fixture.root.clone()]).with_inferred_project(inferred);
        assert_eq!(resolver.js_programs(&fixture.path("held/b.js")), Yes);
        // Elsewhere nothing is proven unchecked any more (a config checks JavaScript).
        assert_ne!(resolver.js_programs(&fixture.path("loose/a.js")), No);
        // The type layer is told the posture, and its membership key changes with it.
        let configs = resolver.program_configs().expect("a workspace");
        assert_eq!(configs.inferred, inferred);
    }
    let digest = |inferred| {
        resolver_at(vec![fixture.root.clone()])
            .with_inferred_project(inferred)
            .program_configs()
            .expect("a workspace")
            .digest
    };
    assert_ne!(digest(Absent), digest(Unattested));
    assert_ne!(digest(CheckJs(true)), digest(CheckJs(false)));
}

/// #158: the type layer's membership key (`ProgramConfigs::digest`) holds every file a program
/// can take from the search, read as a single run reads it (a fresh resolver each time): a
/// module the host does not load (a `.mjs`, a gitignored file) appearing or disappearing changes
/// it, as a declaration file's edit and a config's edit do. A module's edit does not (an answer
/// read through a program holding an untracked one is never kept), nor a file under
/// `node_modules` (the lockfile's).
#[test]
fn the_membership_digest_names_every_file_a_program_may_take() {
    let fixture = Fixture::new(&[
        GIT,
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["src"] }"#,
        ),
        ("src/a.ts", "export const a = 1;\n"),
        ("lib/effect.js", BAD),
        (".gitignore", "src/gen.js\nsrc/ambient.d.ts\n"),
    ]);
    let configs = || {
        resolver_at(vec![fixture.root.clone()])
            .program_configs()
            .expect("a workspace")
    };
    let digest = || {
        let configs = configs();
        assert!(configs.listed && configs.one_shot);
        configs.digest
    };
    let start = digest();
    assert_eq!(digest(), start);
    // An importer the walk never loads: added, edited, removed.
    fixture.write("src/main.mjs", "export {};\n");
    let with_module = digest();
    assert_ne!(with_module, start);
    fixture.write("src/main.mjs", "import '../lib/effect.js';\n");
    assert_eq!(digest(), with_module);
    fixture.remove("src/main.mjs");
    assert_eq!(digest(), start);
    // A gitignored module, in a hidden directory too.
    fixture.write("src/gen.js", "import '../lib/effect.js';\n");
    assert_ne!(digest(), start);
    fixture.remove("src/gen.js");
    fixture.write(".hidden/x.cjs", "require('../lib/effect.js');\n");
    assert_ne!(digest(), start);
    fixture.remove(".hidden/x.cjs");
    assert_eq!(digest(), start);
    // A gitignored declaration file: its text too.
    fixture.write("src/ambient.d.ts", "declare var H: string;\n");
    let ambient = digest();
    assert_ne!(ambient, start);
    fixture.write("src/ambient.d.ts", "declare var H: number;\n");
    assert_ne!(digest(), ambient);
    fixture.remove("src/ambient.d.ts");
    assert_eq!(digest(), start);
    // `node_modules` is the lockfile's.
    fixture.write("node_modules/pkg/index.mjs", "export {};\n");
    assert_eq!(digest(), start);
    // A config's edit.
    fixture.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["src", "lib"] }"#,
    );
    assert_ne!(digest(), start);
}

/// #158: where a program may take files the search's walk does not list, the membership key
/// cannot hold them (`ProgramConfigs::listed` is not set, and the type layer keeps no
/// membership answer): a path option naming a directory outside the repository or in a cache
/// directory the walk skips, a `${configDir}` that climbs, a symbolic link out of the search.
/// Directories inside it, a `paths` target under its `baseUrl` and `node_modules` are listed.
#[test]
fn a_program_reaching_where_the_walk_does_not_look_is_not_listed() {
    let options = |extra: &str| {
        format!(
            r#"{{ "compilerOptions": {{ "allowJs": true, "checkJs": true, "noEmit": true{extra} }}, "include": ["src"] }}"#
        )
    };
    let listed = |files: &[(&str, &str)]| {
        let mut all = files.to_vec();
        all.push(GIT);
        all.push(("src/a.ts", "export const a = 1;\n"));
        let fixture = Fixture::new(&all);
        let configs = resolver_at(vec![fixture.root.clone()])
            .program_configs()
            .expect("a workspace");
        configs.listed
    };
    let outside = std::env::temp_dir().join(format!("solid-resolve-{}-out", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    let link = format!("@link {}", outside.display());
    for (name, files, expected) in [
        ("plain", vec![("tsconfig.json", options(""))], true),
        (
            "include inside",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true }, "include": ["src/**/*", "./lib/../src"] }"#.to_owned(),
            )],
            true,
        ),
        (
            "paths under baseUrl",
            vec![(
                "tsconfig.json",
                options(r#", "baseUrl": ".", "paths": { "@/*": ["./src/*"] }"#),
            )],
            true,
        ),
        (
            "paths climbing inside the search",
            vec![(
                "packages/a/tsconfig.json",
                options(r#", "paths": { "@shared/*": ["../shared/src/*"] }"#),
            )],
            true,
        ),
        (
            "paths climbing from a baseUrl too shallow",
            vec![
                (
                    "packages/a/tsconfig.json",
                    r#"{ "extends": "../../tsconfig.base.json", "compilerOptions": { "checkJs": true, "paths": { "@x/*": ["../../x/*"] } } }"#.to_owned(),
                ),
                (
                    "tsconfig.base.json",
                    r#"{ "compilerOptions": { "baseUrl": "." } }"#.to_owned(),
                ),
            ],
            false,
        ),
        (
            "paths into a cache directory",
            vec![
                (
                    "packages/a/tsconfig.json",
                    options(r#", "paths": { "@gen/*": ["../../target/gen/*"] }"#),
                ),
                (
                    "target/CACHEDIR.TAG",
                    "Signature: 8a477f597d28d172789f06886806bc55\n".to_owned(),
                ),
            ],
            false,
        ),
        (
            "typeRoots in node_modules",
            vec![(
                "tsconfig.json",
                options(r#", "typeRoots": ["./node_modules/@types"]"#),
            )],
            true,
        ),
        (
            "include outside",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true }, "include": ["src", "../shared/**/*"] }"#.to_owned(),
            )],
            false,
        ),
        (
            "files outside",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true }, "files": ["/elsewhere/x.js"] }"#.to_owned(),
            )],
            false,
        ),
        (
            "paths outside",
            vec![(
                "app/tsconfig.json",
                options(r#", "paths": { "@x/*": ["../../x/*"] }"#),
            )],
            false,
        ),
        (
            "typeRoots outside",
            vec![("tsconfig.json", options(r#", "typeRoots": ["../types"]"#))],
            false,
        ),
        (
            "a base's include outside, by name no config",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "extends": "./config/base.json" }"#.to_owned(),
                ),
                (
                    "config/base.json",
                    r#"{ "compilerOptions": { "checkJs": true }, "include": ["../../x"] }"#.to_owned(),
                ),
            ],
            false,
        ),
        (
            "configDir that climbs",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true }, "include": ["${configDir}/../x"] }"#.to_owned(),
            )],
            false,
        ),
        (
            "include in a cache directory",
            vec![
                ("tsconfig.json", r#"{ "include": ["src", "target/gen"] }"#.to_owned()),
                (
                    "target/CACHEDIR.TAG",
                    "Signature: 8a477f597d28d172789f06886806bc55\n".to_owned(),
                ),
            ],
            false,
        ),
        (
            "a link out of the search",
            vec![("tsconfig.json", options("")), ("src/linked", link.clone())],
            false,
        ),
    ] {
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (*path, text.as_str()))
            .collect();
        assert_eq!(listed(&files), expected, "{name}");
    }
    let _ = std::fs::remove_dir_all(&outside);
}
