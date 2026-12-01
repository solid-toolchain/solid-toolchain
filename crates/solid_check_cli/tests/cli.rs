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
