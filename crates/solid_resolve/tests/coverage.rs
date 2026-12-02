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
            resolver.with_workspace_configs(vec![fixture.root.clone()], configs)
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
                ("shared/alone.js", Unchecked),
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
                ("packages/b/src/z.js", Unchecked),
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
            vec![("src/a.js", Checked), ("other/b.js", Unchecked)],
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
            vec![("src/legacy/x.js", Checked), ("src/legacy/y.js", Unchecked)],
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
/// `checkJs` reaches the files of the configs extending it, not every file under it.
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
        expect(&[("app/src/a.js", Checked), ("tools/b.js", Unchecked)])
    );
}
