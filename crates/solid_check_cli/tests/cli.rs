//! `solid-check` end to end: the walk (`.gitignore`, `node_modules`, extensions), both output
//! formats, rule configuration by file and flag, and the exit code by severity.

use std::path::{Path, PathBuf};
use std::process::Command;

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let files = [
        (
            "src/state.ts",
            "import { createSignal } from 'solid-js';\nexport const [count] = createSignal(0);\n",
        ),
        ("src/index.ts", "export * from './state';\n"),
        (
            "src/app.tsx",
            "import { count } from '.';\nexport const App = () => <div class={count} />;\n",
        ),
        (
            "src/ignored.tsx",
            "import { count } from '.';\nexport const B = () => <b title={count} />;\n",
        ),
        ("src/types.d.ts", "export declare const x: number;\n"),
        ("src/notes.md", "<div class={count} />\n"),
        (
            "node_modules/pkg/index.tsx",
            "export const C = ({ a }) => <i>{a}</i>;\n",
        ),
        (".gitignore", "src/ignored.tsx\n"),
    ];
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_solid-check"))
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn walks_reports_and_exits_by_severity() {
    let dir = project("walk");
    let (code, out, _) = run(&dir, &[]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("src/app.tsx:2:38  warning  `count` is a signal (`count` in ./state.ts)"),
        "{out}"
    );
    assert!(out.contains("solid/uncalled-signal"), "{out}");
    assert!(
        !out.contains("ignored.tsx") && !out.contains("node_modules"),
        "{out}"
    );
    assert!(out.contains("0 errors, 1 warning in 1 of 3 files"), "{out}");

    let (code, _, _) = run(&dir, &["--deny-warnings"]);
    assert_eq!(code, 1);
    let (code, out, _) = run(&dir, &["--rule", "solid/uncalled-signal=error"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("1 error, 0 warnings"), "{out}");
    let (code, out, _) = run(
        &dir,
        &["--rule", "solid/uncalled-signal=off", "--deny-warnings"],
    );
    assert_eq!(code, 0, "{out}");

    let (code, _, err) = run(&dir, &["--rule", "solid/nope=off"]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown rule `solid/nope`"), "{err}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_and_config_file() {
    let dir = project("json");
    std::fs::write(
        dir.join("solid-check.json"),
        r#"{ "rules": { "solid/uncalled-signal": "error" } }"#,
    )
    .unwrap();
    let (code, out, _) = run(&dir, &["--format", "json"]);
    assert_eq!(code, 1, "{out}");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["errors"], 1);
    assert_eq!(value["checked"], 3);
    let diagnostic = &value["files"][0]["diagnostics"][0];
    assert_eq!(value["files"][0]["path"], "src/app.tsx");
    assert_eq!(diagnostic["rule"], "solid/uncalled-signal");
    assert_eq!(diagnostic["severity"], "error");
    assert_eq!(
        (diagnostic["line"].clone(), diagnostic["column"].clone()),
        (2.into(), 38.into())
    );
    assert_eq!(diagnostic["endColumn"], 43);

    std::fs::write(dir.join("solid-check.json"), r#"{ "rulez": {} }"#).unwrap();
    let (code, _, err) = run(&dir, &[]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown option `rulez`"), "{err}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A pnpm-style monorepo: the app imports a workspace package through its `node_modules` link
/// (whose `exports` point at an unbuilt `dist/`), a `paths` alias, and a published package.
#[cfg(unix)]
#[test]
fn resolves_workspace_packages_aliases_and_packages() {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-monorepo", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let files = [
        ("package.json", r#"{ "name": "root", "private": true }"#),
        (
            "apps/web/tsconfig.json",
            r#"{ "compilerOptions": { "paths": { "~/*": ["./src/*"] } }, "include": ["src"] }"#,
        ),
        (
            "apps/web/src/app.tsx",
            "import { count } from '@ws/state';\nimport { local } from '~/local';\nimport { theme } from 'themes';\nexport const App = () => <div class={count} title={local} id={theme} />;\n",
        ),
        (
            "apps/web/src/local.ts",
            "import { createMemo } from 'solid-js';\nexport const local = createMemo(() => 1);\n",
        ),
        (
            "packages/state/package.json",
            r#"{ "name": "@ws/state", "exports": { ".": { "import": "./dist/index.js" } } }"#,
        ),
        (
            "packages/state/src/index.ts",
            "export * from './signals';\n",
        ),
        (
            "packages/state/src/signals.ts",
            "import { createSignal } from 'solid-js';\nexport const [count] = createSignal(0);\n",
        ),
        (
            "node_modules/themes/package.json",
            r#"{ "name": "themes", "version": "1.0.0", "exports": { "solid": "./src/index.js", "default": "./dist/index.cjs" } }"#,
        ),
        (
            "node_modules/themes/src/index.js",
            "import { createSignal } from 'solid-js';\nexport const [theme] = createSignal('dark');\n",
        ),
    ];
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::fs::create_dir_all(dir.join("apps/web/node_modules/@ws")).unwrap();
    std::os::unix::fs::symlink(
        "../../../../packages/state",
        dir.join("apps/web/node_modules/@ws/state"),
    )
    .unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();

    let (_, out, err) = run(&dir, &["--timings"]);
    let reported: Vec<&str> = out
        .lines()
        .filter(|line| line.contains("uncalled-signal"))
        .collect();
    assert_eq!(reported.len(), 3, "{out}");
    for name in ["`count`", "`local`", "`theme`"] {
        assert!(
            reported.iter().any(|line| line.contains(name)),
            "{name}: {out}"
        );
    }
    assert!(
        out.ends_with("0 errors, 3 warnings in 1 of 4 files\n"),
        "{out}"
    );
    assert!(
        err.contains(
            "imports: 3 to project files, 1 to package modules (1 loaded), 2 external, 0 unresolved"
        ),
        "{err}"
    );

    // Packages loaded on demand (the default) and all of them: the same report.
    let (_, lazy, _) = run(&dir, &["--format", "json"]);
    let (_, eager, err) = run(&dir, &["--format", "json", "--eager-packages", "--timings"]);
    assert_eq!(lazy, eager);
    assert!(err.contains("(1 loaded)"), "{err}");

    // Relative imports only: the alias, the workspace package and the package are external.
    let (_, out, _) = run(&dir, &["--no-resolve"]);
    assert!(
        out.ends_with("0 errors, 0 warnings in 0 of 4 files\n"),
        "{out}"
    );
    // Without packages: the workspace and the alias still resolve.
    let (_, out, _) = run(&dir, &["--no-packages"]);
    assert!(
        out.ends_with("0 errors, 2 warnings in 1 of 4 files\n"),
        "{out}"
    );
    // Only the app: the workspace package is outside the root, summarized like a package.
    let (_, out, _) = run(&dir.join("apps/web"), &[]);
    assert!(
        out.ends_with("0 errors, 3 warnings in 1 of 2 files\n"),
        "{out}"
    );
    // The conditions, from the config (`themes` exports `solid` and `default` only) and from
    // the flag, which wins.
    std::fs::write(
        dir.join("solid-check.json"),
        r#"{ "resolve": { "conditions": ["import"] } }"#,
    )
    .unwrap();
    let (_, out, _) = run(&dir, &[]);
    assert!(
        out.ends_with("0 errors, 2 warnings in 1 of 4 files\n"),
        "{out}"
    );
    let (_, out, _) = run(&dir, &["--conditions", "solid,import"]);
    assert!(
        out.ends_with("0 errors, 3 warnings in 1 of 4 files\n"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
