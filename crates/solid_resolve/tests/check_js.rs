//! `Resolver::js_programs` (checked by the config that includes the file) and the config a
//! JavaScript file resolves with, as TypeScript reads
//! them: `allowJs` defaults to `checkJs` (after `extends`), so a config with `checkJs: true`
//! and no `allowJs` includes and checks its `.js` files. Each layout's expectation was checked
//! against `typescript@7.0.2` (`tsc -p <config> --listFiles`, `tsc -b` for the solutions):
//! `true` where tsc lists `src/a.js` and reports its errors.

mod support;

use solid_project::{JsPrograms, Project, Resolver, Target};
use solid_resolve::{NodeResolver, ResolveOptions};
use support::Fixture;

const A: &str = "export function f() { let x; x(); }\n";

fn checks(files: &[(&str, &str)], file: &str) -> bool {
    let mut all = files.to_vec();
    if !all.iter().any(|(path, _)| *path == file) {
        all.push((file, A));
    }
    let fixture = Fixture::new(&all);
    NodeResolver::new(ResolveOptions::default()).js_programs(&fixture.path(file))
        == JsPrograms::Checked
}

const STRICT_CHECK_JS: &str = r#"{ "compilerOptions": { "strict": true, "checkJs": true } }"#;

#[test]
fn check_js_without_allow_js_includes_js_files() {
    for (name, files, file, expected) in [
        (
            "include",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true }, "include": ["src"] }"#,
            )],
            "src/a.js",
            true,
        ),
        (
            "no include",
            vec![("tsconfig.json", STRICT_CHECK_JS)],
            "src/a.js",
            true,
        ),
        (
            "jsx",
            vec![("tsconfig.json", STRICT_CHECK_JS)],
            "src/a.jsx",
            true,
        ),
        (
            "mjs",
            vec![("tsconfig.json", STRICT_CHECK_JS)],
            "src/a.mjs",
            true,
        ),
        (
            "a *.js glob",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true }, "include": ["src/**/*.js"] }"#,
            )],
            "src/a.js",
            true,
        ),
        (
            "files",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true }, "files": ["src/a.js"] }"#,
            )],
            "src/a.js",
            true,
        ),
        (
            "exclude",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true }, "exclude": ["src"] }"#,
            )],
            "src/a.js",
            false,
        ),
        (
            "outDir excluded by default",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true, "outDir": "out" } }"#,
            )],
            "out/a.js",
            false,
        ),
        (
            "outDir: the sources still included",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "checkJs": true, "outDir": "out" } }"#,
            )],
            "src/a.js",
            true,
        ),
        (
            "Vite-style solution, include in the reference",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }"#,
                ),
                (
                    "tsconfig.app.json",
                    r#"{ "compilerOptions": { "composite": true, "checkJs": true }, "include": ["src"] }"#,
                ),
            ],
            "src/a.js",
            true,
        ),
        (
            "Vite-style solution, no include",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }"#,
                ),
                (
                    "tsconfig.app.json",
                    r#"{ "compilerOptions": { "composite": true, "checkJs": true } }"#,
                ),
            ],
            "src/a.js",
            true,
        ),
        (
            "checkJs in the base, include in the child",
            vec![
                ("base.json", STRICT_CHECK_JS),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "include": ["src"] }"#,
                ),
            ],
            "src/a.js",
            true,
        ),
        (
            "the child turns checkJs off: allowJs follows it",
            vec![
                ("base.json", STRICT_CHECK_JS),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "compilerOptions": { "checkJs": false }, "include": ["src"] }"#,
                ),
            ],
            "src/a.js",
            false,
        ),
        (
            "allowJs in the base, the child turns checkJs off",
            vec![
                (
                    "base.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#,
                ),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "compilerOptions": { "checkJs": false }, "include": ["src"] }"#,
                ),
            ],
            "src/a.js",
            false,
        ),
        (
            "allowJs: false in the base, checkJs in the child (TS5052, no JS input)",
            vec![
                (
                    "base.json",
                    r#"{ "compilerOptions": { "allowJs": false } }"#,
                ),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "compilerOptions": { "checkJs": true }, "include": ["src"] }"#,
                ),
            ],
            "src/a.js",
            false,
        ),
        (
            "allowJs: false with checkJs (TS5052, no JS input)",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": false, "checkJs": true }, "include": ["src"] }"#,
            )],
            "src/a.js",
            false,
        ),
        (
            "allowJs: false with checkJs, the file in files (TS6504: not in the program)",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": false, "checkJs": true }, "files": ["src/a.js"] }"#,
            )],
            "src/a.js",
            false,
        ),
        (
            "a nearer checkJs-only config wins over an ancestor with allowJs",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true } }"#,
                ),
                ("sub/tsconfig.json", STRICT_CHECK_JS),
            ],
            "sub/src/a.js",
            true,
        ),
        (
            "jsconfig.json",
            vec![("jsconfig.json", STRICT_CHECK_JS)],
            "src/a.js",
            true,
        ),
        (
            "jsconfig.json with allowJs: false (TS5052, no JS input)",
            vec![(
                "jsconfig.json",
                r#"{ "compilerOptions": { "allowJs": false, "checkJs": true } }"#,
            )],
            "src/a.js",
            false,
        ),
    ] {
        assert_eq!(checks(&files, file), expected, "{name}");
    }
}

/// A JavaScript file resolves with the config TypeScript gives it: the `checkJs`-only one's
/// `paths`, and none from a config that does not include it.
#[test]
fn js_files_resolve_with_the_config_that_includes_them() {
    let fixture = Fixture::new(&[
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "paths": { "@/*": ["./root/*"] } } }"#,
        ),
        ("root/x.ts", "export const x = 0;"),
        (
            "app/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": true, "paths": { "@/*": ["./lib/*"] } } }"#,
        ),
        ("app/lib/x.ts", "export const x = 1;"),
        ("app/a.js", r#"import { x } from "@/x";"#),
        ("app/b.ts", r#"import { x } from "@/x";"#),
        (
            "off/tsconfig.json",
            r#"{ "compilerOptions": { "checkJs": false, "paths": { "@/*": ["./lib/*"] } } }"#,
        ),
        ("off/lib/x.ts", "export const x = 2;"),
        ("off/a.js", r#"import { x } from "@/x";"#),
    ]);
    let mut project = Project::new(NodeResolver::new(ResolveOptions::default()));
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let graph = project.graph();
    let target = |importer: &str| {
        let file = graph.file(&fixture.path(importer)).unwrap();
        let (_, found) = graph.imports(file).next().unwrap();
        match found {
            Target::File(target) => graph.path(target).unwrap().to_owned(),
            other => format!("{other:?}"),
        }
    };
    assert_eq!(target("app/a.js"), fixture.path("app/lib/x.ts"));
    assert_eq!(target("app/b.ts"), fixture.path("app/lib/x.ts"));
    // `off/tsconfig.json` does not include `off/a.js` (no `allowJs`, `checkJs` off): the
    // ancestor's `allowJs` config does, as TypeScript finds it.
    assert_eq!(target("off/a.js"), fixture.path("root/x.ts"));
}
