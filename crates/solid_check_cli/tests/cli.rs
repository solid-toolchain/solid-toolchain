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
            "import { count } from '.';\nexport const App = () => <div data-class={count} />;\n",
        ),
        (
            "src/ignored.tsx",
            "import { count } from '.';\nexport const B = () => <b data-title={count} />;\n",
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

/// The persistent cache's directory for this test process (never the user's).
fn cache_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("solid-check-cli-cache-{}", std::process::id()))
}

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_solid-check"))
        .arg(dir)
        .args(args)
        .env("SOLID_CHECK_CACHE_DIR", cache_dir())
        // What a test wrote is settled once 50 ms old (not 5 s): a file's stamp is then trusted,
        // and a type answer read through a file outside the project is kept (#164). Every test
        // that asserts a warm run's hits runs once cold first.
        .env("SOLID_CHECK_CACHE_RACY_MS", "50")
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
    // No configuration: `solid/v2-strict`, where `solid/no-accessor-as-prop` is an error.
    let (code, out, _) = run(&dir, &[]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("src/app.tsx:2:43  error  `count` is a signal (`count` in ./state.ts)"),
        "{out}"
    );
    assert!(out.contains("solid/no-accessor-as-prop"), "{out}");
    assert!(
        !out.contains("ignored.tsx") && !out.contains("node_modules"),
        "{out}"
    );
    assert!(out.contains("1 error, 0 warnings in 1 of 3 files"), "{out}");

    let (code, out, _) = run(&dir, &["--rule", "solid/no-accessor-as-prop=warn"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("src/app.tsx:2:43  warning  `count` is a signal"),
        "{out}"
    );
    assert!(out.contains("0 errors, 1 warning in 1 of 3 files"), "{out}");
    let (code, _, _) = run(
        &dir,
        &["--rule", "solid/no-accessor-as-prop=1", "--deny-warnings"],
    );
    assert_eq!(code, 1);
    let (code, out, _) = run(&dir, &["--rule", "solid/no-accessor-as-prop=2"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("1 error, 0 warnings"), "{out}");
    let (code, out, _) = run(
        &dir,
        &["--rule", "solid/no-accessor-as-prop=off", "--deny-warnings"],
    );
    assert_eq!(code, 0, "{out}");

    let (code, _, err) = run(&dir, &["--rule", "solid/nope=off"]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown rule `solid/nope`"), "{err}");
    // A plugin rule solid-check does not ship: accepted, ignored.
    let (code, out, err) = run(&dir, &["--rule", "solid/jsx-no-undef=error"]);
    assert_eq!(code, 1, "{out}");
    assert!(!err.contains("warning:"), "{err}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// The presets' levels decide the exit code: `solid/recommended` does not name
/// `solid/no-accessor-as-prop` (a Solid 2 rule), `solid/v2` makes it an error, and `rules`
/// wins; options a rule does not read are warnings on stderr.
#[test]
fn presets_and_levels_from_the_config_file() {
    let dir = project("presets");
    let config = |text: &str| std::fs::write(dir.join("solid-check.json"), text).unwrap();
    config(r#"{ "extends": "solid/recommended" }"#);
    let (code, out, _) = run(&dir, &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("0 errors, 0 warnings"), "{out}");
    config(r#"{ "extends": ["solid/recommended", "solid/v2"] }"#);
    let (code, out, _) = run(&dir, &[]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("1 error, 0 warnings"), "{out}");
    config(
        r#"{ "extends": "solid/v2", "rules": { "solid/no-accessor-as-prop": ["warn", { "nope": true }], "solid/jsx-no-undef": [2, { "typescriptEnabled": true }] } }"#,
    );
    let (code, out, err) = run(&dir, &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("0 errors, 1 warning"), "{out}");
    assert!(
        err.contains("solid-check: warning: ")
            && err.contains("`solid/no-accessor-as-prop` has no option `nope`; ignored"),
        "{err}"
    );
    // The flag wins over the file.
    let (code, _, _) = run(&dir, &["--rule", "solid/no-accessor-as-prop=error"]);
    assert_eq!(code, 1);
    // A numeric level is its value: `2.0` and `2e0` are `2`; a fraction is not a level.
    for level in ["2.0", "2e0"] {
        config(&format!(
            r#"{{ "extends": "solid/recommended", "rules": {{ "solid/no-accessor-as-prop": {level} }} }}"#
        ));
        let (code, out, err) = run(&dir, &[]);
        assert_eq!(code, 1, "{level}: {out}{err}");
        assert!(out.contains("1 error, 0 warnings"), "{level}: {out}");
    }
    config(r#"{ "rules": { "solid/no-accessor-as-prop": 1.5 } }"#);
    let (code, _, err) = run(&dir, &[]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown level `1.5`"), "{err}");
    config(r#"{ "extends": "solid/v3" }"#);
    let (code, _, err) = run(&dir, &[]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown preset `solid/v3`"), "{err}");
    config(r#"{ "rules": { "solid/prefer-for": 3 } }"#);
    let (code, _, err) = run(&dir, &[]);
    assert_eq!(code, 2);
    assert!(
        err.contains("`solid/prefer-for`: unknown level `3`"),
        "{err}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lists_the_plugin_rules() {
    let (code, out, _) = run(Path::new("."), &["--list-rules"]);
    assert_eq!(code, 0);
    let line = |id: &str| {
        out.lines()
            .find(|line| line.split_whitespace().next() == Some(id))
            .unwrap_or_else(|| panic!("{id}: {out}"))
    };
    assert!(line("solid/no-destructure").contains("error"));
    assert!(!line("solid/no-destructure").contains("not shipped"));
    assert!(line("solid/jsx-no-duplicate-props").contains("not shipped: TypeScript duplicate"));
    assert!(line("solid/no-react-deps").contains("not shipped: obsolete"));
}

#[test]
fn json_and_config_file() {
    let dir = project("json");
    std::fs::write(
        dir.join("solid-check.json"),
        r#"{ "rules": { "solid/no-accessor-as-prop": "error" } }"#,
    )
    .unwrap();
    let (code, out, _) = run(&dir, &["--format", "json"]);
    assert_eq!(code, 1, "{out}");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["errors"], 1);
    assert_eq!(value["checked"], 3);
    let diagnostic = &value["files"][0]["diagnostics"][0];
    assert_eq!(value["files"][0]["path"], "src/app.tsx");
    assert_eq!(diagnostic["rule"], "solid/no-accessor-as-prop");
    assert_eq!(diagnostic["severity"], "error");
    assert_eq!(
        (diagnostic["line"].clone(), diagnostic["column"].clone()),
        (2.into(), 43.into())
    );
    assert_eq!(diagnostic["endColumn"], 48);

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
            "import { count } from '@ws/state';\nimport { local } from '~/local';\nimport { theme } from 'themes';\nexport const App = () => <div data-class={count} data-title={local} data-id={theme} />;\n",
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
        .filter(|line| line.contains("no-accessor-as-prop"))
        .collect();
    assert_eq!(reported.len(), 3, "{out}");
    for name in ["`count`", "`local`", "`theme`"] {
        assert!(
            reported.iter().any(|line| line.contains(name)),
            "{name}: {out}"
        );
    }
    assert!(
        out.ends_with("3 errors, 0 warnings in 1 of 4 files\n"),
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
        out.ends_with("2 errors, 0 warnings in 1 of 4 files\n"),
        "{out}"
    );
    // Only the app: the workspace package is outside the root, summarized like a package.
    let (_, out, _) = run(&dir.join("apps/web"), &[]);
    assert!(
        out.ends_with("3 errors, 0 warnings in 1 of 2 files\n"),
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
        out.ends_with("2 errors, 0 warnings in 1 of 4 files\n"),
        "{out}"
    );
    let (_, out, _) = run(&dir, &["--conditions", "solid,import"]);
    assert!(
        out.ends_with("3 errors, 0 warnings in 1 of 4 files\n"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Long enough for any file system's clock tick between two writes (Linux stamps file times from
/// a coarse clock).
const TICK: std::time::Duration = std::time::Duration::from_millis(30);

/// The persistent cache: a warm run prints what a run without it prints, after edits between
/// runs (of the same size, the modification time put back, a replacement by rename), with
/// other rules, and with a corrupt pack; a warm run reads no unchanged file; `--no-cache`
/// neither reads nor writes it.
#[test]
fn a_warm_cache_prints_what_a_cold_run_prints() {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-cache", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = dir.join(".cache-dir");
    let files = [
        (
            "src/state.ts",
            "import { createSignal } from 'solid-js';\nexport const [count, setCount] = createSignal(0);\n",
        ),
        (
            "src/app.tsx",
            "import { count } from './state';\nexport function App(props) {\n  const { title } = props;\n  return <div data-class={count}>{title}</div>;\n}\n",
        ),
        (
            "src/list.tsx",
            "export const List = (props) => <ul>{props.items.map((item) => <li>{item}</li>)}</ul>;\n",
        ),
        ("src/broken.tsx", "export const Broken = () => <div>;\n"),
    ];
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    // Files are trusted by their metadata as soon as they are a tick old (not 5 s).
    std::thread::sleep(TICK);
    let with = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_solid-check"))
            .arg(&dir)
            .args(["--format", "json"])
            .args(args)
            .env("SOLID_CHECK_CACHE_DIR", &cache)
            .env("SOLID_CHECK_CACHE_RACY_MS", "0")
            .output()
            .unwrap();
        (
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let (cold, _) = with(&["--no-cache"]);
    assert!(!cache.exists(), "--no-cache writes nothing");
    let (first, err) = with(&["--timings"]);
    assert_eq!(first, cold);
    assert!(err.contains("cache written"), "{err}");
    assert!(err.contains("(0 unread)"), "{err}");
    let (warm, err) = with(&["--timings"]);
    assert_eq!(warm, cold);
    // Each file's results and its stamp; no file read. With the type layer (D12), the type
    // answers of the two files that ask something too, and the manifest of what their programs
    // read outside the project (#164): a warm run takes them from the cache and never starts
    // it. Five answers: the app's, and the list's four (`prefer-for` asks `Ask::ArrayMap` with
    // `Ask::Checked`, and `Ask::Declared` at `props` and `items`, #171), the latter kept under
    // the program configs' digest. The cache
    // directory lies in the project, so that it is tagged a cache (`CACHEDIR.TAG`) matters: the
    // program search skips it, and the pack the first run wrote does not move the key.
    if cfg!(feature = "types") {
        assert!(err.contains("cache unchanged (11 entries)"), "{err}");
        assert!(
            err.contains("5 from cache") && err.contains("session not started"),
            "{err}"
        );
    } else {
        assert!(err.contains("cache unchanged (8 entries)"), "{err}");
    }
    assert!(err.contains("(4 unread)"), "{err}");

    // An edit of the same size with the modification time put back, and a replacement by
    // rename of the same size and time: read again, and the results are the new texts'.
    let app = dir.join("src/app.tsx");
    let modified = std::fs::metadata(&app).unwrap().modified().unwrap();
    let text = std::fs::read_to_string(&app).unwrap();
    std::fs::write(
        &app,
        text.replace("data-class={count}", "data-title={count}"),
    )
    .unwrap();
    std::fs::File::options()
        .write(true)
        .open(&app)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let broken = dir.join("src/broken.tsx");
    let replacement = dir.join("src/broken.tsx.tmp");
    std::fs::write(
        &replacement,
        "export const Broken = () => <p></p>;
",
    )
    .unwrap();
    std::fs::rename(&replacement, &broken).unwrap();
    std::thread::sleep(TICK);
    let (cold, _) = with(&["--no-cache"]);
    assert_ne!(cold, warm);
    let (after, err) = with(&["--timings"]);
    assert_eq!(after, cold);
    assert!(err.contains("(2 unread)"), "{err}");
    let (after, err) = with(&["--timings"]);
    assert_eq!(after, cold);
    assert!(err.contains("(4 unread)"), "{err}");

    // Edits between runs: the state becomes a value, the list is fixed, a file is added.
    std::fs::write(dir.join("src/state.ts"), "export const count = 1;\n").unwrap();
    std::fs::write(
        dir.join("src/list.tsx"),
        "import { For } from 'solid-js';\nexport const List = (props) => <ul><For each={props.items}>{(item) => <li>{item}</li>}</For></ul>;\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/more.tsx"),
        "export function More(props) { const { a } = props; return <p>{a}</p>; }\n",
    )
    .unwrap();
    std::thread::sleep(TICK);
    let (cold, _) = with(&["--no-cache"]);
    assert_ne!(cold, first);
    assert_eq!(with(&[]).0, cold);
    assert_eq!(with(&[]).0, cold);
    // Other rules: their own entries.
    let (cold, _) = with(&["--no-cache", "--rule", "solid/no-destructure=error"]);
    assert_eq!(with(&["--rule", "solid/no-destructure=error"]).0, cold);
    assert_eq!(with(&["--rule", "solid/no-destructure=error"]).0, cold);

    // A corrupt pack is ignored, then replaced.
    let packs: Vec<_> = std::fs::read_dir(&cache)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "pack")
        })
        .collect();
    assert_eq!(packs.len(), 1);
    let mut bytes = std::fs::read(&packs[0]).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    std::fs::write(&packs[0], &bytes).unwrap();
    let (cold, _) = with(&["--no-cache"]);
    let (after, err) = with(&["--timings"]);
    assert_eq!(after, cold);
    assert!(err.contains("cache written"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Files changed within the racy margin (the default, 5 s) are read on every run: a file saved
/// right before a run, then again in the same second with the same size, is never taken for
/// its first text.
#[test]
fn files_changed_just_now_are_read() {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-racy", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = dir.join(".cache-dir");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let app = dir.join("src/app.tsx");
    std::fs::write(
        &app,
        "export const App = (props) => { const { a } = props; return <p>{a}</p>; };\n",
    )
    .unwrap();
    let with = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_solid-check"))
            .arg(&dir)
            .args(["--format", "json", "--timings"])
            .args(args)
            .env("SOLID_CHECK_CACHE_DIR", &cache)
            .env_remove("SOLID_CHECK_CACHE_RACY_MS")
            .output()
            .unwrap();
        (
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let (first, err) = with(&[]);
    assert!(err.contains("(0 unread)"), "{err}");
    let (again, err) = with(&[]);
    assert_eq!(again, first);
    assert!(err.contains("(0 unread)"), "{err}");
    // The same size, at once.
    std::fs::write(
        &app,
        "export const App = (props) => { const a  = props.a ; return <p>{a}</p>; };\n",
    )
    .unwrap();
    let (cold, _) = with(&["--no-cache"]);
    let (warm, err) = with(&[]);
    assert_ne!(cold, first);
    assert_eq!(warm, cold);
    assert!(err.contains("(0 unread)"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `.tsrx` files are walked and checked like any source (D11): the rules on authored TSRX, a
/// signal a `.tsrx` module exports read by a `.tsx` file, a `.tsrx` compile error, and a warm
/// cache printing what a cold run prints.
#[cfg(feature = "tsrx")]
#[test]
fn checks_tsrx_files() {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-tsrx", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = dir.join(".cache-dir");
    let files = [
        (
            "src/state.tsrx",
            "import { createSignal } from 'solid-js';\nexport const [count] = createSignal(0);\n",
        ),
        (
            "src/app.tsx",
            "import { count } from './state';\nexport const App = () => <div data-class={count} />;\n",
        ),
        (
            "src/View.tsrx",
            // Rendered here, passed a signal's read: the parameter fix needs every render
            // site seen (#192, #195).
            "import { createSignal } from 'solid-js';\nconst [name, setName] = createSignal('x');\nexport { setName };\nfunction View({ title }) @{\n  @if (title) {\n    <h1>{title}</h1>\n  }\n}\nexport function Page() @{\n  <View title={name()} />\n}\n",
        ),
        ("src/Broken.tsrx", "export function B() @{\n  @if (x) {\n"),
        // The lowering writes `@if` as an unbound `<Show>`, Solid's only under the build's
        // `builtIns`, which a project host must be told (W4).
        (
            "solid-check.json",
            "{ \"builtIns\": [\"For\", \"Show\", \"Switch\", \"Match\", \"Loading\", \"Reveal\", \"Portal\", \"Repeat\", \"Dynamic\", \"Errored\"] }",
        ),
    ];
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let with = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_solid-check"))
            .arg(&dir)
            .args(args)
            .env("SOLID_CHECK_CACHE_DIR", &cache)
            .output()
            .unwrap();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8(output.stdout).unwrap(),
        )
    };
    let (code, out) = with(&["--no-cache"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("src/app.tsx:2:43  error  `count` is a signal (`count` in ./state.tsrx)"),
        "{out}"
    );
    assert!(
        out.contains("src/View.tsrx:4:15  error  Destructuring a component's props"),
        "{out}"
    );
    assert!(
        out.contains("src/Broken.tsrx:") && out.contains("error"),
        "{out}"
    );
    assert!(
        out.contains("3 errors, 0 warnings in 3 of 4 files"),
        "{out}"
    );
    assert_eq!(with(&[]).1, out);
    assert_eq!(with(&[]).1, out);
    // The JSON prints the fixes, each checked to load again as TSRX; the human format never
    // checks them (`Project::set_fix_checks_on_request`), and either reads the other's cache
    // entries: a warm JSON run after human ones prints what a cold one prints, and the reverse.
    // `View.tsrx`'s key follows a signal: no parameter fix (#247), so none is printed.
    let (_, json) = with(&["--format", "json", "--no-cache"]);
    assert!(!json.contains("\"replacement\":\"props\""), "{json}");
    assert!(json.contains("\"rule\":\"solid/no-destructure\""), "{json}");
    assert_eq!(with(&["--format", "json"]).1, json);
    let _ = std::fs::remove_dir_all(&cache);
    assert_eq!(with(&[]).1, out);
    assert_eq!(with(&["--format", "json"]).1, json);
    assert_eq!(with(&[]).1, out);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project whose rules ask the type layer (D12): a custom primitive's accessor set bare as an
/// attribute, and a minimal `solid-js` type package for its alias to resolve to.
fn typed_project(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in [
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "strict": true, "jsx": "preserve", "module": "esnext", "moduleResolution": "bundler", "noEmit": true }, "include": ["src"] }"#,
        ),
        (
            "node_modules/solid-js/package.json",
            r#"{ "name": "solid-js", "version": "2.0.0", "types": "./index.d.ts" }"#,
        ),
        (
            "node_modules/solid-js/index.d.ts",
            "export type Accessor<T> = () => T;\nexport declare function createSignal<T>(value: T): [Accessor<T>, (value: T) => T];\n",
        ),
        (
            "src/counter.ts",
            "import { createSignal, type Accessor } from 'solid-js';\nexport function useCounter(): Accessor<number> { const [c, setC] = createSignal(0); setInterval(() => setC(c() + 1), 1000); return c; }\n",
        ),
        (
            "src/view.tsx",
            "import { useCounter } from './counter';\nexport function View() {\n  const count = useCounter();\n  return <div data-title={count} />;\n}\n",
        ),
    ] {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn check_typed(dir: &std::path::Path, args: &[&str], env: &[(&str, &str)]) -> (String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_solid-check"))
        .arg(dir)
        .arg("--no-cache")
        .args(args)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// With the type layer, the accessor is proven and reported with its fix; `--no-types` gives
/// the compiler's facts alone, which cannot decide it.
#[cfg(feature = "types")]
#[test]
fn types_refine_the_results_and_no_types_turns_them_off() {
    let dir = typed_project("types");
    // At `warn` (an error under the default preset) so the run exits 0.
    let (typed, err) = check_typed(
        &dir,
        &["--timings", "--rule", "solid/no-accessor-as-prop=warn"],
        &[],
    );
    assert!(
        typed.contains("src/view.tsx:4:27  warning  `count` is an accessor"),
        "{typed}\n{err}"
    );
    assert!(err.contains("session started"), "{err}");
    let (fast, err) = check_typed(&dir, &["--no-types", "--timings"], &[]);
    assert!(fast.contains("0 errors, 0 warnings"), "{fast}");
    assert!(err.contains("types off"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project whose `tsconfig.json` extends `config/base.json`, with a server function capturing
/// an enclosing function's untyped `this`: `solid/no-invalid-server-capture` reports it only
/// where TypeScript accepts it, so whether `noImplicitThis` holds after the `extends` merge
/// decides it (issue #56). The base lies beside no source: a config of any name is a program
/// that may judge the files it holds (`tsc -p config/base.json` checks `config/` alone).
#[cfg(feature = "types")]
fn extended_project(name: &str, base: &str, child: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("config")).unwrap();
    let options =
        r#""jsx": "preserve", "module": "esnext", "moduleResolution": "bundler", "noEmit": true"#;
    std::fs::write(
        dir.join("config/base.json"),
        format!(r#"{{ "compilerOptions": {{ {base}{options} }} }}"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("tsconfig.json"),
        format!(
            r#"{{ "extends": "./config/base.json", "compilerOptions": {{ {child} }}, "include": ["src"] }}"#
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/a.ts"),
        "export function g() { return async () => { \"use server\"; return this; }; }\n",
    )
    .unwrap();
    // The project says its server-function pass runs: without it the rule is silent (#88).
    std::fs::write(
        dir.join("solid-check.json"),
        r#"{ "serverDirective": "use server" }"#,
    )
    .unwrap();
    dir
}

/// Whether `solid-check` reports the `this` capture in [`extended_project`] (the cache in
/// `cache`, or none).
#[cfg(feature = "types")]
fn reports_this(dir: &std::path::Path, cache: Option<&std::path::Path>) -> bool {
    let mut command = Command::new(env!("CARGO_BIN_EXE_solid-check"));
    command
        .arg(dir)
        .args(["--rule", "solid/no-invalid-server-capture=warn"]);
    match cache {
        Some(cache) => command.env("SOLID_CHECK_CACHE_DIR", cache),
        None => command.arg("--no-cache"),
    };
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let out = String::from_utf8(output.stdout).unwrap();
    out.contains("solid/no-invalid-server-capture")
}

/// The `extends` merge is TypeScript's (issue #56): a child's explicit option overrides its
/// base's, and an explicit flag of the `strict` family overrides `strict` from either file.
/// Each case is TypeScript 7.0.2's verdict (`tsc -p .`: TS2683 at the `this` or not;
/// `tsc --showConfig` gives the merged options in the comment): the rule reports where TypeScript
/// accepts the `this`.
#[cfg(feature = "types")]
#[test]
fn extended_strict_options_merge_as_typescript_merges_them() {
    for (name, base, child, reported) in [
        // { strict: false }: accepted.
        ("ext-a", r#""strict": true, "#, r#""strict": false"#, true),
        // { strict: true }: TS2683.
        ("ext-b", r#""strict": false, "#, r#""strict": true"#, false),
        // { strict: false, strictNullChecks: true }: accepted.
        (
            "ext-c",
            r#""strictNullChecks": true, "#,
            r#""strict": false"#,
            true,
        ),
        // { strict: true, noImplicitThis: false }: accepted.
        (
            "ext-d",
            r#""strict": true, "noImplicitThis": false, "#,
            "",
            true,
        ),
        // { strict: false, noImplicitThis: true }: TS2683.
        (
            "ext-e",
            r#""noImplicitThis": true, "#,
            r#""strict": false"#,
            false,
        ),
        // { strict: false, noImplicitThis: true }: TS2683.
        (
            "ext-f",
            r#""strict": true, "#,
            r#""strict": false, "noImplicitThis": true"#,
            false,
        ),
    ] {
        let dir = extended_project(name, base, child);
        assert_eq!(reports_this(&dir, None), reported, "{name}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// An edit to an extended config named as no config is changes the type layer's environment
/// (issue #56): the persistent cache's answers from before the edit are not reused. The base's
/// `jsxImportSource` picks the JSX types a hyphenated attribute is checked against
/// (`Ask::AcceptsFunction`, which no program membership keys): a function type takes the
/// accessor (`solid/no-accessor-as-prop` reports), a `string` makes it TypeScript's TS2322.
#[cfg(feature = "types")]
#[test]
fn an_edit_to_an_extended_base_invalidates_the_cached_answers() {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-ext-edit", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let runtime = |attribute: &str| {
        format!(
            "export namespace JSX {{ type Element = any; interface IntrinsicElements {{ svg: {{ 'x-callback'?: {attribute} }} }} }}\n"
        )
    };
    let base = |source: &str| {
        format!(
            r#"{{ "compilerOptions": {{ "strict": true, "jsx": "preserve", "jsxImportSource": "{source}", "module": "esnext", "moduleResolution": "bundler", "noEmit": true }} }}"#
        )
    };
    for (path, text) in [
        (
            "tsconfig.json",
            r#"{ "extends": "./config/base.json", "include": ["src"] }"#.to_owned(),
        ),
        ("config/base.json", base("jsx-fn")),
        (
            "node_modules/solid-js/package.json",
            r#"{ "name": "solid-js", "version": "2.0.0", "types": "./index.d.ts" }"#.to_owned(),
        ),
        (
            "node_modules/solid-js/index.d.ts",
            "export type Accessor<T> = () => T;\nexport declare function createSignal<T>(value: T): [Accessor<T>, (value: T) => T];\n".to_owned(),
        ),
        (
            "node_modules/jsx-fn/jsx-runtime.d.ts",
            runtime("(el: unknown) => void"),
        ),
        ("node_modules/jsx-str/jsx-runtime.d.ts", runtime("string")),
        (
            "src/v.tsx",
            "import { createSignal } from 'solid-js';\nconst [count, setCount] = createSignal(0);\nsetCount(1);\nexport const V = () => <svg x-callback={count} />;\n".to_owned(),
        ),
    ] {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let cache = dir.with_extension("cache");
    let _ = std::fs::remove_dir_all(&cache);
    let reports = |cache: Option<&Path>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_solid-check"));
        command
            .arg(&dir)
            .args(["--rule", "solid/no-accessor-as-prop=warn"]);
        match cache {
            Some(cache) => command.env("SOLID_CHECK_CACHE_DIR", cache),
            None => command.arg("--no-cache"),
        };
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("solid/no-accessor-as-prop")
    };
    assert!(reports(Some(&cache)));
    // The base now picks the `string` attribute: TypeScript's to report, not the rule's.
    std::fs::write(dir.join("config/base.json"), base("jsx-str")).unwrap();
    assert!(!reports(None));
    assert!(!reports(Some(&cache)));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&cache);
}

/// `--watch` follows an edit to an extended base (issue #56): the type layer's environment
/// holds it, and the program reads it again.
#[cfg(feature = "types")]
#[test]
fn watch_follows_an_edit_to_an_extended_base() {
    let dir = extended_project("ext-watch", r#""strict": true, "#, "");
    let watch = Watch::typed(&dir, &["--rule", "solid/no-invalid-server-capture=warn"]);
    // Strict: TypeScript's TS2683, not reported.
    watch.started("0 errors, 0 warnings");
    let base = std::fs::read_to_string(dir.join("config/base.json")).unwrap();
    std::fs::write(
        dir.join("config/base.json"),
        base.replace(r#""strict": true"#, r#""strict": false"#),
    )
    .unwrap();
    watch.until("solid/no-invalid-server-capture");
    drop(watch);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A type layer that does not answer in time: the facts' results, one notice, exit 0.
#[cfg(feature = "types")]
#[test]
fn a_type_layer_timing_out_falls_back_to_the_facts() {
    let dir = typed_project("timeout");
    let (out, err) = check_typed(&dir, &[], &[("SOLID_CHECK_TYPES_TIMEOUT_MS", "0")]);
    assert!(out.contains("0 errors, 0 warnings"), "{out}");
    assert_eq!(err.matches("types unavailable").count(), 1, "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A build without the type layer: the facts' results and one notice when a rule asks.
#[cfg(not(feature = "types"))]
#[test]
fn without_a_type_layer_the_facts_decide() {
    let dir = typed_project("no-layer");
    let (out, err) = check_typed(&dir, &[], &[]);
    assert!(out.contains("0 errors, 0 warnings"), "{out}");
    assert_eq!(
        err.matches("this build has no type layer").count(),
        1,
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--watch` follows the configuration file: created, edited, made invalid (reported, the last
/// good one stays), removed (the defaults again), and with `--config` a file outside the root.
#[test]
fn watch_reloads_the_configuration() {
    let dir = std::env::temp_dir().join(format!(
        "solid-check-cli-{}-watch-config",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/greeting.tsx"),
        "export const Greeting = ({ name }) => <h1>{name}</h1>;\n",
    )
    .unwrap();
    let outside = std::env::temp_dir().join(format!(
        "solid-check-cli-{}-watch-config-outside",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();

    // An edit is acknowledged by its report or, when a reload changes no report,
    // by the `--timings` line naming the configuration it reloaded.
    let rule = "solid/no-destructure";

    // Without a file: `solid/v2-strict`, an error.
    let watch = Watch::start(&dir, &["--timings"]);
    watch.started("  error  ");
    let config = dir.join("solid-check.json");
    let warn = format!(r#"{{ "rules": {{ "{rule}": "warn" }} }}"#);
    let seen = watch.after(|| std::fs::write(&config, &warn).unwrap(), rule);
    assert!(
        seen.last().unwrap().contains("  warning  "),
        "created: {seen:#?}"
    );
    let off = format!(r#"{{ "rules": {{ "{rule}": "off" }} }}"#);
    watch.after(
        || std::fs::write(&config, &off).unwrap(),
        "src/greeting.tsx: no problems",
    );
    // Not a configuration: reported, and the last good one stays (nothing printed for it).
    let seen = watch.after(
        || std::fs::write(&config, r#"{ "rules": { "solid/no-destructure": 7 } }"#).unwrap(),
        "the previous configuration stays",
    );
    assert!(
        seen.last().unwrap().contains("unknown level `7`"),
        "{seen:#?}"
    );
    std::fs::remove_file(&config).unwrap();
    // The diagnostic line itself (the configuration error above also names the rule).
    let seen = watch.until("  error  ");
    assert!(seen.last().unwrap().contains(rule), "removed: {seen:#?}");
    drop(watch);

    // `--config` outside the root, with a `--rule` flag that keeps winning over it.
    let config = outside.join("lint.json");
    std::fs::write(&config, r#"{ "extends": "solid/v2" }"#).unwrap();
    let flag = format!("{rule}=warn");
    let watch = Watch::start(
        &dir,
        &[
            "--config",
            config.to_str().unwrap(),
            "--rule",
            &flag,
            "--timings",
        ],
    );
    let seen = watch.started(rule);
    assert!(
        seen.iter()
            .any(|line| line.contains(rule) && line.contains("  warning  ")),
        "{seen:#?}"
    );
    // The reload changes no report: its notice is the `--timings` line naming the file.
    std::fs::write(
        &config,
        r#"{ "extends": "solid/v2", "rules": { "solid/reactivity": "error" } }"#,
    )
    .unwrap();
    let config = std::fs::canonicalize(config).unwrap();
    watch.until_timing(config.to_str().unwrap());
    std::fs::write(
        dir.join("src/greeting.tsx"),
        "export const Greeting = (props) => { const name = props.name; return <h1>{name}</h1>; };\n",
    )
    .unwrap();
    let seen = watch.until("solid/reactivity");
    assert!(seen.last().unwrap().contains("  error  "), "{seen:#?}");
    drop(watch);

    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}

/// A watched ancestor can stay busy while an edit inside the project needs to be reported.
/// Before the batch limit, inotify (Linux) postponed the report until the activity stopped;
/// FSEvents (macOS) delivers in bursts with pauses, so there the test passes either way
/// (`watch::tests::a_batch_ends_though_its_events_never_pause` pins the limit itself).
#[test]
fn watch_reports_an_edit_during_ancestor_activity() {
    use std::sync::mpsc;
    use std::time::Duration;

    let dir = layout(
        "watch-ancestor-activity",
        &[(
            "project/greeting.tsx",
            "export const Greeting = ({ name }) => <h1>{name}</h1>;\n",
        )],
    );
    let root = dir.join("project");
    let watch = Watch::start(&root, &[]);
    watch.started("solid/no-destructure");
    std::thread::scope(|scope| {
        let (stop, stopped) = mpsc::channel::<()>();
        let (first_event, started) = mpsc::sync_channel(0);
        let noise = dir.join("activity.txt");
        scope.spawn(move || {
            std::fs::write(&noise, "outside the project").unwrap();
            first_event.send(()).unwrap();
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                stopped.recv_timeout(Duration::from_millis(1))
            {
                std::fs::remove_file(&noise).unwrap();
                std::fs::write(&noise, "outside the project").unwrap();
            }
        });
        started.recv().unwrap();
        std::fs::write(
            root.join("greeting.tsx"),
            "export const Greeting = (props) => <h1>{props.name}</h1>;\n",
        )
        .unwrap();
        watch.until("greeting.tsx: no problems");
        drop(stop);
    });
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The child's stdout and stderr lines, as they come.
struct Watch {
    child: std::process::Child,
    lines: std::sync::mpsc::Receiver<String>,
}
impl Watch {
    fn start(dir: &Path, args: &[&str]) -> Watch {
        Watch::spawn(dir, &["--no-types"], args)
    }
    /// With the type layer (`--watch` alone).
    #[cfg(feature = "types")]
    fn typed(dir: &Path, args: &[&str]) -> Watch {
        Watch::spawn(dir, &[], args)
    }
    fn spawn(dir: &Path, mode: &[&str], args: &[&str]) -> Watch {
        use std::io::BufRead;

        // Preserve write order across both streams so a readiness or timing line
        // follows the reports it acknowledges.
        let (output, writer) = std::io::pipe().unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_solid-check"))
            .arg(dir)
            .args(["--watch", "--no-cache"])
            .args(mode)
            .args(args)
            .env("SOLID_CHECK_CACHE_DIR", cache_dir())
            .stdout(writer.try_clone().unwrap())
            .stderr(writer)
            .spawn()
            .unwrap();
        let (sender, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(output)
                .lines()
                .map_while(Result::ok)
            {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Watch { child, lines }
    }

    /// Waits for a line containing `text`; the lines seen meanwhile.
    fn until(&self, text: &str) -> Vec<String> {
        self.read_until(text, |line| line.contains(text))
    }

    /// Waits for a completed batch that handled `path` among its edits or removals.
    fn until_timing(&self, path: &str) -> Vec<String> {
        self.read_until(&format!("timings for {path}"), |line| {
            line.strip_prefix("timings: ")
                .and_then(|line| line.split_once(" ("))
                .is_some_and(|(paths, _)| paths.split(", ").any(|name| name == path))
        })
    }

    fn read_until(&self, expected: &str, matches: impl Fn(&str) -> bool) -> Vec<String> {
        use std::sync::mpsc::RecvTimeoutError;
        use std::time::{Duration, Instant};

        let deadline = Instant::now() + Duration::from_secs(120);
        let mut seen = Vec::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    let done = matches(&line);
                    seen.push(line);
                    if done {
                        return seen;
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("the watcher exited before `{expected}`: {seen:#?}")
                }
            }
        }
        panic!("no line with `{expected}` in {seen:#?}");
    }

    /// Makes one edit and waits for the watcher to report its effect.
    fn after(&self, edit: impl FnOnce(), text: &str) -> Vec<String> {
        edit();
        self.until(text)
    }

    /// The CLI prints this after its initial report and after registering all watches.
    fn started(&self, report: &str) -> Vec<String> {
        let seen = self.read_until("solid-check: watching", |line| {
            line.starts_with("solid-check: watching ")
        });
        assert!(seen.iter().any(|line| line.contains(report)), "{seen:#?}");
        seen
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Writes `files` under a fresh directory named after `name`.
fn layout(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// `let n;` read: `solid/no-unassigned-vars`, reported only where TypeScript is known not to
/// check the file.
const UNASSIGNED: &str = "let n;\nexport const f = () => n;\n";

/// A repository's root marker: there the configs' search can prove a file unchecked.
const GIT: (&str, &str) = (".git/HEAD", "ref: refs/heads/main\n");

/// The coverage fact through the walk (rev-pr38 U5, and a config in a hidden directory): an
/// importer the walk skips (hidden, gitignored) leaves the file it imports unknown, not
/// unchecked; a hidden directory's config is read. `typescript@7.0.2` checks `lib/x.js` in each.
#[test]
fn coverage_is_not_unchecked_where_the_walk_cannot_see() {
    let program = |include: &str| {
        format!(
            r#"{{ "compilerOptions": {{ "checkJs": true, "noEmit": true }}, "include": ["{include}"] }}"#
        )
    };
    let hidden_importer = program(".storybook/*");
    let ignored_importer = program("gen");
    let hidden_config =
        r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["../lib"] }"#;
    let named = r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["lib"] }"#;
    let sibling = r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src", "../shared"] }"#;
    for (name, files) in [
        // rev2-pr38: a gitignored config (the walk skips it, TypeScript does not).
        (
            "ignored-config",
            vec![
                GIT,
                (".gitignore", "invisible/\n"),
                ("invisible/tsconfig.json", hidden_config),
                ("lib/x.js", UNASSIGNED),
            ],
        ),
        // rev2-pr38: a config of any name (`tsc -p project.json`), and an upper-case one.
        (
            "custom-entry",
            vec![GIT, ("project.json", named), ("lib/x.js", UNASSIGNED)],
        ),
        (
            "uppercase-config",
            vec![GIT, ("TSCONFIG.APP.JSON", named), ("lib/x.js", UNASSIGNED)],
        ),
        // rev2-pr38: a base of another name checks, the config extending it does not.
        (
            "extended-unmatched-name",
            vec![
                GIT,
                ("base.json", named),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "compilerOptions": { "checkJs": false } }"#,
                ),
                ("lib/x.js", UNASSIGNED),
            ],
        ),
        // rev2-pr38: run on a package whose sibling includes it, inside a nested repository
        // or with no marker at all.
        (
            "nested-git",
            vec![
                ("pnpm-workspace.yaml", "packages:\n  - packages/*\n"),
                ("packages/a/tsconfig.json", sibling),
                ("packages/shared/.git/HEAD", "ref: refs/heads/main\n"),
                ("packages/shared/x.js", UNASSIGNED),
            ],
        ),
        (
            "no-markers",
            vec![
                ("packages/a/tsconfig.json", sibling),
                ("packages/shared/x.js", UNASSIGNED),
            ],
        ),
        (
            "hidden-importer",
            vec![
                ("tsconfig.json", hidden_importer.as_str()),
                (".storybook/preview.ts", "import '../lib/x.js';\n"),
                ("lib/x.js", UNASSIGNED),
            ],
        ),
        (
            "ignored-importer",
            vec![
                ("tsconfig.json", ignored_importer.as_str()),
                (".gitignore", "gen/\n"),
                ("gen/main.ts", "import '../lib/x.js';\n"),
                ("lib/x.js", UNASSIGNED),
            ],
        ),
        (
            "hidden-config",
            vec![
                (".storybook/tsconfig.json", hidden_config),
                ("lib/x.js", UNASSIGNED),
            ],
        ),
    ] {
        let dir = layout(name, &files);
        let checked = if name.ends_with("-git") || name == "no-markers" {
            dir.join("packages/shared")
        } else {
            dir.clone()
        };
        let (_, out, _) = run(&checked, &["--no-types", "--no-cache"]);
        assert!(!out.contains("no-unassigned-vars"), "{name}: {out}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    // rev2-pr38: a named config that is a symbolic link to `project.json`.
    let dir = layout(
        "symlink-named-config",
        &[GIT, ("project.json", named), ("lib/x.js", UNASSIGNED)],
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("project.json", dir.join("tsconfig.app.json")).unwrap();
        let (_, out, _) = run(&dir, &["--no-types", "--no-cache"]);
        assert!(!out.contains("no-unassigned-vars"), "symlink: {out}");
    }
    std::fs::remove_dir_all(dir).unwrap();
    // The control: no config of the repository checks JavaScript, so the file is known
    // unchecked; outside a repository the search cannot be complete.
    let dir = layout("no-checking-config", &[GIT, ("lib/x.js", UNASSIGNED)]);
    let (_, out, _) = run(&dir, &["--no-types", "--no-cache"]);
    assert!(out.contains("no-unassigned-vars"), "{out}");
    std::fs::remove_dir_all(dir).unwrap();
    let dir = layout("no-repository", &[("lib/x.js", UNASSIGNED)]);
    let (_, out, _) = run(&dir, &["--no-types", "--no-cache"]);
    assert!(!out.contains("no-unassigned-vars"), "{out}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// #148: an extracted archive (no `.git` anywhere above): where its project ends cannot be
/// known (a sibling's config may check it), so `no-unassigned-vars` stays silent in its
/// JavaScript, and one note on stderr says why, names that rule among those it silences, and
/// says what lifts it: `git init` at the project's root, after which the rule reports and no
/// note is printed.
#[test]
fn an_archive_with_no_repository_is_noted_and_lifted_by_git_init() {
    let package = [
        ("app/package.json", r#"{ "name": "app", "private": true }"#),
        (
            "app/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "noEmit": true } }"#,
        ),
        ("app/lib/x.js", UNASSIGNED),
    ];
    let dir = layout("archive", &package);
    let (_, out, err) = run(&dir.join("app"), &["--no-types", "--no-cache"]);
    assert!(!out.contains("no-unassigned-vars"), "{out}");
    let notes: Vec<&str> = err.lines().filter(|line| line.contains("note:")).collect();
    assert_eq!(notes.len(), 1, "{err}");
    assert!(
        notes[0].contains("no repository (`.git`)")
            && notes[0].contains("solid/no-unassigned-vars")
            && notes[0].contains("git init"),
        "{err}"
    );
    // A rule that does not read the coverage is not named.
    assert!(
        !notes[0].contains("solid/no-destructure") && !notes[0].contains("solid/prefer-for"),
        "{err}"
    );
    std::fs::create_dir_all(dir.join("app/.git")).unwrap();
    std::fs::write(dir.join("app/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let (_, out, err) = run(&dir.join("app"), &["--no-types", "--no-cache"]);
    assert!(out.contains("no-unassigned-vars"), "{out}");
    assert!(!err.contains("note:"), "{err}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// `--watch` follows the configs the coverage fact reads (rev-pr38 U9, U10): an edit of a file
/// a config extends under another name (`base.json`), and a config created after the start.
#[test]
fn watch_follows_the_coverage_configs() {
    let dir = layout(
        "watch-coverage",
        &[
            GIT,
            (
                "tsconfig.json",
                r#"{ "extends": "./base.json", "include": ["src"] }"#,
            ),
            ("base.json", r#"{ "compilerOptions": { "allowJs": true } }"#),
            ("src/a.js", UNASSIGNED),
            ("lib/b.js", UNASSIGNED),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    watch.started("no-unassigned-vars");
    // `base.json` turns `checkJs` on: `src/a.js` is checked, `lib/b.js` may be.
    std::fs::write(
        dir.join("base.json"),
        r#"{ "compilerOptions": { "checkJs": true } }"#,
    )
    .unwrap();
    watch.until("lib/b.js: no problems");
    std::fs::write(
        dir.join("base.json"),
        r#"{ "compilerOptions": { "allowJs": true } }"#,
    )
    .unwrap();
    let seen = watch.until("no-unassigned-vars");
    assert!(
        seen.iter().any(|line| line.contains("lib/b.js")),
        "{seen:#?}"
    );
    // A config created after the start, of a name the start's walk did not list.
    std::fs::write(
        dir.join("tsconfig.lib.json"),
        r#"{ "compilerOptions": { "checkJs": true }, "include": ["lib"] }"#,
    )
    .unwrap();
    watch.until("lib/b.js: no problems");
    // Removed, then created again by renaming a temporary file (an atomic save, rev2-pr38).
    std::fs::remove_file(dir.join("tsconfig.lib.json")).unwrap();
    watch.until("no-unassigned-vars");
    std::fs::write(
        dir.join("tsconfig.app.json.tmp"),
        r#"{ "compilerOptions": { "checkJs": true }, "include": ["lib"] }"#,
    )
    .unwrap();
    std::fs::rename(
        dir.join("tsconfig.app.json.tmp"),
        dir.join("tsconfig.app.json"),
    )
    .unwrap();
    watch.until("lib/b.js: no problems");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// `--watch` after a `tsconfig.json` edit (fable-pr50 E1): the reset to the facts alone is
/// published with the answer that follows, also when the answer equals the facts' result. An
/// untyped `this` in a server function is reported unless TypeScript rejects it (TS2683 under
/// `noImplicitThis`): `strict` decides it, in both directions and twice.
#[cfg(feature = "types")]
#[test]
fn watch_publishes_a_config_edit_s_answers() {
    let config = |strict: bool| {
        format!(
            r#"{{ "compilerOptions": {{ "strict": {strict}, "noEmit": true }}, "include": ["src"] }}"#
        )
    };
    let dir = layout(
        "watch-types-env",
        &[
            ("tsconfig.json", &config(true)),
            ("solid-check.json", r#"{ "serverDirective": "use server" }"#),
            (
                "src/server.ts",
                "export function f() { return async () => { \"use server\"; return this.x; }; }\n",
            ),
        ],
    );
    let watch = Watch::typed(&dir, &[]);
    let seen = watch.started("0 errors");
    // Not a repository: the note on what TypeScript checks names the rule too (#148).
    assert!(
        !seen
            .iter()
            .any(|line| line.contains("no-invalid-server-capture") && !line.contains("note:")),
        "{seen:#?}"
    );
    for strict in [false, true, false, true] {
        std::fs::write(dir.join("tsconfig.json"), config(strict)).unwrap();
        if strict {
            watch.until("src/server.ts: no problems");
        } else {
            watch.until("no-invalid-server-capture");
        }
    }
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

// imports:begin
/// A project whose packages have Solid 2.0.4's shape: `@solidjs/web` imports `For`, `Show`,
/// `untrack` from `solid-js` and re-exports them; `solid-js` re-exports `untrack` from
/// `@solidjs/signals`; no `export *`. A repository whose `jsconfig.json` checks no JavaScript.
fn imports_project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let package = |name: &str, main: &str| {
        format!(
            r#"{{ "name": "{name}", "version": "2.0.4", "type": "module", "exports": {{ ".": "./{main}" }} }}"#
        )
    };
    let solid = package("solid-js", "dist/solid.js");
    let signals = package("@solidjs/signals", "dist/index.js");
    let web = package("@solidjs/web", "dist/web.js");
    let mut all: Vec<(&str, &str)> = vec![
        GIT,
        (
            "jsconfig.json",
            r#"{ "compilerOptions": { "checkJs": false } }"#,
        ),
        ("node_modules/solid-js/package.json", &solid),
        (
            "node_modules/solid-js/dist/solid.js",
            "import { untrack } from '@solidjs/signals';\nexport function createSignal() {}\nexport function For() {}\nexport function Show() {}\nexport { untrack };\n",
        ),
        ("node_modules/@solidjs/signals/package.json", &signals),
        (
            "node_modules/@solidjs/signals/dist/index.js",
            "export function untrack() {}\n",
        ),
        ("node_modules/@solidjs/web/package.json", &web),
        (
            "node_modules/@solidjs/web/dist/web.js",
            "import { For, Show, untrack } from 'solid-js';\nexport function render() {}\nexport function useHead() {}\nexport { For, Show, untrack };\n",
        ),
    ];
    all.extend_from_slice(files);
    layout(name, &all)
}

/// `solid/imports`' reports (`file:line:column`, with a fix or not).
fn imports_reports(dir: &Path, args: &[&str]) -> Vec<(String, bool)> {
    let (_, out, err) = run(
        dir,
        &[
            &[
                "--no-cache",
                "--format",
                "json",
                "--rule",
                "solid/imports=warn",
            ][..],
            args,
        ]
        .concat(),
    );
    assert!(!err.contains("panicked"), "{err}");
    let json: serde_json::Value =
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}\n{err}"));
    let mut found = Vec::new();
    for file in json["files"].as_array().unwrap() {
        for diagnostic in file["diagnostics"].as_array().unwrap() {
            if diagnostic["rule"] != "solid/imports" {
                continue;
            }
            found.push((
                format!(
                    "{}:{}:{}",
                    file["path"].as_str().unwrap(),
                    diagnostic["line"],
                    diagnostic["column"]
                ),
                !diagnostic["suggestions"].as_array().unwrap().is_empty(),
            ));
        }
    }
    found.sort();
    found
}

/// The rule against the packages' own resolution, the same in every mode and from each file
/// alone (opus-pr34 2 and 3: the answers once depended on other files and on the type pass).
#[test]
fn imports_from_the_packages_in_every_mode() {
    let files = [
        // The plugin's suite and the headline example: missing exports, alone in their files;
        // no fix without an import of `@solidjs/web` to move into.
        (
            "src/main.jsx",
            "import { render } from 'solid-js';\nrender();\n",
        ),
        (
            "src/head.jsx",
            "import { createSignal, useHead } from 'solid-js';\nexport { createSignal, useHead };\n",
        ),
        // Re-exported: the same binding, a working import (gate-pr34 A): silent.
        (
            "src/list.jsx",
            "import { createSignal } from 'solid-js';\nimport { For, render } from '@solidjs/web';\nexport { createSignal, For, render };\n",
        ),
        (
            "src/web-only.jsx",
            "import { Show } from '@solidjs/web';\nexport { Show };\n",
        ),
        // A missing one with an import of `@solidjs/web` to move into: fixed.
        (
            "src/both.jsx",
            "import { render } from '@solidjs/web';\nimport { useHead, createSignal } from 'solid-js';\nexport { render, useHead, createSignal };\n",
        ),
        // TypeScript reports a missing export (TS2305): nothing.
        (
            "src/typed.tsx",
            "import { useHead } from 'solid-js';\nimport { untrack } from '@solidjs/web';\nexport { useHead, untrack };\n",
        ),
        // `// @ts-nocheck` in a TypeScript file: its compiler erases the imports it finds
        // unused, so what runs is not what is written (sol-pr34 4): nothing.
        (
            "src/nocheck.tsx",
            "// @ts-nocheck\nimport { createSignal } from '@solidjs/web';\nexport { createSignal };\n",
        ),
    ];
    let dir = imports_project("imports-modes", &files);
    let expected = vec![
        ("src/both.jsx:2:10".to_owned(), true),
        ("src/head.jsx:1:24".to_owned(), false),
        ("src/main.jsx:1:10".to_owned(), false),
    ];
    assert_eq!(imports_reports(&dir, &[]), expected);
    assert_eq!(imports_reports(&dir, &["--no-types"]), expected);
    assert_eq!(imports_reports(&dir, &["--eager-packages"]), expected);
    // Without the packages nothing is known: nothing.
    assert_eq!(imports_reports(&dir, &["--no-packages"]), vec![]);
    for (path, text) in files {
        let alone = imports_project("imports-alone", &[(path, text)]);
        let among: Vec<_> = expected
            .iter()
            .filter(|(at, _)| at.starts_with(path))
            .cloned()
            .collect();
        assert_eq!(imports_reports(&alone, &["--no-types"]), among, "{path}");
        let _ = std::fs::remove_dir_all(&alone);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// gate-pr34 B: TypeScript 7 checks a JavaScript file a checked program reaches by an import,
/// root or not (`typescript@7.0.2` reports TS2305 at `helper.js:1:9` with `files: ["main.ts"]`
/// and with the helper excluded): the coverage fact leaves it unknown, and nothing is reported.
/// So is a file no root imports (an import the walk cannot see may bring it in). Under
/// `// @ts-nocheck` TypeScript reports nothing, but a program that holds JavaScript may emit
/// the file (sol-pr34 4), so the import is not proven to run as written: nothing either.
#[test]
fn imports_leaves_javascript_a_typescript_program_may_hold() {
    let config = |roots: &str| {
        format!(
            r#"{{ "compilerOptions": {{ "allowJs": true, "checkJs": true, "noEmit": true, "skipLibCheck": true, "module": "nodenext" }}, {roots} }}"#
        )
    };
    let helper = "import { render } from 'solid-js';\nconsole.log(render);\n";
    let nocheck = format!("// @ts-nocheck\n{helper}");
    for (name, roots) in [
        ("imports-files", r#""files": ["main.ts"]"#),
        (
            "imports-excluded",
            r#""include": ["main.ts"], "exclude": ["helper.js"]"#,
        ),
    ] {
        let tsconfig = config(roots);
        let dir = imports_project(
            name,
            &[
                ("package.json", r#"{ "type": "module" }"#),
                ("tsconfig.json", &tsconfig),
                ("main.ts", "import './helper.js';\n"),
                ("helper.js", helper),
                ("other.js", helper),
                ("nocheck.js", &nocheck),
            ],
        );
        for args in [&[][..], &["--no-types"][..]] {
            assert_eq!(imports_reports(&dir, args), vec![], "{name} {args:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    // Which configs let TypeScript emit JavaScript (as CommonJS, for one): `allowJs` that is
    // not beside `noEmit: true`, on a command line too, and a config that turns `noEmit` off
    // (a `jsconfig.json` emits nothing otherwise).
    for (name, file, text, reported) in [
        (
            "emit-allow",
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "module": "commonjs", "outDir": "out" } }"#,
            false,
        ),
        (
            "emit-allow-no-emit",
            "tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "noEmit": true } }"#,
            true,
        ),
        (
            "emit-build",
            "tsconfig.build.json",
            r#"{ "extends": "./jsconfig.json", "compilerOptions": { "noEmit": false, "module": "commonjs" } }"#,
            false,
        ),
        (
            "emit-script",
            "package.json",
            r#"{ "type": "module", "scripts": { "build": "tsc --allowJs --module commonjs helper.js" } }"#,
            false,
        ),
        (
            "emit-script-check",
            "package.json",
            r#"{ "type": "module", "scripts": { "typecheck": "tsc --noEmit" } }"#,
            true,
        ),
    ] {
        let dir = imports_project(name, &[(file, text), ("helper.js", helper)]);
        let expected = if reported {
            vec![("helper.js:1:10".to_owned(), false)]
        } else {
            vec![]
        };
        assert_eq!(imports_reports(&dir, &["--no-types"]), expected, "{name}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `@solidjs/web`'s `solid-js` is another copy than the importer's, or the importer has no
/// `solid-js` of its own (gate-pr34 A, opus-pr34 1): a name `@solidjs/web` exports is never
/// reported, whatever it resolves to; a missing one still is.
#[test]
fn imports_through_another_copy_of_solid() {
    let dir = imports_project(
        "imports-copy",
        &[
            (
                "node_modules/@solidjs/web/node_modules/solid-js/package.json",
                r#"{ "name": "solid-js", "version": "2.0.3", "type": "module", "exports": { ".": "./dist/solid.js" } }"#,
            ),
            (
                "node_modules/@solidjs/web/node_modules/solid-js/dist/solid.js",
                "export function For() {}\nexport function Show() {}\nexport function untrack() {}\n",
            ),
            (
                "src/list.jsx",
                "import { createSignal } from 'solid-js';\nimport { For, createSignal as s } from '@solidjs/web';\nexport { createSignal, For, s };\n",
            ),
        ],
    );
    let expected = vec![("src/list.jsx:2:15".to_owned(), true)];
    assert_eq!(imports_reports(&dir, &[]), expected);
    assert_eq!(imports_reports(&dir, &["--eager-packages"]), expected);
    let _ = std::fs::remove_dir_all(&dir);
}
// imports:end

// no-single-arg-create-effect:begin
const EFFECT_RULE: &str = "solid/no-single-arg-create-effect";

/// The one-function call at the module's top level, unchecked by its own pragma.
const EFFECT: &str =
    "// @ts-nocheck\nimport { createEffect } from 'solid-js';\ncreateEffect(() => 1);\n";

/// A repository with Solid's packages installed (2.0.4's `exports` for `solid-js`), the rule on
/// and no server render (`render`, `resolve`: the rest of `solid-check.json`), then `files`.
fn effect_project(name: &str, settings: &str, files: &[(&str, &str)]) -> PathBuf {
    let config = format!(
        r#"{{ "rules": {{ "{EFFECT_RULE}": "warn" }}, "render": {{ "serverRender": false }}{settings} }}"#
    );
    let mut all: Vec<(&str, &str)> = vec![
        GIT,
        ("solid-check.json", &config),
        (
            "node_modules/solid-js/package.json",
            r#"{ "name": "solid-js", "version": "2.0.4", "type": "module",
                 "exports": { ".": { "worker": "./dist/server.js", "browser": "./dist/solid.js", "deno": "./dist/server.js", "node": "./dist/server.js", "default": "./dist/solid.js" } } }"#,
        ),
        (
            "node_modules/solid-js/dist/solid.js",
            "export function createEffect() {}\n",
        ),
        (
            "node_modules/solid-js/dist/server.js",
            "export function createEffect() {}\n",
        ),
    ];
    all.extend_from_slice(files);
    layout(name, &all)
}

/// The rule's reports, as `file:line:column`.
fn effect_reports(dir: &Path, args: &[&str]) -> Vec<String> {
    let (_, out, err) = run(dir, &[&["--format", "json"][..], args].concat());
    assert!(!err.contains("panicked"), "{err}");
    let json: serde_json::Value =
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}\n{err}"));
    let mut found = Vec::new();
    for file in json["files"].as_array().unwrap() {
        for diagnostic in file["diagnostics"].as_array().unwrap() {
            if diagnostic["rule"] == EFFECT_RULE {
                found.push(format!(
                    "{}:{}:{}",
                    file["path"].as_str().unwrap(),
                    diagnostic["line"],
                    diagnostic["column"]
                ));
            }
        }
    }
    found.sort();
    found
}

/// #158 (u1): the persistent cache's answer to "does TypeScript check `lib/effect.js`" follows
/// the program inputs the walk does not load. `tsconfig.json` checks `src`; `lib/effect.js` is
/// in no program, so the rule reports its call (`tsc` is clean) until a module under `src`
/// imports it (`tsc` then reports TS2554 there: the rule must stay silent). Each importer is
/// one the walk never loads: a `.mjs`, a gitignored `.js`, a gitignored declaration file. Every
/// warm run prints what a cold one (`--no-cache`) prints: an importer added, edited (the
/// `.mjs` first imports nothing) and removed, and a config edit that brings a script in.
#[cfg(feature = "types")]
#[test]
fn single_arg_create_effect_cache_follows_untracked_importers() {
    let dir = effect_project(
        "effect-untracked",
        "",
        &[
            ("package.json", r#"{ "name": "u1", "type": "module" }"#),
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "strict": true, "noEmit": true, "module": "esnext", "moduleResolution": "bundler", "target": "esnext" }, "include": ["src"] }"#,
            ),
            ("src/a.ts", "export const a = 1;\n"),
            (
                "lib/effect.js",
                // A top-level call: `executes` proves it runs once the module loads.
                "import { createEffect } from 'solid-js';\nexport function setup() {}\ncreateEffect(() => {});\n",
            ),
            (
                "tools/run.mjs",
                "import { setup } from '../lib/effect.js';\nsetup();\n",
            ),
            (".gitignore", "src/gen.js\nsrc/ambient.d.ts\n"),
        ],
    );
    let reported = vec!["lib/effect.js:3:1".to_owned()];
    let silent = Vec::<String>::new();
    let importer = "import { setup } from '../lib/effect.js';\nsetup();\n";
    // Whether a warm run asked TypeScript nothing (every answer from the cache).
    let all_cached = || {
        let (_, _, err) = run(&dir, &["--timings"]);
        err.contains(" 0 questions asked")
    };
    let step = |name: &str, expected: &Vec<String>, kept: bool| {
        assert_eq!(
            &effect_reports(&dir, &["--no-cache"]),
            expected,
            "{name}: cold"
        );
        assert_eq!(&effect_reports(&dir, &[]), expected, "{name}: warm");
        // Once more: what the previous run kept.
        assert_eq!(&effect_reports(&dir, &[]), expected, "{name}: warm again");
        // Kept unless a program holds a module the walk does not load (read as it is, never
        // kept: its edit is not in the key).
        assert_eq!(all_cached(), kept, "{name}: from the cache");
    };
    step("start", &reported, true);
    // A `.mjs` importer: added importing nothing, then edited to import, then removed.
    std::fs::write(dir.join("src/main.mjs"), "export {};\n").unwrap();
    step("an .mjs importing nothing", &reported, false);
    std::fs::write(dir.join("src/main.mjs"), importer).unwrap();
    step("the .mjs edited to import", &silent, false);
    std::fs::remove_file(dir.join("src/main.mjs")).unwrap();
    step("the .mjs removed", &reported, true);
    // A gitignored module.
    std::fs::write(dir.join("src/gen.js"), importer).unwrap();
    step("a gitignored importer", &silent, false);
    std::fs::remove_file(dir.join("src/gen.js")).unwrap();
    step("the gitignored importer removed", &reported, true);
    // A gitignored declaration file: an import brings the module into the program too.
    std::fs::write(dir.join("src/ambient.d.ts"), "export {};\n").unwrap();
    step("a declaration file importing nothing", &reported, true);
    std::fs::write(
        dir.join("src/ambient.d.ts"),
        "import '../lib/effect.js';\nexport {};\n",
    )
    .unwrap();
    step("the declaration file edited to import", &silent, true);
    std::fs::remove_file(dir.join("src/ambient.d.ts")).unwrap();
    step("the declaration file removed", &reported, true);
    // A config edit: `tools/run.mjs` (there from the start) is now in the program.
    std::fs::write(
        dir.join("tsconfig.json"),
        r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "strict": true, "noEmit": true, "module": "esnext", "moduleResolution": "bundler", "target": "esnext" }, "include": ["src", "tools"] }"#,
    )
    .unwrap();
    step("a config taking the script in", &silent, false);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #164: the persistent cache's "TypeScript accepts this" answer follows what the programs read
/// under `node_modules`, whatever the lockfile says. `solid/jsx-no-script-url` reports
/// `href="javascript:..."` only where TypeScript accepts it (`Ask::Rejected([2322])`); here
/// `href`'s type comes from a file under `node_modules`, so an edit there turns TS2322 on. Each
/// warm run prints what a cold one (`--no-cache`) prints, and once the new state is recorded
/// the next warm run is answered from the cache again. The review's cases (opus-pr163 B1): a
/// monorepo checked from a package (the workspace root's lockfile and `node_modules`), no
/// lockfile, an unchanged lockfile, a gitignored one, a package's JSON read with
/// `resolveJsonModule`, a `node_modules` directory in the sources reached by a relative import;
/// and a package added with no lockfile, a `package.json` whose `types` moves; then where
/// resolution found nothing (opus-pr165 B1): an untyped package gaining its types, a file
/// beside one the program read, a file in a package nothing was read from. Then S1: a program
/// holding a `.d.mts` is answered from the cache.
#[cfg(feature = "types")]
#[test]
fn script_url_cache_follows_node_modules() {
    const RULE: &str = "solid/jsx-no-script-url";
    let reports = |dir: &Path, args: &[&str]| -> Vec<String> {
        let (_, out, err) = run(dir, &[&["--format", "json"][..], args].concat());
        assert!(!err.contains("panicked"), "{err}");
        let json: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}\n{err}"));
        let mut found = Vec::new();
        for file in json["files"].as_array().unwrap() {
            for diagnostic in file["diagnostics"].as_array().unwrap() {
                if diagnostic["rule"] == RULE {
                    found.push(format!(
                        "{}:{}",
                        file["path"].as_str().unwrap(),
                        diagnostic["line"]
                    ));
                }
            }
        }
        found
    };
    let all_cached = |dir: &Path| {
        let (_, _, err) = run(dir, &["--timings"]);
        err.contains(" 0 questions asked")
    };
    let reported = vec!["src/view.tsx:1".to_owned()];
    let silent = Vec::<String>::new();
    // The app: `href` typed by `jsx.d.ts` as `ty`.
    let app = |ty: &str| -> Vec<(String, String)> {
        vec![
            ("package.json".into(), r#"{ "name": "app" }"#.into()),
            (
                "solid-check.json".into(),
                format!(r#"{{ "rules": {{ "{RULE}": "warn" }} }}"#),
            ),
            (
                "tsconfig.json".into(),
                r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "resolveJsonModule": true }, "include": ["src"] }"#.into(),
            ),
            (
                "src/jsx.d.ts".into(),
                format!(
                    "declare global {{ namespace JSX {{ interface Element {{}} interface IntrinsicElements {{ a: {{ href?: {ty} }} }} }} }}\nexport {{}};\n"
                ),
            ),
            (
                "src/view.tsx".into(),
                "export const A = () => <a href=\"javascript:void(0)\" />;\n".into(),
            ),
        ]
    };
    let write = |dir: &Path, path: &str, text: &str| {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    // `files` (the app under `app_at`), checked from `app_at`: reported (TypeScript accepts the
    // `href`); then `change` turns TS2322 on, and the rule must go silent, warm as cold.
    let case =
        |name: &str, app_at: &str, ty: &str, files: &[(&str, &str)], change: &[(&str, &str)]| {
            let root = std::env::temp_dir()
                .join(format!("solid-check-cli-{}-nm-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            write(&root, GIT.0, GIT.1);
            let dir = root.join(app_at);
            for (path, text) in app(ty) {
                write(&dir, &path, &text);
            }
            for (path, text) in files {
                write(&root, path, text);
            }
            assert_eq!(
                reports(&dir, &["--no-cache"]),
                reported,
                "{name}: cold before"
            );
            assert_eq!(reports(&dir, &[]), reported, "{name}: warm before");
            assert!(all_cached(&dir), "{name}: kept before");
            for (path, text) in change {
                write(&root, path, text);
            }
            assert_eq!(reports(&dir, &["--no-cache"]), silent, "{name}: cold after");
            assert_eq!(reports(&dir, &[]), silent, "{name}: warm after");
            assert_eq!(reports(&dir, &[]), silent, "{name}: warm again");
            assert!(all_cached(&dir), "{name}: kept after");
            let _ = std::fs::remove_dir_all(&root);
        };
    let tp = "node_modules/@types/tp/index.d.ts";
    let string = "export type H = string;\n";
    let number = "export type H = number;\n";
    case(
        "monorepo",
        "packages/app",
        "import('tp').H",
        &[
            ("pnpm-workspace.yaml", "packages: [packages/*]\n"),
            ("pnpm-lock.yaml", "lock: v1\n"),
            (tp, string),
        ],
        &[(tp, number), ("pnpm-lock.yaml", "lock: v2\n")],
    );
    case(
        "no-lockfile",
        "",
        "import('tp').H",
        &[(tp, string)],
        &[(tp, number)],
    );
    case(
        "same-lockfile",
        "",
        "import('tp').H",
        &[("pnpm-lock.yaml", "lock: v1\n"), (tp, string)],
        &[(tp, number)],
    );
    case(
        "ignored-lockfile",
        "",
        "import('tp').H",
        &[
            (".gitignore", "pnpm-lock.yaml\nnode_modules\n"),
            ("pnpm-lock.yaml", "lock: v1\n"),
            (tp, string),
        ],
        &[(tp, number), ("pnpm-lock.yaml", "lock: v2\n")],
    );
    case(
        "package-json-module",
        "",
        "typeof import('pkg/cfg.json')['h']",
        &[
            (
                "node_modules/pkg/package.json",
                r#"{ "name": "pkg", "version": "1.0.0" }"#,
            ),
            ("node_modules/pkg/cfg.json", r#"{ "h": "x" }"#),
        ],
        &[("node_modules/pkg/cfg.json", r#"{ "h": 1 }"#)],
    );
    case(
        "relative-node-modules",
        "",
        "import('./node_modules/h').H",
        &[("src/node_modules/h/index.d.ts", string)],
        &[("src/node_modules/h/index.d.ts", number)],
    );
    case(
        "package-added",
        "",
        "import('tp').H",
        &[("node_modules/.keep", "")],
        &[(tp, number)],
    );
    case(
        "types-moved",
        "",
        "import('tp').H",
        &[
            (
                "node_modules/tp/package.json",
                r#"{ "name": "tp", "types": "a.d.ts" }"#,
            ),
            ("node_modules/tp/a.d.ts", string),
            ("node_modules/tp/b.d.ts", number),
        ],
        &[(
            "node_modules/tp/package.json",
            r#"{ "name": "tp", "types": "b.d.ts" }"#,
        )],
    );
    // #165 B1: where resolution looked and found nothing, or took an untyped `.js`. An
    // untyped package gains its types (patch-package's "add types"); a file appears beside one
    // the program read (`import('tp/extra')` failed, `tp/index.d.ts` an input); the same with
    // nothing of the package read.
    let untyped = [
        (
            "node_modules/tp/package.json",
            r#"{ "name": "tp", "version": "1.0.0", "main": "index.js" }"#,
        ),
        ("node_modules/tp/index.js", "exports.kind = 'x';\n"),
    ];
    case(
        "untyped-gains-types",
        "",
        "import('tp').Href",
        &untyped,
        &[("node_modules/tp/index.d.ts", "export type Href = number;\n")],
    );
    case(
        "beside-an-input",
        "",
        "import('tp').H & import('tp/extra').H",
        &[
            ("node_modules/tp/package.json", r#"{ "name": "tp" }"#),
            ("node_modules/tp/index.d.ts", string),
        ],
        &[("node_modules/tp/extra.d.ts", number)],
    );
    case(
        "nothing-of-it-read",
        "",
        "import('tp/extra').H",
        &untyped,
        &[("node_modules/tp/extra.d.ts", number)],
    );
    // S1: a `.d.mts` (and a `.d.cts`) in the program is keyed by its text, so the answer is
    // kept; an edit is asked again.
    for extension in ["mts", "cts"] {
        let root = std::env::temp_dir().join(format!(
            "solid-check-cli-{}-nm-d{extension}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        write(&root, GIT.0, GIT.1);
        let module = if extension == "mts" { "mjs" } else { "cjs" };
        for (path, text) in app(&format!("import('./h.{module}').H")) {
            write(&root, &path, &text);
        }
        let declaration = format!("src/h.d.{extension}");
        write(&root, &declaration, string);
        assert_eq!(
            reports(&root, &["--no-cache"]),
            reported,
            "d.{extension}: cold"
        );
        assert_eq!(reports(&root, &[]), reported, "d.{extension}: warm");
        assert!(all_cached(&root), "d.{extension}: kept");
        write(&root, &declaration, number);
        assert_eq!(
            reports(&root, &["--no-cache"]),
            silent,
            "d.{extension}: cold after"
        );
        assert_eq!(reports(&root, &[]), silent, "d.{extension}: warm after");
        assert!(all_cached(&root), "d.{extension}: kept after");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// opus-pr23-r2 B2 and its siblings: the build `solid-js`'s entry is picked by, from
/// `--platform` and `--conditions` (or `resolve` in the configuration). Node resolves with
/// `node` whatever conditions are listed, so `--platform node --conditions development` is
/// the server entry, which runs the call (executed in `solid_equiv`); a browser platform with
/// a runtime's condition is not known; a test runner's file is the runner's.
#[test]
fn single_arg_create_effect_by_platform_and_conditions() {
    let files = [
        ("src/main.jsx", EFFECT),
        ("src/main.test.jsx", EFFECT),
        ("src/__tests__/main.jsx", EFFECT),
    ];
    let dir = effect_project("effect-build", "", &files);
    let reported = vec!["src/main.jsx:3:1".to_owned()];
    let silent = Vec::<String>::new();
    for (flags, expected) in [
        (&[][..], &reported),
        (&["--platform", "browser"][..], &reported),
        (&["--platform", "node"][..], &silent),
        // B2's reproducer, by flags.
        (
            &["--platform", "node", "--conditions", "development"][..],
            &silent,
        ),
        (
            &["--platform", "node", "--conditions", "production,import"][..],
            &silent,
        ),
        (
            &["--platform", "node", "--conditions", "worker"][..],
            &silent,
        ),
        // `node --conditions=browser` loads the browser entry.
        (
            &["--platform", "node", "--conditions", "browser"][..],
            &reported,
        ),
        (&["--conditions", "development"][..], &reported),
        (&["--conditions", "browser,node"][..], &reported),
        (&["--conditions", "worker,browser"][..], &silent),
        // A browser platform with a runtime's condition: the two disagree.
        (&["--conditions", "node"][..], &silent),
        (&["--conditions", "deno"][..], &silent),
        (&["--conditions", "bun"][..], &silent),
    ] {
        // With the persistent cache, in this order: an entry made under one build is never
        // another's.
        assert_eq!(effect_reports(&dir, flags), *expected, "{flags:?}");
        assert_eq!(
            effect_reports(&dir, &[flags, &["--no-cache"][..]].concat()),
            *expected,
            "{flags:?} --no-cache"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);

    // B2's reproducer, by the configuration; and the other settings that leave the build
    // unknown (follow-ups 2 and 6: a dynamic or universal output is its renderer's).
    for (settings, expected) in [
        (
            r#", "resolve": { "platform": "node", "conditions": ["development"] }"#,
            &silent,
        ),
        (r#", "resolve": { "platform": "node" }"#, &silent),
        (
            r#", "resolve": { "conditions": ["development"] }"#,
            &reported,
        ),
        (
            r#", "resolve": { "conditions": ["node", "import"] }"#,
            &silent,
        ),
        (r#", "resolve": { "platform": "browser" }"#, &reported),
    ] {
        let dir = effect_project("effect-build-config", settings, &files);
        assert_eq!(
            effect_reports(&dir, &["--no-cache"]),
            *expected,
            "{settings}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    for generate in [
        r#""dom""#,
        r#""ssr""#,
        r#""universal""#,
        r#"{ "dynamic": ["div"] }"#,
    ] {
        let config = format!(
            r#"{{ "rules": {{ "{EFFECT_RULE}": "warn" }}, "render": {{ "serverRender": false, "generate": {generate} }} }}"#
        );
        let dir = effect_project("effect-build-generate", "", &files);
        std::fs::write(dir.join("solid-check.json"), config).unwrap();
        let expected = if generate.contains("dom") {
            &reported
        } else {
            &silent
        };
        assert_eq!(
            effect_reports(&dir, &["--no-cache"]),
            *expected,
            "{generate}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// opus-pr23-r2 B1: a `tsconfig.json` `paths` alias that sends `solid-js` to a project file
/// (a compatibility module whose `createEffect` takes one function; executed in
/// `solid_equiv`) is not reported: the project's own resolver says where the specifier goes
/// (`Resolver::solid_redirects`). With and without the type layer and the persistent cache,
/// whose entries are kept apart by the answer; and the siblings: `baseUrl`, an extended
/// config, a package installed under the name. A sibling package of the workspace that does
/// not redirect is still reported.
#[test]
fn single_arg_create_effect_through_a_redirected_solid() {
    let compat = (
        "compat.js",
        "export { createRoot, createTrackedEffect as createEffect, flush } from 'solid-real';\n",
    );
    let paths = r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "baseUrl": ".", "paths": { "solid-js": ["./compat.js"], "solid-real": ["./node_modules/solid-js/dist/solid.js"] } } }"#;
    let plain = r#"{ "compilerOptions": { "allowJs": true, "checkJs": false } }"#;
    let reported = vec!["src/main.jsx:3:1".to_owned()];
    let silent = Vec::<String>::new();
    let modes: [&[&str]; 4] = [&[], &["--no-types"], &["--no-cache"], &["--eager-packages"]];

    // The review's reproducer (`p02`).
    let dir = effect_project(
        "effect-alias",
        "",
        &[("src/main.jsx", EFFECT), compat, ("tsconfig.json", paths)],
    );
    for mode in modes {
        assert_eq!(effect_reports(&dir, mode), silent, "{mode:?}");
    }
    // The alias removed: reported, also from the cache the aliased runs filled; and back.
    std::fs::write(dir.join("tsconfig.json"), plain).unwrap();
    for mode in modes {
        assert_eq!(effect_reports(&dir, mode), reported, "{mode:?}");
    }
    std::fs::write(dir.join("tsconfig.json"), paths).unwrap();
    for mode in modes {
        assert_eq!(effect_reports(&dir, mode), silent, "{mode:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);

    // Its siblings.
    for (name, files) in [
        (
            "baseUrl",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "baseUrl": "./shims" } }"#,
                ),
                ("shims/solid-js.js", compat.1),
            ],
        ),
        (
            "extends",
            vec![
                ("tsconfig.json", r#"{ "extends": "./config/base.json" }"#),
                (
                    "config/base.json",
                    r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-js": ["../compat.js"] } } }"#,
                ),
                compat,
            ],
        ),
        (
            "a referenced config",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }"#,
                ),
                (
                    "tsconfig.app.json",
                    r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-js": ["./compat.js"] } }, "include": ["src"] }"#,
                ),
                compat,
            ],
        ),
        (
            "jsconfig",
            vec![
                (
                    "jsconfig.json",
                    r#"{ "compilerOptions": { "paths": { "solid-js": ["./compat.js"] } } }"#,
                ),
                compat,
            ],
        ),
        (
            "another package installed under the name",
            vec![(
                "node_modules/solid-js/package.json",
                r#"{ "name": "solid-compat", "version": "1.0.0", "type": "module", "exports": { ".": "./dist/solid.js" } }"#,
            )],
        ),
    ] {
        let mut all = vec![("src/main.jsx", EFFECT)];
        all.extend(files);
        let dir = effect_project("effect-alias-sibling", "", &all);
        for mode in modes {
            assert_eq!(effect_reports(&dir, mode), silent, "{name} {mode:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A workspace: the package whose config redirects is silent, its sibling reported; a
    // config that only aliases the project's own sources changes nothing.
    let dir = effect_project(
        "effect-alias-workspace",
        "",
        &[
            ("apps/compat/src/main.jsx", EFFECT),
            ("apps/compat/compat.js", compat.1),
            (
                "apps/compat/tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-js": ["./compat.js"] } } }"#,
            ),
            ("apps/web/src/main.jsx", EFFECT),
            (
                "apps/web/tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "baseUrl": ".", "paths": { "@/*": ["./src/*"], "~/*": ["./src/*"] } } }"#,
            ),
        ],
    );
    for mode in modes {
        assert_eq!(
            effect_reports(&dir, mode),
            ["apps/web/src/main.jsx:3:1"],
            "{mode:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #130: the cross-module rule (`solid/no-accessor-as-prop` on an imported signal, and on one
/// the file declares) reads Solid's identity as the single-file checks do: silent where a
/// `tsconfig.json` `paths` mapping (the resolver's redirect) or `render.aliases` sends
/// `solid-js` elsewhere, for the reporting module or the one declaring the signal; reported
/// as before otherwise. With and without the type layer and the persistent cache.
#[test]
fn accessor_as_prop_through_a_redirected_solid() {
    const RULE: &str = "solid/no-accessor-as-prop";
    let state =
        "import { createSignal } from 'solid-js';\nexport const [count] = createSignal(0);\n";
    let app = "import { count } from '../../lib/state.js';\nexport const App = () => <div data-count={count} />;\n";
    let local = "import { createSignal } from 'solid-js';\nconst [n] = createSignal(0);\nexport const Local = () => <div data-n={n} />;\n";
    let wrapper = "export * from './node_modules/solid-js/dist/solid.js';\n";
    let paths = r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "paths": { "solid-js": ["./wrapper.js"] } } }"#;
    let plain = r#"{ "compilerOptions": { "allowJs": true, "checkJs": false } }"#;
    let reports = |dir: &Path, args: &[&str]| {
        let (_, out, err) = run(
            dir,
            &[
                &[
                    "--format",
                    "json",
                    "--rule",
                    "solid/no-accessor-as-prop=warn",
                ][..],
                args,
            ]
            .concat(),
        );
        assert!(!err.contains("panicked"), "{err}");
        let json: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}\n{err}"));
        let mut found = Vec::new();
        for file in json["files"].as_array().unwrap() {
            for diagnostic in file["diagnostics"].as_array().unwrap() {
                if diagnostic["rule"] == RULE {
                    found.push(file["path"].as_str().unwrap().to_owned());
                }
            }
        }
        found.sort();
        found
    };
    let modes: [&[&str]; 3] = [&[], &["--no-types"], &["--no-cache"]];
    let both = ["apps/web/App.jsx", "apps/web/Local.jsx"];
    let layout_with = |name: &str, web: &str, lib: &str, settings: &str| {
        let config = format!(r#"{{ "render": {{ "serverRender": false{settings} }} }}"#);
        layout(
            name,
            &[
                GIT,
                ("solid-check.json", &config),
                (
                    "node_modules/solid-js/package.json",
                    r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": { ".": "./dist/solid.js" } }"#,
                ),
                (
                    "node_modules/solid-js/dist/solid.js",
                    "export function createSignal() {}\n",
                ),
                ("wrapper.js", wrapper),
                ("apps/web/wrapper.js", wrapper),
                ("lib/wrapper.js", wrapper),
                ("apps/web/App.jsx", app),
                ("apps/web/Local.jsx", local),
                ("apps/web/tsconfig.json", web),
                ("lib/state.js", state),
                ("lib/tsconfig.json", lib),
            ],
        )
    };
    for (name, web, lib, settings, expected) in [
        ("plain", plain, plain, "", &both[..]),
        // An alias of the project's own sources changes nothing.
        (
            "own-alias",
            plain,
            plain,
            r#", "aliases": { "~": "./src" }"#,
            &both[..],
        ),
        ("paths-everywhere", paths, paths, "", &[][..]),
        // Only the module declaring the imported signal: the importer's report rests on it.
        ("paths-lib", plain, paths, "", &["apps/web/Local.jsx"][..]),
        ("paths-web", paths, plain, "", &[][..]),
        (
            "render-alias",
            plain,
            plain,
            r#", "aliases": { "solid-js": "./wrapper.js" }"#,
            &[][..],
        ),
    ] {
        let dir = layout_with(&format!("accessor-alias-{name}"), web, lib, settings);
        for mode in modes {
            assert_eq!(reports(&dir, mode), expected, "{name} {mode:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `--watch` follows the redirect: a `tsconfig.json` edit that adds or removes the alias
/// rechecks the files whose Solid specifiers it moves.
#[test]
fn watch_follows_a_redirected_solid() {
    let paths = r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "paths": { "solid-js": ["./compat.js"] } } }"#;
    let plain = r#"{ "compilerOptions": { "allowJs": true, "checkJs": false } }"#;
    let dir = effect_project(
        "effect-alias-watch",
        "",
        &[
            ("src/main.jsx", EFFECT),
            ("compat.js", "export function createEffect() {}\n"),
            ("tsconfig.json", plain),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    watch.started("no-single-arg-create-effect");
    std::fs::write(dir.join("tsconfig.json"), paths).unwrap();
    watch.until("src/main.jsx: no problems");
    std::fs::write(dir.join("tsconfig.json"), plain).unwrap();
    let seen = watch.until("no-single-arg-create-effect");
    assert!(
        seen.iter().any(|line| line.contains("src/main.jsx")),
        "{seen:#?}"
    );
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}
/// The importer the alias tests watch: `components-return-once` reports the guard only where
/// a prop decides it, and `props.on` is read only where `typeof FLAG` is known, so the report
/// shows `FLAG` read as a constant, and an opaque import leaves the file with no problems.
fn constant_probe(specifier: &str, name: &str) -> String {
    format!(
        "import {{ FLAG }} from \"{specifier}\";\nexport function {name}(props) {{\n  if (typeof FLAG === \"boolean\" && props.on) return null;\n  return <b>x</b>;\n}}\n"
    )
}

/// Whether `seen` reports the constant probe in `file`.
fn probe_reported(seen: &[String], file: &str) -> bool {
    seen.iter()
        .any(|line| line.contains(file) && line.contains("components-return-once"))
        || seen
            .windows(2)
            .any(|pair| pair[0].contains(file) && pair[1].contains("components-return-once"))
}

/// `--watch` follows the aliases an imported constant is read through: an edit of the
/// `package.json` `imports` (a `node` condition to a file of another value, the browser target
/// unchanged) or of the tsconfig `paths` (a fallback target) rechecks the importer, whose
/// constant becomes opaque (no problems: [`constant_probe`]), and known again once undone.
#[test]
fn watch_follows_the_aliases_of_imported_constants() {
    let imports = r##"{ "type": "module", "imports": { "#c": "./src/c.js" } }"##;
    let paths = r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "paths": { "@/*": ["./src/*"] } } }"#;
    let dir = layout(
        "watch-alias-constants",
        &[
            GIT,
            ("package.json", imports),
            ("tsconfig.json", paths),
            ("src/c.js", "export const FLAG = false;\n"),
            ("src/d.js", "export const FLAG = true;\n"),
            ("src/a.jsx", &constant_probe("#c", "A")),
            ("src/e.jsx", &constant_probe("@/c.js", "E")),
            ("src/z.js", UNASSIGNED),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    let seen = watch.started("no-unassigned-vars");
    assert!(
        probe_reported(&seen, "src/a.jsx") && probe_reported(&seen, "src/e.jsx"),
        "{seen:#?}"
    );
    watch.after(
        || {
            std::fs::write(
                dir.join("package.json"),
                r##"{ "type": "module", "imports": { "#c": { "node": "./src/d.js", "default": "./src/c.js" } } }"##,
            )
            .unwrap()
        },
        "src/a.jsx: no problems",
    );
    let seen = watch.after(
        || std::fs::write(dir.join("package.json"), imports).unwrap(),
        "components-return-once",
    );
    assert!(probe_reported(&seen, "src/a.jsx"), "{seen:#?}");
    watch.after(
        || {
            std::fs::write(
                dir.join("tsconfig.json"),
                paths.replace(r#"["./src/*"]"#, r#"["./gen/*", "./src/*"]"#),
            )
            .unwrap()
        },
        "src/e.jsx: no problems",
    );
    let seen = watch.after(
        || std::fs::write(dir.join("tsconfig.json"), paths).unwrap(),
        "components-return-once",
    );
    assert!(probe_reported(&seen, "src/e.jsx"), "{seen:#?}");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}
/// `--watch` after an edit of an `imports` condition target the graph did not pick (#125
/// review B1): `#c` names `b.js` for the browser, `n.js` elsewhere, and the import is a
/// constant only while both agree. `n.js` turned `true` makes it opaque (no problems, as a
/// fresh run has); back to `false`, the constant is known again ([`constant_probe`]).
#[test]
fn watch_follows_a_condition_target_the_graph_did_not_pick() {
    let dir = layout(
        "watch-alias-conditions",
        &[
            GIT,
            (
                "package.json",
                r##"{"type":"module","imports":{"#c":{"browser":"./src/b.js","default":"./src/n.js"}}}"##,
            ),
            ("src/b.js", "export const FLAG = false;\n"),
            ("src/n.js", "export const FLAG = false;\n"),
            ("src/App.jsx", &constant_probe("#c", "App")),
            ("src/z.js", UNASSIGNED),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    let seen = watch.started("no-unassigned-vars");
    assert!(probe_reported(&seen, "src/App.jsx"), "{seen:#?}");
    watch.after(
        || std::fs::write(dir.join("src/n.js"), "export const FLAG = true;\n").unwrap(),
        "src/App.jsx: no problems",
    );
    let seen = watch.after(
        || std::fs::write(dir.join("src/n.js"), "export const FLAG = false;\n").unwrap(),
        "components-return-once",
    );
    assert!(probe_reported(&seen, "src/App.jsx"), "{seen:#?}");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// `--watch` after a file is created or removed beside the one a constant is read through
/// (#115's one-file rule): `c.js` or `c.mjs` beside `c.ts` makes `./c` and `#c` (`./src/c`)
/// opaque, as a fresh run does (Vite takes the `.mjs` and `.js` first: no problems, see
/// [`constant_probe`]); removed, they are constant again. `c.mjs` is no file the project holds.
#[test]
fn watch_follows_a_sibling_of_a_constant_s_module() {
    let dir = layout(
        "watch-alias-siblings",
        &[
            GIT,
            (
                "package.json",
                r##"{ "type": "module", "imports": { "#c": "./src/c" } }"##,
            ),
            ("src/c.ts", "export const FLAG = false;\n"),
            ("src/a.jsx", &constant_probe("./c", "A")),
            ("src/e.jsx", &constant_probe("#c", "E")),
            ("src/z.js", UNASSIGNED),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    let seen = watch.started("no-unassigned-vars");
    assert!(
        probe_reported(&seen, "src/a.jsx") && probe_reported(&seen, "src/e.jsx"),
        "{seen:#?}"
    );
    for sibling in ["src/c.js", "src/c.mjs"] {
        let mut seen = watch.after(
            || std::fs::write(dir.join(sibling), "export const FLAG = true;\n").unwrap(),
            "no problems",
        );
        while !(seen
            .iter()
            .any(|line| line.contains("src/a.jsx: no problems"))
            && seen
                .iter()
                .any(|line| line.contains("src/e.jsx: no problems")))
        {
            seen.extend(watch.until("no problems"));
        }
        std::fs::remove_file(dir.join(sibling)).unwrap();
        let mut seen = watch.until("components-return-once");
        while !(probe_reported(&seen, "src/a.jsx") && probe_reported(&seen, "src/e.jsx")) {
            seen.extend(watch.until("components-return-once"));
        }
    }
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}
/// The build fact in `--watch` (opus-pr139 B2, `pd`): an edit that moves which build loads
/// another file (`main.js` stops using `h.js`'s import, so no build is proven to load `h.js`)
/// prints that file again, though its text and its own edges did not change.
#[test]
fn watch_republishes_a_file_whose_build_moved() {
    let used = "// @ts-nocheck\nimport { h } from './h.js';\nh();\n";
    let dir = layout(
        "watch-build-fact",
        &[
            GIT,
            (
                "package.json",
                r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
            ),
            ("vite.config.js", "export default {};\n"),
            (
                "index.html",
                r#"<script type="module" src="/src/main.js"></script>"#,
            ),
            ("src/main.js", used),
            (
                "src/h.js",
                "// @ts-nocheck\nimport { createEffect } from 'solid-js';\nexport function h() {}\ncreateEffect(() => 0);\n",
            ),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    let seen = watch.started(EFFECT_RULE);
    assert!(
        seen.iter()
            .any(|line| line.contains("h.js") && line.contains(EFFECT_RULE)),
        "{seen:#?}"
    );
    std::fs::write(
        dir.join("src/main.js"),
        "// @ts-nocheck\nimport { h } from './h.js';\nvoid 0;\n",
    )
    .unwrap();
    watch.until("h.js: no problems");
    std::fs::write(dir.join("src/main.js"), used).unwrap();
    let seen = watch.until(EFFECT_RULE);
    assert!(seen.last().unwrap().contains("h.js"), "{seen:#?}");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The build fact's app roots through the command line's resolver (opus-pr139-fix C2): a script
/// that may run Vite elsewhere (`cd`, a runner option that moves it, a runner word, another
/// root) proves nothing of the package's own `index.html`; one that runs it here does. And a
/// command-line `--ssr` replaces the config's `build.ssr` (`r-ssr`).
#[test]
fn vite_s_root_from_the_scripts() {
    let legacy = "// @ts-nocheck\nimport { createEffect } from 'solid-js';\nexport const legacy = 1;\ncreateEffect(() => 0);\n";
    for (dev, reported) in [
        ("vite", true),
        ("vite --port 3000", true),
        ("cd web && vite", false),
        ("pnpm --dir web exec vite", false),
        ("npm --prefix web exec vite", false),
        ("yarn --cwd web vite", false),
        ("pnpm --filter web exec vite", false),
        ("pnpm -C web vite", false),
        ("yarn workspace web vite", false),
        ("vite web", false),
        ("concurrently \"vite --root web\"", false),
    ] {
        let manifest = serde_json::json!({
            "type": "module",
            "scripts": { "dev": dev, "build": format!("{dev} build").replace("vite --port 3000 build", "vite build") },
        })
        .to_string();
        let dir = layout(
            "vite-root",
            &[
                GIT,
                ("package.json", manifest.as_str()),
                ("vite.config.js", "export default {};\n"),
                (
                    "index.html",
                    r#"<script type="module" src="/src/legacy.js"></script>"#,
                ),
                ("src/legacy.js", legacy),
                ("web/vite.config.js", "export default {};\n"),
                (
                    "web/index.html",
                    r#"<script type="module" src="/src/main.js"></script>"#,
                ),
                ("web/src/main.js", "console.log('web');\n"),
            ],
        );
        let (_, out, _) = run(&dir, &["--no-types", "--no-cache"]);
        assert_eq!(
            out.contains("legacy.js") && out.contains(EFFECT_RULE),
            reported,
            "{dev}: {out}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    // `r-ssr`: the config's server entry renders and imports module-scope state; the only
    // build is `vite build --ssr src/other.js`.
    let state = "// @ts-nocheck\nimport { createSignal } from 'solid-js';\nconst [name, setName] = createSignal('');\nfunction Greeting(props) { setName(props.who); return <p>{name()}</p>; }\nexport function App(props) { return <Greeting who={props.who} />; }\n";
    let server = "// @ts-nocheck\nimport { renderToString } from '@solidjs/web';\nimport { App } from './state.jsx';\nexport function render(url) { return renderToString(() => <App who={url} />); }\n";
    for (build, reported) in [
        ("vite build", true),
        ("vite build --ssr src/other.js", false),
    ] {
        let manifest =
            serde_json::json!({ "type": "module", "scripts": { "build": build } }).to_string();
        let dir = layout(
            "vite-ssr-flag",
            &[
                GIT,
                ("package.json", manifest.as_str()),
                (
                    "vite.config.js",
                    "export default { build: { ssr: 'src/entry-server.jsx' } };\n",
                ),
                ("src/entry-server.jsx", server),
                ("src/state.jsx", state),
                ("src/other.js", "export const other = 1;\n"),
            ],
        );
        let (_, out, _) = run(&dir, &["--no-types", "--no-cache"]);
        assert_eq!(
            out.contains("no-module-scope-reactive-primitive"),
            reported,
            "{build}: {out}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// The build fact in `--watch` (opus-pr139-fix C3, `r-watch`): an `index.html` edited on disk,
/// and a public file created that shadows the page's script, are printed again.
#[test]
fn watch_follows_the_page_and_the_public_directory() {
    let probe =
        "// @ts-nocheck\nimport { createEffect } from 'solid-js';\ncreateEffect(() => 0);\n";
    let dir = layout(
        "watch-page",
        &[
            GIT,
            (
                "package.json",
                r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
            ),
            ("vite.config.js", "export default {};\n"),
            (
                "index.html",
                r#"<script type="module" src="/src/main.js"></script>"#,
            ),
            ("src/main.js", probe),
            ("src/other.js", probe),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    let seen = watch.started(EFFECT_RULE);
    assert!(
        seen.iter()
            .any(|line| line.contains("main.js") && line.contains(EFFECT_RULE)),
        "{seen:#?}"
    );
    std::fs::write(
        dir.join("index.html"),
        r#"<script type="module" src="/src/other.js"></script>"#,
    )
    .unwrap();
    // Both files are printed again, in either order: `main.js` without its report, `other.js`
    // with one.
    let seen = watch.until("other.js");
    if !seen
        .iter()
        .any(|line| line.contains("main.js: no problems"))
    {
        watch.until("main.js: no problems");
    }
    std::fs::create_dir_all(dir.join("public/src")).unwrap();
    std::fs::write(dir.join("public/src/other.js"), "console.log(1);\n").unwrap();
    watch.until("other.js: no problems");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

// no-single-arg-create-effect:end
// removed-api:begin
/// A project with Solid 2.0.4's package shape (`solid-js` exports `.` and `./internal`, no
/// 1.x subpath; `@solidjs/web` re-exports `mergeProps`), a `jsconfig.json` that checks no
/// JavaScript, and `solid-check.json`'s `render` section `render`.
fn removed_project(name: &str, render: &str, files: &[(&str, &str)]) -> PathBuf {
    let solid = r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": { ".": { "browser": "./dist/solid.js", "default": "./dist/server.js" }, "./internal": "./dist/internal.js", "./package.json": "./package.json" } }"#;
    let web = r#"{ "name": "@solidjs/web", "version": "2.0.4", "type": "module", "exports": { ".": "./dist/web.js" } }"#;
    let entry = "export function createSignal() {}\nexport function isEqual(a, b) { return a === b; }\nexport function merge() {}\n";
    let config = format!(r#"{{ "render": {render} }}"#);
    let mut all: Vec<(&str, &str)> = vec![
        GIT,
        (
            "jsconfig.json",
            r#"{ "compilerOptions": { "checkJs": false } }"#,
        ),
        ("solid-check.json", &config),
        ("node_modules/solid-js/package.json", solid),
        ("node_modules/solid-js/dist/solid.js", entry),
        ("node_modules/solid-js/dist/server.js", entry),
        (
            "node_modules/solid-js/dist/internal.js",
            "export const $DEVCOMP = 1;\n",
        ),
        ("node_modules/@solidjs/web/package.json", web),
        (
            "node_modules/@solidjs/web/dist/web.js",
            "export function render() {}\nexport function mergeProps() {}\n",
        ),
    ];
    all.extend_from_slice(files);
    layout(name, &all)
}

/// `solid/removed-api`'s reports (`file:line:column`, with a fix or not).
fn removed_reports(dir: &Path, args: &[&str]) -> Vec<(String, bool)> {
    let (_, out, err) = run(
        dir,
        &[
            &[
                "--no-cache",
                "--format",
                "json",
                "--rule",
                "solid/removed-api=error",
            ][..],
            args,
        ]
        .concat(),
    );
    assert!(!err.contains("panicked"), "{err}");
    let json: serde_json::Value =
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}\n{err}"));
    let mut found = Vec::new();
    for file in json["files"].as_array().unwrap() {
        for diagnostic in file["diagnostics"].as_array().unwrap() {
            if diagnostic["rule"] != "solid/removed-api" {
                continue;
            }
            found.push((
                format!(
                    "{}:{}:{}",
                    file["path"].as_str().unwrap(),
                    diagnostic["line"],
                    diagnostic["column"]
                ),
                !diagnostic["suggestions"].as_array().unwrap().is_empty(),
            ));
        }
    }
    found.sort();
    found
}

/// Both parts end to end: the 1.x imports the packages do not export (the fix only where
/// `isEqual` links), a 1.x subpath once at its module, and the removed attribute forms where the
/// configured web compile refuses them; silent in TypeScript (it reports each: TS2305, TS2307,
/// TS2322) without a type layer, for universal output and an unknown one, and without the
/// packages for the imports.
#[test]
fn removed_api_end_to_end() {
    let files = [
        (
            "src/main.jsx",
            "import { createResource, equalFn, createSignal } from 'solid-js';\nimport { mergeProps } from '@solidjs/web';\nimport { render, createDynamic } from 'solid-js/web';\nexport const App = () => <div classList={{ a: true }} on:click={() => 1}>{String([createResource, equalFn, createSignal, mergeProps, render, createDynamic])}</div>;\n",
        ),
        (
            "src/typed.tsx",
            "import { createResource } from 'solid-js';\nexport const App = () => <div classList={{ a: true }} />;\n",
        ),
        (
            "src/view.jsx",
            "export const V = () => <view classList={{ a: 1 }}><circle on:click={() => 1} /></view>;\n",
        ),
    ];
    let imports = vec![
        ("src/main.jsx:1:10".to_owned(), false),
        ("src/main.jsx:1:26".to_owned(), true),
        ("src/main.jsx:3:39".to_owned(), false),
    ];
    let jsx = vec![
        ("src/main.jsx:4:31".to_owned(), false),
        ("src/main.jsx:4:55".to_owned(), false),
        ("src/view.jsx:1:30".to_owned(), false),
        ("src/view.jsx:1:59".to_owned(), false),
    ];
    let all = |jsx: &[(String, bool)]| {
        let mut all = [imports.clone(), jsx.to_vec()].concat();
        all.sort();
        all
    };
    for (render, expected) in [
        (r#"{ "generate": "dom" }"#, all(&jsx)),
        (r#"{ "generate": "ssr", "hydratable": true }"#, all(&jsx)),
        (r#"{ "generate": "universal" }"#, all(&[])),
        (r#"{ "dev": false }"#, all(&[])),
    ] {
        let dir = removed_project("removed-modes", render, &files);
        assert_eq!(removed_reports(&dir, &["--no-types"]), expected, "{render}");
        // Without the packages, the imports are not proven to fail.
        let without: Vec<_> = expected
            .iter()
            .filter(|(at, _)| !imports.iter().any(|(import, _)| import == at))
            .cloned()
            .collect();
        assert_eq!(
            removed_reports(&dir, &["--no-types", "--no-packages"]),
            without,
            "{render}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Review 3 F1: a React package's module (its manifest names React's runtime and none of
/// Solid's) with JSX is React's to compile, so the rules that read its JSX are silent; the
/// rules that read only Solid's API still run: an import of a removed name fails to link
/// whoever compiles the JSX (`scratchpad/dev1-react`: esbuild with React's automatic runtime
/// fails "No matching export … for import createResource"), and a signal never read is dead.
#[test]
fn a_react_package_keeps_the_rules_outside_its_jsx() {
    let files = [
        (
            "package.json",
            r#"{ "name": "site", "dependencies": { "react": "19.0.0", "react-dom": "19.0.0" } }"#,
        ),
        (
            "src/App.jsx",
            "import { createResource, createSignal } from 'solid-js';\nconst data = createResource(() => 1);\nconst [count, setCount] = createSignal(0);\nsetCount(1);\nexport const App = ({ label }) => <div classList={{ a: true }} aria-hidden={false}>{String(data)}{label}</div>;\n",
        ),
    ];
    let dir = removed_project(
        "react-f1",
        r#"{ "generate": "dom", "hydratable": false }"#,
        &files,
    );
    let (_, out, err) = run(
        &dir,
        &[
            "--no-cache",
            "--no-types",
            "--format",
            "json",
            "--rule",
            "solid/removed-api=error",
            "--rule",
            "solid/no-unused-signal=error",
            "--rule",
            "solid/no-destructure=error",
            "--rule",
            "solid/no-boolean-enumerated-attribute=error",
        ],
    );
    assert!(!err.contains("panicked"), "{err}");
    let json: serde_json::Value =
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}\n{err}"));
    let mut found: Vec<String> = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|file| {
            file["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .map(|diagnostic| {
                    format!(
                        "{}:{}:{} {}",
                        file["path"].as_str().unwrap(),
                        diagnostic["line"],
                        diagnostic["column"],
                        diagnostic["rule"].as_str().unwrap()
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();
    found.sort();
    // Base floor (review 6): a manifest naming React silences none of base's reports (the
    // `classList` form, the destructured props); only the ARIA boolean, a report base never
    // made, is withheld where another runtime may compile the JSX.
    assert_eq!(
        found,
        [
            "src/App.jsx:1:10 solid/removed-api",
            "src/App.jsx:3:8 solid/no-unused-signal",
            "src/App.jsx:5:21 solid/no-destructure",
            "src/App.jsx:5:40 solid/removed-api",
        ],
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review 3 F1: in a Solid package whose Vite config attests Solid's plugin (no
/// `requireImportSource`), a `@jsxImportSource react` pragma changes nothing: the plugin
/// compiles every `.jsx` module, and both Solid compilers ignore the pragma
/// (`@solidjs/compiler` 2.0.3 and `@solidjs/babel-plugin` 2.0.3 print `aria-expanded` from
/// Solid's rules, `p/r3/pragma2`). Unattested (`solid-check.json` alone), it stays silent.
#[test]
fn a_foreign_pragma_under_an_attested_solid_compile() {
    const PRAGMA: &str = "// @ts-nocheck\n/** @jsxImportSource react */\nimport { render } from '@solidjs/web';\nconst App = () => <button aria-expanded={false}>Open</button>;\nrender(() => <App />, document.getElementById('root'));\n";
    const PAGE: &str = "<!doctype html><body><div id=\"root\"></div></body>\n";
    let rows = |dir: &Path| {
        let (_, out, err) = run(dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        attested_reports(&out)
            .into_iter()
            .filter(|(file, _, rule)| {
                file == "src/App.jsx" && rule == "solid/no-boolean-enumerated-attribute"
            })
            .count()
    };
    let dir = attested_project(
        "r3-pragma-attested",
        Some("solid()"),
        &[("src/App.jsx", PRAGMA), ("index.html", PAGE)],
    );
    assert_eq!(rows(&dir), 1);
    std::fs::remove_dir_all(dir).unwrap();
    let dir = attested_project(
        "r3-pragma-include",
        Some("solid({ include: ['src/**'] })"),
        &[("src/App.jsx", PRAGMA), ("index.html", PAGE)],
    );
    assert_eq!(rows(&dir), 0);
    std::fs::remove_dir_all(dir).unwrap();
}
// removed-api:end

/// Review 4 B4 (`p4/golden-novite`): the golden `latest-loading-born-row-5073.spec.tsx` as
/// written, in a Solid project with no attested compile. Its JSDoc block reads
/// `@jsxImportSource @solidjs/web` then `@vitest-environment jsdom`: the next JSX transform
/// reads the first word after the pragma (Babel, TypeScript), Solid's runtime, so the module's
/// JSX is Solid's under every compile and `<Page wrap={wrap} />` passes a constant per render:
/// `solid/components-return-once` silent, as with the one-line pragma (`p4/golden-1line`).
#[test]
fn a_pragma_followed_by_another_tag_names_solid_s_runtime() {
    let golden = include_str!(
        "../../../conformance/solid/packages/web/test/latest-loading-born-row-5073.spec.tsx"
    );
    let (_, body) = golden.split_once("*/\n").unwrap();
    let one_line = format!("/** @jsxImportSource @solidjs/web */\n{body}");
    for (name, text) in [
        ("golden-novite", golden),
        ("golden-1line", one_line.as_str()),
    ] {
        let dir = layout(
            &format!("r4-{name}"),
            &[
                GIT,
                (
                    "package.json",
                    r#"{"name":"x","type":"module","dependencies":{"solid-js":"2.0.4","@solidjs/web":"2.0.4"}}"#,
                ),
                ("latest-loading-born-row-5073.spec.tsx", text),
            ],
        );
        let (_, out, err) = run(&dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        assert!(
            !out.contains("solid/components-return-once"),
            "{name}: {out}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// #134: a component imported from a module the walk skips (a hidden directory, as a
/// Storybook's `.storybook/ui`) is loaded on demand, summaries only, so `solid/prefer-for`
/// offers its `<For>` fix inside its children when that module proves it inserts them in
/// place; nothing is reported in the skipped module itself, and a component that only prints
/// its children gets no fix. Every other result is the same as without the load.
#[test]
fn a_component_from_a_skipped_directory_is_proven_on_demand() {
    let app = "import { Container, Peek } from \"../.storybook/ui/index.js\";\nexport const App = (props: { list: string[] }) => (\n  <main>\n    <Container>{Array.from(props.list).map((item) => <b>-</b>)}</Container>\n    <Peek>{Array.from(props.list).map((item) => <i>-</i>)}</Peek>\n  </main>\n);\n";
    let dir = layout(
        "in-place-hidden",
        &[
            (
                ".storybook/ui/index.ts",
                "export * from \"./primitives.js\";\n",
            ),
            (
                ".storybook/ui/primitives.tsx",
                "import type { JSX } from \"solid-js\";\nexport const Container = (props: { children: JSX.Element }) => <div class=\"c\">{props.children}</div>;\nexport const Peek = (props: { children: unknown }) => <div title={String(props.children)} />;\nexport const Unused = (props: { items: number[] }) => <ul>{props.items.map((x) => <li>{x}</li>)}</ul>;\n",
            ),
            ("src/app.tsx", app),
            // A list read from props may be another on the server: without this, the fix is
            // withheld under hydration (#232); so is one whose rows show an item not proven a
            // primitive (the rows here show none).
            (
                "solid-check.json",
                "{ \"render\": { \"hydratable\": false } }\n",
            ),
        ],
    );
    for cache in [&["--no-cache"][..], &[]] {
        let mut args = vec![
            "--format",
            "json",
            "--no-types",
            "--rule",
            "solid/prefer-for=warn",
        ];
        args.extend_from_slice(cache);
        let (_, out, err) = run(&dir, &args);
        let json: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}{err}"));
        let files = json["files"].as_array().unwrap();
        assert_eq!(files.len(), 1, "{out}");
        assert_eq!(files[0]["path"], "src/app.tsx", "{out}");
        let fixes: Vec<(u64, bool)> = files[0]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|diagnostic| diagnostic["rule"] == "solid/prefer-for")
            .map(|diagnostic| {
                (
                    diagnostic["line"].as_u64().unwrap(),
                    diagnostic["suggestions"]
                        .as_array()
                        .is_some_and(|fixes| !fixes.is_empty()),
                )
            })
            .collect();
        assert_eq!(fixes, [(4, true), (5, false)], "{cache:?} {out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Deep nesting never aborts the binary (#54): a module nested 4k (and 16k) levels deep (nested
/// functions, IIFEs, elements, arrays, Show callbacks) is checked to the end, alone (on the
/// process's main thread) and beside another file (on `parallel_map`'s workers): the run reports
/// its files instead of dying by a signal. Before, nested functions aborted at about 3.6k levels
/// (oxc's parser on the 8 MB main thread).
#[test]
fn deep_nesting_never_aborts() {
    let shapes: [(&str, [&str; 5]); 5] = [
        (
            "functions",
            [
                "export function C() { return ",
                "function () { return ",
                "1",
                " }",
                " }",
            ],
        ),
        (
            "iifes",
            ["export function C() { return ", "(() => ", "1", ")()", " }"],
        ),
        (
            "elements",
            ["export const x = ", "<div>", "a", "</div>", ";"],
        ),
        ("arrays", ["export const x = ", "[", "1", "]", ";"]),
        (
            "show-callbacks",
            [
                "import { Show } from 'solid-js'; export const x = ",
                "<Show when={a}>{() => ",
                "1",
                "}</Show>",
                ";",
            ],
        ),
    ];
    for (name, [prefix, open, middle, close, suffix]) in shapes {
        // 16k levels only where the debug build stays quick (oxc's semantic analysis is quadratic
        // in nested callbacks); crash parity runs every shape at 16k in release.
        let depths: &[usize] = if matches!(name, "functions" | "elements") {
            &[4_000, 16_000]
        } else {
            &[4_000]
        };
        for &depth in depths {
            let source = format!(
                "{prefix}{}{middle}{}{suffix}\n",
                open.repeat(depth),
                close.repeat(depth)
            );
            for beside in [false, true] {
                let dir = std::env::temp_dir().join(format!(
                    "solid-check-cli-{}-deep-{name}-{depth}-{beside}",
                    std::process::id()
                ));
                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(dir.join("src")).unwrap();
                std::fs::write(dir.join("src/deep.tsx"), &source).unwrap();
                let files = if beside {
                    std::fs::write(dir.join("src/other.ts"), "export const y = 1;\n").unwrap();
                    2
                } else {
                    1
                };
                let output = Command::new(env!("CARGO_BIN_EXE_solid-check"))
                    .arg(&dir)
                    .args(["--no-types", "--no-cache"])
                    .env("SOLID_PROJECT_THREADS", if beside { "2" } else { "1" })
                    .output()
                    .unwrap();
                let out = String::from_utf8_lossy(&output.stdout);
                assert!(
                    matches!(output.status.code(), Some(0 | 1)),
                    "{name} at {depth} ({files} files): {}\n{out}\n{}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr)
                );
                assert!(out.contains(&format!(" of {files} files")), "{out}");
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
}

/// #150's review (B4): a universal app states its output mode in its Vite config, not in
/// `solid-check.json`. `generate` unset there: the root's Vite config passing Solid's plugin
/// `solid: { generate: "universal" }` silences the DOM advice and fixes on its elements (a
/// custom renderer receives the props as written), `<div>` included; with `generate: "dom"`
/// (or none), `<div>` is reported and `<mesh>` (no HTML, SVG or MathML element) is not.
#[test]
fn a_vite_config_s_universal_output() {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-uni", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("solid-check.json"),
        r#"{ "extends": "solid/v2-strict", "rules": { "solid/event-handlers": "warn", "solid/no-accessor-as-prop": "warn" } }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("src/scene.jsx"),
        "// @ts-nocheck\nimport { createSignal } from 'solid-js';\nexport function Scene() {\n  const [count, setCount] = createSignal(0);\n  const h = () => setCount(count() + 1);\n  return <group><mesh onDoubleClick={h} onclick={() => setCount(1)} title={count} /><div onclick={h} data-n={count} /></group>;\n}\n",
    )
    .unwrap();
    let config = |generate: &str| {
        std::fs::write(
            dir.join("vite.config.ts"),
            format!(
                "import {{ defineConfig }} from 'vite';\nimport solid from 'vite-plugin-solid';\nexport default defineConfig({{ plugins: [solid({{ solid: {{ generate: '{generate}', moduleName: './renderer' }} }})] }});\n"
            ),
        )
        .unwrap();
    };
    let reported = |dir: &Path| {
        let (_, out, err) = run(dir, &["--format", "json", "--no-cache"]);
        let value: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}{err}"));
        let mut found: Vec<(String, u64)> = value["files"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|file| file["diagnostics"].as_array().unwrap().clone())
            .filter(|diagnostic| {
                matches!(
                    diagnostic["rule"].as_str(),
                    Some("solid/event-handlers" | "solid/no-accessor-as-prop")
                )
            })
            .map(|diagnostic| {
                (
                    diagnostic["rule"].as_str().unwrap().to_owned(),
                    diagnostic["column"].as_u64().unwrap(),
                )
            })
            .collect();
        found.sort();
        found
    };
    config("universal");
    assert_eq!(reported(&dir), Vec::<(String, u64)>::new());
    config("dom");
    let dom = reported(&dir);
    // `<div>`'s two (`onclick={h}` at column 90, `count` at 110); nothing on `<mesh>`.
    assert_eq!(
        dom,
        [
            ("solid/event-handlers".to_owned(), 90),
            ("solid/no-accessor-as-prop".to_owned(), 110)
        ]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// H1, the rules a host render option keeps silent until something attests it: each line of
/// `app` (a component in `src/App.jsx`), of `fns` (server functions in `src/fns.js`) and of
/// `class` (`src/Class.jsx`), and the rule it is reported by once the option holds.
const ATTESTED_APP: &str = "// @ts-nocheck
export function A() { return <div classList={{ a: true }} />; }
export function B() { return <div className=\"x\" />; }
export function C() { return <div style=\"color: red\" />; }
export function D() { return <div draggable />; }
export function E(props) { return <button on:click={props.f}>x</button>; }
export function G() { return <mesh onclick={() => 1} />; }
";
const ATTESTED_FNS: &str = "// @ts-nocheck
export async function save() { 'use server'; return document.title; }
export const total = () => { 'use server'; return 1; };
export function outer() { const secret = 1; return async () => { 'use server'; return secret; }; }
";
/// Three outcomes of a class string: reported only where nothing hydrates
/// (`solid/prefer-structured-class`).
const ATTESTED_CLASS: &str = "// @ts-nocheck
import { createSignal } from 'solid-js';
const [kind, setKind] = createSignal('a');
export function F() { return <div class={`base ${kind() === 'a' ? 'x' : kind() === 'b' ? 'y' : 'z'}`} onClick={() => setKind('b')} />; }
";

/// The `(file, line, rule)` of every report of these rules in `out`.
fn attested_reports(out: &str) -> Vec<(String, usize, String)> {
    const RULES: [&str; 9] = [
        "solid/prefer-structured-class",
        "solid/event-handlers",
        "solid/no-invalid-server-capture",
        "solid/removed-api",
        "solid/no-react-specific-props",
        "solid/style-prop",
        "solid/no-boolean-enumerated-attribute",
        "solid/no-browser-globals-in-server-function",
        "solid/require-async-server-function",
    ];
    let mut found: Vec<(String, usize, String)> = out
        .lines()
        .filter_map(|line| {
            let rule = RULES.iter().find(|rule| line.ends_with(*rule))?;
            let mut location = line.split_whitespace().next()?.split(':');
            let file = location.next()?.to_owned();
            let line = location.next()?.parse().ok()?;
            Some((file, line, (*rule).to_owned()))
        })
        .collect();
    found.sort();
    found
}

/// A Vite app with Solid's plugin configured by `plugin` (`None`: no Vite config), and `extra`
/// files beside it.
fn attested_project(name: &str, plugin: Option<&str>, extra: &[(&str, &str)]) -> PathBuf {
    let config = plugin.map(|plugin| {
        format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({{ plugins: [{plugin}] }});\n"
        )
    });
    let mut files: Vec<(&str, &str)> = vec![
        GIT,
        (
            "package.json",
            r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
        ),
        ("src/App.jsx", ATTESTED_APP),
        ("src/fns.js", ATTESTED_FNS),
        ("src/Class.jsx", ATTESTED_CLASS),
        // The plugin Node resolves, at the version read.
        (
            "node_modules/@solidjs/vite-plugin/package.json",
            r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
        ),
    ];
    if let Some(config) = &config {
        files.push(("vite.config.js", config));
    }
    files.extend_from_slice(extra);
    layout(name, &files)
}

/// A rule's options changed in `solid-check.json` (`solid/self-closing-comp`'s `html`): the
/// checks differ, so the watch checks the files again (its reload's comparison covers every
/// rule's options).
#[test]
fn watch_follows_a_rule_s_options() {
    let config = |html: &str| {
        format!(
            r#"{{ "rules": {{ "solid/self-closing-comp": ["warn", {{ "html": "{html}" }}] }} }}"#
        )
    };
    let all = config("all");
    let dir = layout(
        "rule-options-watch",
        &[
            GIT,
            ("solid-check.json", all.as_str()),
            ("src/App.jsx", "export const A = () => <div></div>;\n"),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    watch.started("solid/self-closing-comp");
    std::fs::write(dir.join("solid-check.json"), config("none")).unwrap();
    let seen = watch.until("App.jsx: no problems");
    assert!(
        !seen
            .iter()
            .any(|line| line.contains("solid/self-closing-comp")),
        "{seen:#?}"
    );
    std::fs::write(dir.join("solid-check.json"), config("all")).unwrap();
    watch.until("solid/self-closing-comp");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The root's program scan in `--watch` (review-a, twin `css-watch`): a page written, a
/// module created or one whose scan moved reads the root again, and every file is checked
/// under the new facts; an edit that moves nothing reloads nothing.
#[test]
fn watch_reads_the_program_scan_again() {
    const RULE: &str = "solid/no-boolean-enumerated-attribute";
    const FIELD: &str = "// @ts-nocheck\nimport { render } from '@solidjs/web';\nconst Field = () => <input spellcheck={false} />;\nrender(() => <Field />, document.getElementById('root'));\n";
    const PAGE: &str = "<!doctype html><body><div id=\"root\"></div></body>\n";
    let dir = attested_project(
        "program-scan-watch",
        Some("solid()"),
        &[("src/Field.jsx", FIELD), ("index.html", PAGE)],
    );
    let watch = Watch::start(&dir, &[]);
    watch.started(RULE);
    // The page marks the body: what the field's spellcheck would read is the body's.
    std::fs::write(
        dir.join("index.html"),
        "<!doctype html><body spellcheck=\"false\"><div id=\"root\"></div></body>\n",
    )
    .unwrap();
    watch.until("Field.jsx: no problems");
    std::fs::write(dir.join("index.html"), PAGE).unwrap();
    watch.until(RULE);
    // A module created that writes the mark, then edited not to.
    std::fs::write(
        dir.join("src/mark.js"),
        "export const mark = (el) => { el.spellcheck = false; };\n",
    )
    .unwrap();
    watch.until("Field.jsx: no problems");
    std::fs::write(dir.join("src/mark.js"), "export const mark = (el) => el;\n").unwrap();
    watch.until(RULE);
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Review lane-a (c): the root's program scan in `--watch` when a relative import comes to land
/// inside the root (`installs::program_moved`, `flags::OUTSIDE`). An import landing outside
/// leaves the builds unknown (silent under hydration); the module edited to import a file under the
/// root, or the missing file the import names created (not a source module: a JSON file),
/// makes it known again (reported); the file removed, unknown again.
#[test]
fn watch_reads_the_program_scan_again_when_an_import_lands_inside() {
    const APP: &str = "// @ts-nocheck\nexport const App = () => <p autocorrect={false} />;\n";
    const RULE: &str = "solid/no-boolean-enumerated-attribute";
    let dir = attested_project(
        "program-scan-import-lands",
        Some("solid({ ssr: true })"),
        &[
            ("src/App.jsx", APP),
            ("src/x.js", "export const x = 1;\n"),
            (
                "src/util.js",
                "import { x } from '../../far/x.js';\nexport const y = x;\n",
            ),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    let first = watch.read_until("solid-check: watching", |line| {
        line.starts_with("solid-check: watching ")
    });
    assert!(!first.iter().any(|line| line.contains(RULE)), "{first:#?}");
    // Edited to land inside: the scan's flags are the same, the landing is not.
    std::fs::write(
        dir.join("src/util.js"),
        "import { x } from './x.js';\nexport const y = x;\n",
    )
    .unwrap();
    watch.until(RULE);
    // Out again, to a file not there yet: unknown.
    std::fs::write(
        dir.join("src/util.js"),
        "import data from './data.json';\nexport const y = data;\n",
    )
    .unwrap();
    watch.until("App.jsx: no problems");
    // The file it names created: it lands inside.
    std::fs::write(dir.join("src/data.json"), "{}\n").unwrap();
    watch.until(RULE);
    // Removed: outside again.
    std::fs::remove_file(dir.join("src/data.json")).unwrap();
    watch.until("App.jsx: no problems");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// H1, the watch's cost: a directory created (a build's `dist/`) or a manifest written that
/// moves nothing checks nothing again; only what is edited is.
#[test]
fn watch_rechecks_nothing_a_reload_leaves_as_it_was() {
    let dir = attested_project("h1-watch-cost", Some("solid()"), &[]);
    let watch = Watch::start(&dir, &["--timings"]);
    watch.started("solid/style-prop");
    std::fs::create_dir_all(dir.join("dist/assets")).unwrap();
    std::fs::write(dir.join("dist/assets/a.txt"), "x\n").unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{ "type": "module", "private": true, "scripts": { "dev": "vite" } }"#,
    )
    .unwrap();
    let mut seen = watch.until_timing("package.json");
    std::fs::write(
        dir.join("src/fns.js"),
        format!("{ATTESTED_FNS}export const more = 1;\n"),
    )
    .unwrap();
    // Every batch until the edit's: no reload (`solid-check.json`), nothing but the edited
    // file checked.
    seen.extend(watch.until_timing("src/fns.js"));
    let timings: Vec<_> = seen
        .iter()
        .filter(|line| line.starts_with("timings:"))
        .collect();
    assert!(timings.last().unwrap().contains(" 1 dirty"), "{seen:#?}");
    for line in &timings {
        assert!(!line.contains("solid-check.json"), "{seen:#?}");
        assert!(
            line.contains(" 0 dirty") || line.contains(" 1 dirty"),
            "{seen:#?}"
        );
    }
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// W4 (#202) end to end: `effectWrapper`, `staticMarker` and `builtIns` count only where
/// attested (research 2.10), never as the compiler's defaults standing in for a build the host
/// cannot read. `src/Class.jsx` re-runs its class under the default effect wrapper;
/// `src/Marked.jsx` writes it once under `staticMarker: "@once"`; `src/Unbound.jsx` writes an
/// unbound `<Show>`, the built-in only under the default `builtIns`.
#[test]
fn render_defaults_count_only_when_attested() {
    const MARKED: &str = "// @ts-nocheck
import { createSignal } from 'solid-js';
const [kind, setKind] = createSignal('a');
export function F() { return <div class={/*@once*/ `base ${kind() === 'a' ? 'x' : kind() === 'b' ? 'y' : 'z'}`} onClick={() => setKind('b')} />; }
";
    const UNBOUND: &str = "// @ts-nocheck
import { createSignal } from 'solid-js';
const [kind, setKind] = createSignal('a');
export function F() { return <div class={`base ${kind() === 'a' ? 'x' : kind() === 'b' ? 'y' : 'z'}`} onClick={() => setKind('b')} />; }
export function G() { return <Show when={kind() === 'b'}><i /></Show>; }
";
    let rows = |dir: &Path| {
        let (_, out, err) = run(dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        attested_reports(&out)
            .into_iter()
            .filter(|(_, _, rule)| rule == "solid/prefer-structured-class")
            .map(|(file, ..)| file)
            .collect::<Vec<_>>()
    };
    let files = [("src/Marked.jsx", MARKED), ("src/Unbound.jsx", UNBOUND)];
    fn with<'a>(files: &[(&'a str, &'a str)], json: Option<&'a str>) -> Vec<(&'a str, &'a str)> {
        let mut extra = files.to_vec();
        if let Some(json) = json {
            extra.push(("solid-check.json", json));
        }
        extra
    }
    // Everything the rule needs said in `solid-check.json` (the DOM's output, no server render:
    // the client build), the three options left out: unknown, so the effect wrapper's report
    // is silent everywhere (it was reported under the compiler's default `true`).
    const CLIENT: &str = r#""generate": "dom", "serverRender": false, "hydratable": false"#;
    let config = format!(r#"{{ "render": {{ {CLIENT} }} }}"#);
    let dir = attested_project("w4-none", None, &with(&files, Some(&config)));
    assert_eq!(rows(&dir), Vec::<String>::new());
    std::fs::remove_dir_all(dir).unwrap();
    // The effect wrapper stated, the marker and the built-ins not: only the module with no
    // comment in its JSX and no unbound tag is checked.
    let config = format!(r#"{{ "render": {{ {CLIENT}, "effectWrapper": true }} }}"#);
    let dir = attested_project("w4-wrapper", None, &with(&files, Some(&config)));
    assert_eq!(rows(&dir), ["src/Class.jsx"]);
    std::fs::remove_dir_all(dir).unwrap();
    // All three stated as the compiler's defaults: `/*@once*/` is no marker, `<Show>` the
    // built-in: every module reported.
    let config = format!(
        r#"{{ "render": {{ {CLIENT}, "effectWrapper": true }}, "staticMarker": "@static", "builtIns": ["Show"] }}"#
    );
    let dir = attested_project("w4-stated", None, &with(&files, Some(&config)));
    assert_eq!(
        rows(&dir),
        ["src/Class.jsx", "src/Marked.jsx", "src/Unbound.jsx"]
    );
    std::fs::remove_dir_all(dir).unwrap();
    // A Vite config read whole attests the three as the compiler's defaults (the plugin passes
    // none of them).
    let plugin = Some("solid({ serverFunctions: true })");
    let dir = attested_project("w4-vite", plugin, &with(&files, None));
    assert_eq!(
        rows(&dir),
        ["src/Class.jsx", "src/Marked.jsx", "src/Unbound.jsx"]
    );
    std::fs::remove_dir_all(dir).unwrap();
    // `solid-check.json` over it: `effectWrapper: false` writes every class once; under
    // `staticMarker: "@once"` the marked class is written once.
    for (json, expected) in [
        (r#"{ "render": { "effectWrapper": false } }"#, &[][..]),
        (
            r#"{ "staticMarker": "@once" }"#,
            &["src/Class.jsx", "src/Unbound.jsx"][..],
        ),
    ] {
        let dir = attested_project("w4-vite-stated", plugin, &with(&files, Some(json)));
        assert_eq!(rows(&dir), expected, "{json}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// W4's marker reading reaches TSRX's lowered code: `@if`, `@for` and `@switch` lower to
/// generated `<Show>`, `<For>` and `<Switch>` (no span of their own), and a `/*@once*/` inside
/// the real element they hold is where the compiler reads a marker. With `builtIns` attested
/// and `staticMarker` not, the module is not checked; attested `@static`, the class re-runs
/// and is reported (where survival after creation is proven: `@if`'s twin); attested `@once`,
/// it is written once.
#[cfg(feature = "tsrx")]
#[test]
fn an_unattested_marker_reaches_tsrx_lowerings() {
    const CLASS: &str = "<div class={/*@once*/ `base ${kind() === 'a' ? 'x' : kind() === 'b' ? 'y' : 'z'}`} onClick={() => setKind('b')} />";
    let prelude = "import { createSignal } from 'solid-js';\nconst [kind, setKind] = createSignal('a');\nconst [items] = createSignal([1]);\n";
    let twins = [
        (
            "src/If.tsrx",
            format!("{prelude}export function F() @{{\n  @if (kind()) {{\n    {CLASS}\n  }}\n}}\n"),
        ),
        (
            "src/For.tsrx",
            format!(
                "{prelude}export function F() @{{\n  @for (const item of items()) {{\n    {CLASS}\n  }}\n}}\n"
            ),
        ),
        (
            "src/Switch.tsrx",
            format!(
                "{prelude}export function F() @{{\n  @switch (kind()) {{\n    @case 'a': {{\n      {CLASS}\n    }}\n  }}\n}}\n"
            ),
        ),
    ];
    let rows = |marker: Option<&str>| {
        let config = format!(
            r#"{{ "render": {{ "generate": "dom", "serverRender": false, "hydratable": false, "effectWrapper": true }}, "builtIns": ["For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored"]{} }}"#,
            marker.map_or(String::new(), |marker| format!(
                r#", "staticMarker": "{marker}""#
            ))
        );
        let mut files: Vec<(&str, &str)> = vec![GIT, ("solid-check.json", &config)];
        files.extend(twins.iter().map(|(path, text)| (*path, text.as_str())));
        let dir = layout("w4-tsrx", &files);
        let (_, out, err) = run(&dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        std::fs::remove_dir_all(dir).unwrap();
        let mut found: Vec<String> = out
            .lines()
            .filter(|line| line.ends_with("solid/prefer-structured-class"))
            .filter_map(|line| line.split(':').next().map(str::to_owned))
            .collect();
        found.sort();
        (found, out)
    };
    // Attested `@static`, only `@if`'s twin is reported: the `@for` and `@switch` lowerings
    // hold the element where survival after creation (M6 P2, `Executes::survives`) is not
    // proven, so the rule keeps them silent whatever the marker (merge train 3).
    let (attested, out) = rows(Some("@static"));
    assert_eq!(attested, ["src/If.tsrx"], "{out}");
    let (unattested, out) = rows(None);
    assert_eq!(unattested, Vec::<String>::new(), "{out}");
    assert!(out.contains("3 files not checked"), "{out}");
    // Each names its `/*@once*/` at its place in the `.tsrx` text (the lowering keeps the
    // file's spans).
    for path in [
        "src/For.tsrx:6:17",
        "src/If.tsrx:6:17",
        "src/Switch.tsrx:7:19",
    ] {
        assert!(
            out.contains(&format!(
                "{path}  not checked  only the rules that read syntax alone ran: `/*@once*/`"
            )),
            "{path}: {out}"
        );
    }
    assert_eq!(rows(Some("@once")).0, Vec::<String>::new());
}

/// W4's note: where the static marker is not attested, a module with a comment where Solid
/// reads a marker is left to the rules that read syntax alone, and the run names that comment
/// (its first, the one the compiler compares with the marker: a run's first) at its line and
/// column (1-based UTF-16, as diagnostics), its text folded and cut, and how to attest the
/// marker. Attested, or a module whose comments sit nowhere a marker is read, no note; the
/// built-ins' case keeps the summary alone. Which rules run is unchanged.
#[test]
fn an_unattested_marker_names_its_comment() {
    let long = "x".repeat(80);
    let attest = r#"state it as "staticMarker" in solid-check.json, or let a Vite config solid-check reads whole pass it: see the README, "Attest your build""#;
    let source = format!(
        "import {{ createSignal }} from 'solid-js';\nexport function A() {{\n  const [hover] = createSignal(false);\n  // a statement's comment: no marker\n  return <div title={{\n    /* é  first\n       {long} */ /* second */ String(hover())\n  }} />;\n}}\n"
    );
    let quiet = "import { createSignal } from 'solid-js';\n// a comment away from JSX\nexport function B() {\n  const [hover] = createSignal(false);\n  return <div title={String(hover())} />;\n}\n";
    let unbound = "export function C() {\n  return <Show when={true}>x</Show>;\n}\n";
    let run_with = |name: &str, config: Option<&str>, args: &[&str]| {
        let mut files: Vec<(&str, &str)> = vec![
            GIT,
            ("src/A.tsx", &source),
            ("src/B.tsx", quiet),
            ("src/C.tsx", unbound),
        ];
        if let Some(config) = config {
            files.push(("solid-check.json", config));
        }
        let dir = layout(name, &files);
        let mut all = vec!["--no-types", "--no-cache"];
        all.extend_from_slice(args);
        let (_, out, err) = run(&dir, &all);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(!err.contains("error"), "{err}");
        out
    };
    let excerpt = format!("/* é first {}…", "x".repeat(49));
    assert_eq!(excerpt.chars().count(), 61);
    let out = run_with("w4-note", None, &[]);
    let notes: Vec<&str> = out
        .lines()
        .filter(|line| line.contains("  not checked  "))
        .collect();
    assert_eq!(
        notes,
        [format!(
            "src/A.tsx:6:5  not checked  only the rules that read syntax alone ran: `{excerpt}` sits where Solid reads a static marker, so the module means what the build's `staticMarker` says, which nothing attests ({attest})"
        )],
        "{out}"
    );
    // A and C: the summary still counts both.
    assert!(out.contains("2 files not checked: "), "{out}");
    let json: serde_json::Value =
        serde_json::from_str(run_with("w4-note-json", None, &["--format", "json"]).trim()).unwrap();
    assert_eq!(json["unchecked"], 2);
    assert_eq!(
        json["markerComments"],
        serde_json::json!([{ "path": "src/A.tsx", "line": 6, "column": 5, "comment": excerpt }])
    );
    // Attested (the analysis's own marker and built-ins): nothing withheld, no note.
    let attested = r#"{ "staticMarker": "@static", "builtIns": ["For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored"] }"#;
    let out = run_with("w4-note-attested", Some(attested), &[]);
    assert!(!out.contains("not checked"), "{out}");
}

/// W4's note through the persistent cache (the span the cache keeps, FORMAT 17) and in a CRLF
/// file: a warm run, which reads the file's text only to name the comment, prints what a cold
/// one prints, at the comment's line and UTF-16 column as diagnostics count them (a byte column
/// would say 37).
#[test]
fn an_unattested_marker_note_survives_the_cache_and_crlf() {
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-w4-cache", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = dir.join(".cache-dir");
    let source = "import { createSignal } from 'solid-js';\r\nexport function A() {\r\n  const [hover] = createSignal(false);\r\n  return <div data-a=\"\u{1F600}\" title={ // note \u{1F600}\r\n    String(hover())\r\n  } />;\r\n}\r\n";
    for (path, text) in [GIT, ("src/A.tsx", source)] {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::thread::sleep(TICK);
    let with = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_solid-check"))
            .arg(&dir)
            .args(["--no-types"])
            .args(args)
            .env("SOLID_CHECK_CACHE_DIR", &cache)
            .env("SOLID_CHECK_CACHE_RACY_MS", "0")
            .output()
            .unwrap();
        (
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let (cold, _) = with(&["--no-cache"]);
    assert!(
        cold.contains("src/A.tsx:4:35  not checked  only the rules that read syntax alone ran: `// note \u{1F600}` sits"),
        "{cold}"
    );
    let (first, err) = with(&["--timings"]);
    assert_eq!(first, cold);
    assert!(err.contains("cache written"), "{err}");
    let (warm, err) = with(&["--timings"]);
    assert!(err.contains("cache unchanged"), "{err}");
    assert_eq!(warm, cold);
    std::fs::remove_dir_all(dir).unwrap();
}

/// H1 end to end: what the project's Vite config proves of Solid's compiles (`--no-types`: the
/// facts alone) reports what each rule's premise needs, and the same project with the option
/// absent (no Vite config, one that does not say, one not read whole, a second Vite app) stays
/// silent. Each report's runtime premise is held by the rule's `solid_equiv` suite under the
/// option, and the option to `@solidjs/vite-plugin` by `solid_equiv`'s `host_attestation`.
#[test]
fn a_vite_config_attests_what_solid_compiles() {
    let rows = |dir: &Path, args: &[&str]| {
        let mut all = vec!["--no-types", "--no-cache"];
        all.extend_from_slice(args);
        let (_, out, err) = run(dir, &all);
        assert!(!err.contains("error"), "{err}");
        attested_reports(&out)
    };
    let row = |file: &str, line: usize, rule: &str| {
        (format!("src/{file}"), line, format!("solid/{rule}"))
    };
    // `generate` (each build its own: the DOM's or the server's) and `hydratable: false`; the
    // server-function pass on `src/`. Not a DOM-free server: only the project attests that
    // (`render.serverInstallsDom`, #291), so `solid/no-browser-globals-in-server-function` is
    // silent at `fns.js:2` (`a_dom_free_server_is_the_project_s_attestation` reports it).
    let web = vec![
        row("App.jsx", 2, "removed-api"),
        row("App.jsx", 3, "no-react-specific-props"),
        row("App.jsx", 4, "style-prop"),
        // `D`'s `draggable` is never reported (the rule leaves `draggable` to a browser).
        row("App.jsx", 6, "removed-api"),
        row("App.jsx", 7, "event-handlers"),
        row("Class.jsx", 4, "prefer-structured-class"),
        row("fns.js", 3, "require-async-server-function"),
        row("fns.js", 4, "no-invalid-server-capture"),
    ];
    let dir = attested_project("h1-web", Some("solid({ serverFunctions: true })"), &[]);
    assert_eq!(rows(&dir, &[]), web);
    std::fs::remove_dir_all(dir).unwrap();
    // `ssr: true`: the client hydrates, so a class the client rewrites must match the server's
    // markup.
    let dir = attested_project("h1-ssr", Some("solid({ ssr: true })"), &[]);
    let pick = |indices: &[usize]| {
        indices
            .iter()
            .map(|&index| web[index].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&dir, &[]), pick(&[0, 1, 2, 3, 4]));
    std::fs::remove_dir_all(dir).unwrap();
    // `effectWrapper` (B1): absent, the compiler's default binds the class in an effect (the
    // `web` row above); `false` writes it once. Any other value (`null`, which Vite compiles
    // as a plain once-run `className`, or one read from elsewhere) is unknown, and no default
    // fills it in: the class is not reported, the options the config does prove still are.
    let class = web
        .iter()
        .position(|(file, ..)| file == "src/Class.jsx")
        .unwrap();
    let without_class: Vec<_> = (0..web.len()).filter(|&index| index != class).collect();
    for wrapper in ["false", "null", "options.effectWrapper", "'effect'"] {
        let dir = attested_project(
            "h1-effect-wrapper",
            Some(&format!(
                "solid({{ serverFunctions: true, solid: {{ effectWrapper: {wrapper} }} }})"
            )),
            &[],
        );
        assert_eq!(rows(&dir, &[]), pick(&without_class), "{wrapper}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    // Absent, or not proven: silent.
    for (name, plugin, extra) in [
        ("h1-none", None, &[][..]),
        // Every value read as a literal: an option computed here proves nothing.
        ("h1-computed", Some("solid(options)"), &[][..]),
        // Which modules Solid's plugin compiles is the config's to say.
        (
            "h1-include",
            Some("solid({ include: ['src/**'] })"),
            &[][..],
        ),
        // A second Vite app may compile the same modules with other options.
        (
            "h1-second-app",
            Some("solid({ serverFunctions: true })"),
            &[("web/vite.config.ts", "export default {};\n")][..],
        ),
        // A compiler option not read: here Solid's compiler skips every module without an
        // `@jsxImportSource solid-js` pragma, and Vite compiles them as React's.
        (
            "h1-import-source",
            Some("solid({ serverFunctions: true, solid: { requireImportSource: 'solid-js' } })"),
            &[][..],
        ),
        // Inherited options: the plugin reads `ssr` through the prototype.
        (
            "h1-proto",
            Some("solid({ serverFunctions: true, __proto__: { ssr: true } })"),
            &[][..],
        ),
        // Another config the build may read: beside it, or named by a script.
        (
            "h1-ssr-config",
            Some("solid({ serverFunctions: true })"),
            &[("vite.ssr.config.js", "export default {};\n")][..],
        ),
        (
            "h1-script-config",
            Some("solid({ serverFunctions: true })"),
            &[(
                "package.json",
                r#"{ "scripts": { "build": "vite build --config vite.ssr.config.js" } }"#,
            )][..],
        ),
        // A workspace's package: another package's app may compile its sources.
        (
            "h1-workspace",
            Some("solid({ serverFunctions: true })"),
            &[("package.json", r#"{ "workspaces": ["packages/*"] }"#)][..],
        ),
        // A programmatic build (N1): `node scripts/build.mjs` builds with its own plugins,
        // here hydrating, whatever the root's config says.
        (
            "h1-programmatic",
            Some("solid({ serverFunctions: true })"),
            &[(
                "scripts/build.mjs",
                "import { build } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nawait build({ configFile: false, plugins: [solid({ ssr: true })] });\n",
            )][..],
        ),
        // A script's `--mode` (N2): `mode: \"test\"` compiles without hydration, and a config
        // may read the mode.
        (
            "h1-mode",
            Some("solid({ serverFunctions: true })"),
            &[(
                "package.json",
                r#"{ "scripts": { "dev": "vite", "e2e": "vite --mode test" } }"#,
            )][..],
        ),
        // A prerelease of the plugin read.
        (
            "h1-prerelease",
            Some("solid({ serverFunctions: true })"),
            &[(
                "node_modules/@solidjs/vite-plugin/package.json",
                r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.2-rc.1" }"#,
            )][..],
        ),
        // A version of the plugin not read.
        (
            "h1-other-version",
            Some("solid({ serverFunctions: true })"),
            &[(
                "node_modules/@solidjs/vite-plugin/package.json",
                r#"{ "name": "@solidjs/vite-plugin", "version": "3.1.0" }"#,
            )][..],
        ),
    ] {
        let dir = attested_project(name, plugin, extra);
        assert_eq!(rows(&dir, &[]), [], "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    // A test runner's module: Vitest compiles `hydratable: false` whatever `ssr` says, and no
    // pass's directive is assumed; a module outside the pass's filter (`lib/`) has none.
    let dir = attested_project(
        "h1-runner",
        Some("solid({ ssr: true, serverFunctions: true })"),
        &[
            ("src/App.test.jsx", ATTESTED_APP),
            ("lib/fns.js", ATTESTED_FNS),
        ],
    );
    let found = rows(&dir, &[]);
    let runner: Vec<_> = found
        .iter()
        .filter(|(file, ..)| file == "src/App.test.jsx")
        .map(|(_, line, rule)| (*line, rule.as_str()))
        .collect();
    assert_eq!(
        runner,
        [
            (2, "solid/removed-api"),
            (3, "solid/no-react-specific-props"),
            (4, "solid/style-prop"),
            (6, "solid/removed-api"),
            (7, "solid/event-handlers"),
        ]
    );
    assert!(
        !found.iter().any(|(file, ..)| file == "lib/fns.js"),
        "{found:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
    // Vitest reads its own config for test modules: nothing of Vite's reaches them, and the
    // app's modules keep what Vite's proves.
    let dir = attested_project(
        "h1-vitest",
        Some("solid({ serverFunctions: true })"),
        &[
            ("src/App.test.jsx", ATTESTED_APP),
            ("vitest.config.js", "export default {};\n"),
        ],
    );
    assert_eq!(rows(&dir, &[]), web);
    std::fs::remove_dir_all(dir).unwrap();
    // Where nothing is attested: no row.
    let only_d: Vec<(String, usize, String)> = Vec::new();
    // A monorepo's package (its own Vite config, a workspace above it, another app beside it
    // that compiles its sources): nothing.
    let mono = attested_project(
        "h1-mono",
        None,
        &[
            (
                "pnpm-workspace.yaml",
                "packages: ['apps/*', 'packages/*']\n",
            ),
            (
                "apps/web/vite.config.js",
                "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ ssr: true })] };\n",
            ),
            (
                "packages/ui/vite.config.js",
                "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ serverFunctions: true })] };\n",
            ),
            ("packages/ui/src/App.jsx", ATTESTED_APP),
            ("packages/ui/src/fns.js", ATTESTED_FNS),
        ],
    );
    assert_eq!(rows(&mono.join("packages/ui"), &[]), only_d);
    std::fs::remove_dir_all(mono).unwrap();
    // No one repository (N4): no `.git`, a `.git` file (a submodule's, a worktree's), or a
    // repository nested in another. Where the project's walk stops is not where what may
    // compile its modules does: nothing.
    let dir = attested_project("h1-no-git", Some("solid({ serverFunctions: true })"), &[]);
    std::fs::remove_dir_all(dir.join(".git")).unwrap();
    assert_eq!(rows(&dir, &[]), only_d);
    std::fs::write(dir.join(".git"), "gitdir: ../.git/modules/app\n").unwrap();
    assert_eq!(rows(&dir, &[]), only_d);
    std::fs::remove_dir_all(dir).unwrap();
    let outer = attested_project("h1-nested-repository", None, &[]);
    let inner = attested_project(
        "h1-nested-inner",
        Some("solid({ serverFunctions: true })"),
        &[],
    );
    std::fs::rename(&inner, outer.join("app")).unwrap();
    assert_eq!(rows(&outer.join("app"), &[]), only_d);
    std::fs::remove_dir_all(outer).unwrap();
    // The flags say it with no Vite config, and win over it field by field.
    let dir = attested_project("h1-flags", None, &[]);
    assert_eq!(
        rows(
            &dir,
            &[
                "--render",
                // The effect wrapper too: no default stands in for it (W4).
                r#"{"generate":"dom","hydratable":false,"effectWrapper":true}"#,
                "--server-directive",
                "use server",
            ]
        ),
        web
    );
    std::fs::remove_dir_all(dir).unwrap();
    let dir = attested_project("h1-flags-over", Some("solid({ ssr: true })"), &[]);
    assert_eq!(
        rows(&dir, &["--render", r#"{"hydratable":false}"#]),
        web[..6]
    );
    std::fs::remove_dir_all(dir).unwrap();
    // `solid-check.json`'s `render` and `serverDirective` win over the Vite config.
    let dir = attested_project(
        "h1-file-over",
        Some("solid({ serverFunctions: true })"),
        &[(
            "solid-check.json",
            r#"{ "render": { "hydratable": true }, "serverDirective": false }"#,
        )],
    );
    assert_eq!(rows(&dir, &[]), pick(&[0, 1, 2, 3, 4]));
    std::fs::remove_dir_all(dir).unwrap();
}

/// `solid/no-boolean-enumerated-attribute` under a Vite config that hydrates (`ssr: true`):
/// reported where the element's JSX runs whenever its function does in both builds and no
/// module of the program branches on the build (`ProgramScan::builds_agree`, review-a B1);
/// silent where one may.
#[test]
fn a_vite_config_attests_hydration_to_autocorrect() {
    const APP: &str = "// @ts-nocheck\nexport const App = () => <p autocorrect={false}>Text</p>;\n";
    let rows = |dir: &Path| {
        let (_, out, err) = run(dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        attested_reports(&out)
            .into_iter()
            .filter(|(_, _, rule)| rule == "solid/no-boolean-enumerated-attribute")
            .collect::<Vec<_>>()
    };
    let reported = vec![(
        "src/App.jsx".to_owned(),
        2,
        "solid/no-boolean-enumerated-attribute".to_owned(),
    )];
    for (name, extra, expected) in [
        ("h1-autocorrect", &[][..], reported.clone()),
        // A module that renders per build: the server may print another element there.
        (
            "h1-autocorrect-is-server",
            &[(
                "src/env.js",
                "import { isServer } from '@solidjs/web';\nexport const where = isServer ? 'server' : 'client';\n",
            )][..],
            Vec::new(),
        ),
        // A style elsewhere moves nothing (the rule reads no style).
        (
            "h1-autocorrect-style",
            &[(
                "src/Other.jsx",
                "// @ts-nocheck\nexport const O = () => <p style=\"display: none\">x</p>;\n",
            )][..],
            reported.clone(),
        ),
    ] {
        let mut files = vec![("src/App.jsx", APP)];
        files.extend_from_slice(extra);
        let dir = attested_project(name, Some("solid({ ssr: true })"), &files);
        assert_eq!(rows(&dir), expected, "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Review 4 B2: `spellcheck` and the ARIA states read the elements around the checked one up to
/// the page (`CheckCx::mounted_marks`). Each probe of the review (`p/r4/sp-*`, `ar-*`: an
/// ancestor in the module, through an owned component, on the page's `<body>` or `<html>`, or
/// around the mount point) as written, its `App` exported (rendered by a module the check does
/// not follow): silent, the controls too. Mounted by the module itself into the page's
/// `#root`: silent where an ancestor marks it, reported in the controls.
#[test]
fn review_4_ancestors_decide_spellcheck_and_aria() {
    const PAGE: &str =
        "<!doctype html><div id=\"root\"></div><script type=\"module\" src=\"/App.jsx\"></script>";
    let probes: [(&str, &str, &str, usize); 9] = [
        (
            "sp-comp",
            PAGE,
            "const Field = () => <input id=\"handle\" spellcheck={false} />;\nexport const App = () => <div spellcheck=\"false\"><Field /></div>;\n",
            0,
        ),
        (
            "sp-body",
            "<!doctype html><body spellcheck=\"false\"><div id=\"root\"></div><script type=\"module\" src=\"/App.jsx\"></script></body>",
            "export const App = () => <input id=\"handle\" spellcheck={false} />;\n",
            0,
        ),
        (
            "sp-html",
            "<!doctype html><html spellcheck=\"false\"><div id=\"root\"></div><script type=\"module\" src=\"/App.jsx\"></script></html>",
            "export const App = () => <input id=\"handle\" spellcheck={false} />;\n",
            0,
        ),
        (
            "sp-control",
            PAGE,
            "export const App = () => <input id=\"handle\" spellcheck={false} />;\n",
            1,
        ),
        (
            "ar-anc",
            PAGE,
            "export const App = () => <div aria-hidden=\"true\"><span id=\"handle\" aria-hidden={true}>x</span></div>;\n",
            0,
        ),
        (
            "ar-anc2",
            PAGE,
            "export const App = () => <div aria-hidden=\"true\"><button id=\"handle\" aria-pressed={true}>x</button></div>;\n",
            0,
        ),
        (
            "ar-anc-comp",
            PAGE,
            "const B = () => <button id=\"handle\" aria-pressed={true}>x</button>;\nexport const App = () => <div aria-hidden=\"true\"><B /></div>;\n",
            0,
        ),
        (
            "ar-body",
            "<!doctype html><div aria-hidden=\"true\"><div id=\"root\"></div></div><script type=\"module\" src=\"/App.jsx\"></script>",
            "export const App = () => <button id=\"handle\" aria-pressed={true}>x</button>;\n",
            0,
        ),
        (
            "ar-control",
            PAGE,
            "export const App = () => <div><button id=\"handle\" aria-pressed={true}>x</button></div>;\n",
            1,
        ),
    ];
    let rows = |dir: &Path| {
        let (_, out, err) = run(dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        attested_reports(&out)
            .into_iter()
            .filter(|(file, _, rule)| {
                file == "App.jsx" && rule == "solid/no-boolean-enumerated-attribute"
            })
            .count()
    };
    for (name, page, app, mounted) in probes {
        let written = format!("// @ts-nocheck\n{app}");
        let own = format!(
            "// @ts-nocheck\nimport {{ render }} from \"@solidjs/web\";\n{}render(() => <App />, document.getElementById(\"root\"));\n",
            app.replace("export const App", "const App")
        );
        let manifest = format!(
            r#"{{"name": "{name}", "type": "module", "dependencies": {{"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}}}}"#
        );
        for (form, text, expected) in [("written", &written, 0), ("mounted", &own, mounted)] {
            let dir = layout(
                &format!("r4-{name}-{form}"),
                &[
                    GIT,
                    ("solid-check.json", r#"{"render": {"hydratable": false}}"#),
                    ("package.json", &manifest),
                    ("index.html", page),
                    ("App.jsx", text),
                ],
            );
            assert_eq!(rows(&dir), expected, "{name} {form}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// Review 4 F1 (`p4/v1-*`, `v2-*`): a write in `createMemo`'s compute throws in Solid's
/// development build whoever compiles the module's JSX (Chrome with a React factory:
/// `rt4/react-memo.mjs`), so `solid/no-write-in-pure-computation` runs in a React package's
/// module, attested by a bare Vite config or `@vitejs/plugin-react`'s (which leaves the page
/// and the entries as written). A React manifest beside Solid's plugin (`v2-react`) keeps
/// base's report (review 6 B7).
#[test]
fn a_write_in_a_memo_is_reported_in_a_react_package() {
    const MODULE: &str = "// @ts-nocheck\nimport { createSignal, createMemo } from \"solid-js\";\nconst [a, setA] = createSignal(0);\nconst m = createMemo(() => { setA(1); return a(); });\nexport const App = () => <p>{m()}</p>;\n";
    const IN_COMPONENT: &str = "// @ts-nocheck\nimport { createSignal, createMemo } from \"solid-js\";\nexport const App = () => { const [a, setA] = createSignal(0); const m = createMemo(() => { setA(1); return a(); }); return <p>{m()}</p>; };\n";
    const SOLID: &str = r#"{"name":"x","type":"module","scripts":{"dev":"vite"},"dependencies":{"solid-js":"2.0.4","@solidjs/web":"2.0.4"}}"#;
    const REACT: &str = r#"{"name":"x","type":"module","scripts":{"dev":"vite"},"dependencies":{"react":"19.0.0","react-dom":"19.0.0"}}"#;
    const BARE: &str = "export default {};\n";
    const SOLID_PLUGIN: &str = "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid()] });\n";
    const REACT_PLUGIN: &str = "import { defineConfig } from 'vite';\nimport react from '@vitejs/plugin-react';\nexport default defineConfig({ plugins: [react()] });\n";
    for (name, manifest, config, module, expected) in [
        ("v1-solid", SOLID, SOLID_PLUGIN, MODULE, 1),
        ("v1-solidnoplug", SOLID, BARE, MODULE, 1),
        ("v1-reactnoplug", REACT, BARE, MODULE, 1),
        ("v1-reactplug", REACT, REACT_PLUGIN, MODULE, 1),
        ("v2-solid", SOLID, SOLID_PLUGIN, IN_COMPONENT, 1),
        // Base floor (review 6 B7): Solid's plugin compiles the JSX; a manifest naming React
        // silences no report base makes.
        ("v2-react", REACT, SOLID_PLUGIN, IN_COMPONENT, 1),
    ] {
        let dir = layout(
            &format!("r4-{name}"),
            &[
                GIT,
                ("package.json", manifest),
                ("vite.config.js", config),
                (
                    "node_modules/@solidjs/vite-plugin/package.json",
                    r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
                ),
                (
                    "index.html",
                    "<!doctype html><div id=\"root\"></div><script type=\"module\" src=\"/src/App.jsx\"></script>",
                ),
                ("src/App.jsx", module),
            ],
        );
        let (_, out, err) = run(&dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        assert_eq!(
            out.matches("solid/no-write-in-pure-computation").count(),
            expected,
            "{name}: {out}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Review 4 B1, F2, F3, F4, F5, each probe of the review (`p4/*`) with the rows it gives
/// (`line rule`, every `solid/` rule):
///
/// - B1 (`w1`): a parent's or a sibling's `ref` reaching the element, a query in `onSettled`,
///   rewrite the attribute after Solid: the module's elements are silent where any code of the
///   program may reach an element it was not handed (`flags::DOM`) or a `ref` writes more than
///   its own element; a `ref` key in an object literal spread is never called (a1, a2
///   reported where the module reaches nothing else; `w1-local`).
/// - F2 (`r7`): `ref={count}`, a value-first signal's getter, writes nothing.
/// - F3 (`r7b`, `r7d`, `r7f`, `r7g`): a setter `ref` is answered whatever else the module
///   holds; a `ref` that calls the element's method (`r7e`'s `focus`) leaves every element
///   silent.
/// - F4 (`n4`): two roots with the same template markup are each read.
/// - F5 (`ra3`): `holder.ctx.Provider` through a `const` holder whose key holds
///   `createContext()` in place; the holder written or passed (`ra`, `ra2`, `rb`) stays silent.
#[test]
fn review_4_writers_refs_nesting_and_holders() {
    let cases: &[(&str, &str, &str, &[&str])] = &[
        (
            "r7",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { createSignal } from \"solid-js\";\nconst h = () => \"fn\";\nconst App = () => {\n  const [count, setCount] = createSignal(0);\n  const [el, setEl] = createSignal();\n  return <main>\n    <div id=\"g\" title={h} ref={count} />\n    <div id=\"s\" title={h} ref={setEl} />\n    <div id=\"n\" title={h} />\n  </main>;\n};\nrender(() => <App />, document.getElementById(\"root\"));\n",
            &[
                "8 no-accessor-as-prop",
                "9 no-accessor-as-prop",
                "10 no-accessor-as-prop",
            ][..],
        ),
        (
            "r7b",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { createSignal } from \"solid-js\";\nconst h = () => \"fn\";\nconst App = () => {\n  const [el, setEl] = createSignal(null);\n  const [el2, setEl2] = createSignal();\n  return <main>\n    <div id=\"s1\" title={h} ref={setEl} />\n    <div id=\"s2\" title={h} ref={setEl2} />\n    <div id=\"s3\" title={h} ref={x => setEl(x)} />\n    {el() ? \"y\" : \"n\"}\n  </main>;\n};\nrender(() => <App />, document.getElementById(\"root\"));\n",
            &[
                "8 no-accessor-as-prop",
                "9 no-accessor-as-prop",
                "10 no-accessor-as-prop",
            ][..],
        ),
        (
            "r7c",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { createSignal } from \"solid-js\";\nconst h = () => \"fn\";\nlet x;\nconst [el, setEl] = createSignal(null);\nconst A = () => <div id=\"u\" title={h} ref={x} />;\nconst B = () => <div id=\"s\" title={h} ref={setEl} />;\nconst C = () => <div id=\"o\" onfoo={h} ref={setEl} />;\nconst D = () => <div id=\"p\" onfoo={h} ref={x} />;\nrender(() => <main><A /><B /><C /><D /></main>, document.getElementById(\"root\"));\n",
            &[
                "6 no-accessor-as-prop",
                "7 no-accessor-as-prop",
                "8 event-handlers",
                "9 event-handlers",
            ][..],
        ),
        (
            "r7d",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { createSignal } from \"solid-js\";\nconst h = () => \"fn\";\nconst A = () => { let x; return <div id=\"u\" title={h} ref={x} />; };\nconst B = () => { const [el, setEl] = createSignal(null); return <div id=\"s\" title={h} ref={setEl} />; };\nconst C = () => { const [el, setEl] = createSignal(null); return <div id=\"o\" onfoo={h} ref={setEl} />; };\nrender(() => <main><A /><B /><C /></main>, document.getElementById(\"root\"));\n",
            &[
                "4 no-accessor-as-prop",
                "5 no-accessor-as-prop",
                "6 event-handlers",
            ][..],
        ),
        (
            "r7e",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { createSignal } from \"solid-js\";\nconst h = () => \"fn\";\nconst B = () => { const [el, setEl] = createSignal(null); return <main><div id=\"s\" title={h} ref={setEl} /><b ref={(e) => e.focus()} /></main>; };\nconst C = () => { const [el, setEl] = createSignal(null); return <div id=\"o\" title={h} ref={setEl} />; };\nrender(() => <main><B /><C /></main>, document.getElementById(\"root\"));\n",
            &[][..],
        ),
        (
            "r7f",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { createSignal } from \"solid-js\";\nconst h = () => \"fn\";\nconst C = () => { const [el, setEl] = createSignal(null); return <div id=\"o\" title={h} ref={setEl} />; };\nconst [n] = createSignal(0); const F = () => <b>{n()}</b>;\nrender(() => <main><C /><F /></main>, document.getElementById(\"root\"));\n",
            &["4 no-accessor-as-prop"][..],
        ),
        (
            "r7g",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { createSignal } from \"solid-js\";\nconst h = () => \"fn\";\n\nconst B = () => { const [el, setEl] = createSignal(null); return <div id=\"s\" title={h} ref={setEl} />; };\nrender(() => <main><B /></main>, document.getElementById(\"root\"));\n",
            &["5 no-accessor-as-prop"][..],
        ),
        (
            "w1",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { onSettled } from \"solid-js\";\nconst h = () => \"fn\";\nconst tip = (el) => { el.title = \"c\"; };\nconst A = () => <div id=\"a1\" title={h} {...{ ref: tip }} />;\nconst B = () => <div id=\"a2\" onfoo={h} {...{ ref: (el) => el.setAttribute(\"onfoo\", \"c\") }} />;\nconst C = () => <main ref={(el) => queueMicrotask(() => { el.firstElementChild.title = \"c\"; })}><div id=\"a3\" title={h} /></main>;\nconst D = () => <main><div id=\"a4\" title={h} /><b ref={(el) => queueMicrotask(() => { el.previousElementSibling.title = \"c\"; })} /></main>;\nconst E = () => { onSettled(() => { document.getElementById(\"a5\").title = \"c\"; }); return <div id=\"a5\" title={h} />; };\nconst F = () => <div id=\"a6\" title={h} ref={[tip]} />;\nconst App = () => <main><A /><B /><C /><D /><E /><F /></main>;\nrender(() => <App />, document.getElementById(\"root\"));\n",
            &[][..],
        ),
        (
            "w1-local",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; const h = () => \"fn\";\nconst tip = (el) => { el.title = \"c\"; };\nconst A = () => <div id=\"a1\" title={h} {...{ ref: tip }} />;\nconst B = () => <div id=\"a2\" onfoo={h} {...{ ref: (el) => el.setAttribute(\"onfoo\", \"c\") }} />;\nconst F = () => <div id=\"a6\" title={h} ref={[tip]} />;\nconst App = () => <main><A /><B /><F /></main>;\nrender(() => <App />, document.getElementById(\"root\"));\n",
            // Review 6's directive: an object's `ref` key (a spread hands it to Solid) is a
            // `ref` the program scan does not follow: anything may be written (base: silent).
            &[][..],
        ),
        (
            "w1-C",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { onSettled } from \"solid-js\";\nconst h = () => \"fn\";\nconst C = () => <main ref={(el) => queueMicrotask(() => { el.firstElementChild.title = \"c\"; })}><div id=\"a3\" title={h} /></main>;\nconst G = () => <p title={h} />;\nrender(() => <main><C /><G /></main>, document.getElementById(\"root\"));\n",
            &[][..],
        ),
        (
            "w1-D",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { onSettled } from \"solid-js\";\nconst h = () => \"fn\";\nconst D = () => <main><div id=\"a4\" title={h} /><b ref={(el) => queueMicrotask(() => { el.previousElementSibling.title = \"c\"; })} /></main>;\nconst G = () => <p title={h} />;\nrender(() => <main><D /><G /></main>, document.getElementById(\"root\"));\n",
            &[][..],
        ),
        (
            "w1-E",
            "{\"render\":{\"hydratable\":false}}",
            // Review 6's directive: a query may reach any element (the literal id is no
            // bound: ARIA element reflection, an ancestor's style), so nothing new is reported
            // (base: silent).
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { onSettled } from \"solid-js\";\nconst h = () => \"fn\";\nconst E = () => { onSettled(() => { document.getElementById(\"a5\").title = \"c\"; }); return <div id=\"a5\" title={h} />; };\nconst G = () => <p title={h} />;\nrender(() => <main><E /><G /></main>, document.getElementById(\"root\"));\n",
            &[][..],
        ),
        (
            "w1-control",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { render } from \"@solidjs/web\"; import { onSettled } from \"solid-js\";\nconst h = () => \"fn\";\nconst G = () => <p title={h} />;\nrender(() => <main><G /></main>, document.getElementById(\"root\"));\n",
            &["4 no-accessor-as-prop"][..],
        ),
        (
            "n4",
            "{\"render\":{\"hydratable\":true,\"serverRender\":true}}",
            "// @ts-nocheck\nexport const C = () => <table><input {...{ type: \"hidden\" }} /></table>;\nexport const D = () => <table><input type=\"text\" {...{ title: \"x\" }} /></table>;\n",
            &["3 validate-jsx-nesting"][..],
        ),
        (
            "ra",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { createContext } from \"solid-js\";\nconst holder = { ctx: createContext(1) };\nconst swap = (h) => { h.ctx = { Provider: (p) => p.children }; };\nswap(holder);\nexport const App = () => <holder.ctx.Provider value={2}>x</holder.ctx.Provider>;\n",
            &[][..],
        ),
        (
            "ra2",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { createContext } from \"solid-js\";\nconst holder = { ctx: createContext(1) };\nObject.assign(holder, { ctx: { Provider: (p) => p.children } });\nexport const App = () => <holder.ctx.Provider value={2}>x</holder.ctx.Provider>;\n",
            &[][..],
        ),
        (
            "ra3",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { createContext } from \"solid-js\";\nconst holder = { ctx: createContext(1) };\nexport const App = () => <holder.ctx.Provider value={2}>x</holder.ctx.Provider>;\n",
            &["4 removed-api"][..],
        ),
        (
            "rb",
            "{\"render\":{\"hydratable\":false}}",
            "// @ts-nocheck\nimport { createContext } from \"solid-js\";\nconst Theme = createContext(1);\nconst nested = { Theme };\nfor (const k in nested) nested[k] = { Provider: (p) => p.children };\nexport const App = () => <nested.Theme.Provider value={2}>x</nested.Theme.Provider>;\n",
            &[][..],
        ),
    ];
    for &(name, config, source, expected) in cases {
        let dir = layout(
            &format!("r4-{name}"),
            &[
                GIT,
                (
                    "package.json",
                    r#"{"name":"s","type":"module","dependencies":{"solid-js":"2.0.4","@solidjs/web":"2.0.4"}}"#,
                ),
                ("solid-check.json", config),
                (
                    "index.html",
                    "<!doctype html><div id=\"root\"></div><script type=\"module\" src=\"/App.jsx\"></script>",
                ),
                ("App.jsx", source),
                // Solid 2 installed (`removed-api`'s context rows: every copy exports `isEqual`).
                SOLID_2_MANIFEST,
                SOLID_2_MODULE,
                SOLID_WEB_MANIFEST,
                SOLID_WEB_MODULE,
            ],
        );
        let (_, out, err) = run(&dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        let rows: Vec<String> = out
            .lines()
            .filter_map(|line| {
                let rule = line.rsplit("  ").next()?.strip_prefix("solid/")?;
                let at = line.split_whitespace().next()?;
                let mut parts = at.split(':');
                parts.next()?;
                Some(format!("{} {rule}", parts.next()?))
            })
            .filter(|row| !row.ends_with("no-unused-signal"))
            .collect();
        assert_eq!(rows, expected, "{name}\n{out}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// A minimal installed Solid 2 (`solid-js` 2.0.4's entry, as `removed-api` asks of it: it
/// exports `isEqual`, which no 1.x release does).
const SOLID_2_MANIFEST: (&str, &str) = (
    "node_modules/solid-js/package.json",
    r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": { ".": "./dist/solid.js" } }"#,
);
const SOLID_2_MODULE: (&str, &str) = (
    "node_modules/solid-js/dist/solid.js",
    "export function createContext() {}\nexport function createSignal() {}\nexport function useContext() {}\nexport function isEqual(a, b) { return a === b; }\n",
);

/// The 2026-12-10 corpus delta (eslint-plugin-solid's `test/valid/stores/context/counter.tsx`):
/// a context's `.Provider` in a TypeScript module is reported only where every installed copy
/// of `solid-js` is Solid 2 (it exports `isEqual`); with Solid 1.9 installed, or none (a lint
/// fixture), silent.
#[test]
fn a_context_s_provider_needs_solid_2_installed() {
    let source = "// @ts-nocheck\nimport { createContext, useContext } from \"solid-js\";\nconst CounterContext = createContext();\nexport function CounterProvider(props) {\n  return <CounterContext.Provider value={1}>{props.children}</CounterContext.Provider>;\n}\nexport function useCounter() { return useContext(CounterContext); }\n";
    let solid_1 = (
        "node_modules/solid-js/dist/solid.js",
        "export function createContext() {}\nexport function useContext() {}\nexport function equalFn(a, b) { return a === b; }\n",
    );
    let manifest_1 = (
        "node_modules/solid-js/package.json",
        r#"{ "name": "solid-js", "version": "1.9.12", "type": "module", "exports": { ".": "./dist/solid.js" } }"#,
    );
    for (name, installed, expected) in [
        (
            "two",
            vec![SOLID_2_MANIFEST, SOLID_2_MODULE],
            &["5 removed-api"][..],
        ),
        ("one", vec![manifest_1, solid_1], &[][..]),
        ("none", vec![], &[][..]),
    ] {
        let mut files = vec![
            GIT,
            ("package.json", r#"{"name":"s","type":"module"}"#),
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "jsx": "preserve" } }"#,
            ),
            ("counter.tsx", source),
        ];
        files.extend(installed);
        let dir = layout(&format!("provider-{name}"), &files);
        let (_, out, err) = run(&dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        let rows: Vec<String> = out
            .lines()
            .filter_map(|line| {
                let rule = line.rsplit("  ").next()?.strip_prefix("solid/")?;
                let at = line.split_whitespace().next()?;
                let mut parts = at.split(':');
                parts.next()?;
                Some(format!("{} {rule}", parts.next()?))
            })
            .filter(|row| row.ends_with("removed-api"))
            .collect();
        assert_eq!(rows, expected, "{name}\n{out}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// eslint-plugin-solid's valid-use-server invalid #10 in a module-level directive file (the
/// parent's 2026-12-10 scoreboard: "missing-export-used"): the question's import token sits in
/// server code, and the host must still see it to answer the link fact (twin:
/// `solid_equiv`'s `a_helper_from_web_fails_the_server_build`, "No matching export"). From
/// `@solidjs/web/server-functions`, or where the installed copy exports it: silent.
#[test]
fn a_server_function_helper_in_a_directive_file() {
    let web_manifest = (
        "node_modules/@solidjs/web/package.json",
        r#"{ "name": "@solidjs/web", "version": "2.0.4", "type": "module", "exports": { ".": "./dist/web.js", "./server-functions": "./dist/sf.js" } }"#,
    );
    let sf = (
        "node_modules/@solidjs/web/dist/sf.js",
        "export function GET(f) { return f; }\n",
    );
    for (name, web, source, expected) in [
        (
            "missing",
            "export function render() {}\n",
            "\"use server\";\nimport { GET } from \"@solidjs/web\";\nexport const listUsers = GET(async () => db.all());\n",
            &["2 valid-use-server"][..],
        ),
        (
            "right-module",
            "export function render() {}\n",
            "\"use server\";\nimport { GET } from \"@solidjs/web/server-functions\";\nexport const listUsers = GET(async () => db.all());\n",
            &[][..],
        ),
        (
            "exported",
            "export function render() {}\nexport function GET(f) { return f; }\n",
            "\"use server\";\nimport { GET } from \"@solidjs/web\";\nexport const listUsers = GET(async () => db.all());\n",
            &[][..],
        ),
    ] {
        let dir = layout(
            &format!("vus10-{name}"),
            &[
                GIT,
                ("package.json", r#"{"name":"s","type":"module"}"#),
                ("solid-check.json", r#"{ "serverDirective": "use server" }"#),
                web_manifest,
                ("node_modules/@solidjs/web/dist/web.js", web),
                sf,
                ("users.jsx", source),
            ],
        );
        let (_, out, err) = run(&dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        let rows: Vec<String> = out
            .lines()
            .filter_map(|line| {
                let rule = line.rsplit("  ").next()?.strip_prefix("solid/")?;
                let at = line.split_whitespace().next()?;
                let mut parts = at.split(':');
                parts.next()?;
                Some(format!("{} {rule}", parts.next()?))
            })
            .filter(|row| row.ends_with("valid-use-server"))
            .collect();
        assert_eq!(rows, expected, "{name}\n{out}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// A probe of the review: its name, the files it adds, the reports expected.
type Probe<'p> = (&'p str, Vec<(&'p str, &'p str)>, usize);

/// Review lane-a B1: a hydrating app whose builds may render another tree is silent on a
/// boolean ARIA state, whatever spells the branch (the server prints `aria-hidden="true"`, the
/// client adopts it). Each `env.js` is a probe of the review, run in the official compiler's
/// hydration: the node keeps the server's value. The control (`false`) is reported.
#[test]
fn a_build_branch_in_any_spelling_or_unread_keeps_hydration_silent() {
    const ARIA: &str = "// @ts-nocheck\nimport { hydrate } from '@solidjs/web';\nimport { server } from './env.js';\nconst Server = () => <div id=\"handle\" aria-hidden=\"true\">Text</div>;\nconst Client = () => <div id=\"handle\" aria-hidden={true}>Text</div>;\nhydrate(() => (server ? <Server /> : <Client />), document);\n";
    let rows = |dir: &Path| {
        let (_, out, err) = run(dir, &["--no-types", "--no-cache"]);
        assert!(!err.contains("error"), "{err}");
        attested_reports(&out)
            .into_iter()
            .filter(|(file, _, rule)| {
                file == "src/Aria.jsx" && rule == "solid/no-boolean-enumerated-attribute"
            })
            .count()
    };
    let config = |body: &str| {
        format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({body});\n"
        )
    };
    let constant = config("{ plugins: [solid({ ssr: true })], define: { __SERVER__: 'false' } }");
    let per_build = config(
        "({ isSsrBuild }) => ({ plugins: [solid({ ssr: true })], define: { __SERVER__: JSON.stringify(!!isSsrBuild) } })",
    );
    let pkg = r#"{ "name": "env-pkg", "exports": { ".": { "node": "./server.js", "default": "./client.js" } } }"#;
    let imports = r##"{ "type": "module", "imports": { "#env": { "node": "./src/server.js", "default": "./src/client.js" } } }"##;
    let cases: Vec<Probe> = vec![
        (
            "b1-control",
            vec![("src/env.js", "export const server = false;\n")],
            1,
        ),
        (
            "b1-define-control",
            vec![
                ("vite.config.js", &constant),
                ("src/env.js", "export const server = false;\n"),
            ],
            1,
        ),
        (
            "b1-t1",
            vec![(
                "src/env.js",
                "export const server = typeof(window) === 'undefined';\n",
            )],
            0,
        ),
        (
            "b1-t2",
            vec![(
                "src/env.js",
                "export const server = typeof  window === 'undefined';\n",
            )],
            0,
        ),
        (
            "b1-newline",
            vec![(
                "src/env.js",
                "export const server = typeof\nwindow === 'undefined';\n",
            )],
            0,
        ),
        (
            "b1-bracket",
            vec![(
                "src/env.js",
                "export const server = import.meta.env['SSR'];\n",
            )],
            0,
        ),
        (
            "b1-t3",
            vec![(
                "src/env.js",
                "export const server = import.meta.env?.SSR;\n",
            )],
            0,
        ),
        (
            "b1-destructure",
            vec![(
                "src/env.js",
                "const { SSR } = import.meta.env;\nexport const server = SSR;\n",
            )],
            0,
        ),
        (
            "b1-localstorage",
            vec![(
                "src/env.js",
                "export const server = typeof localStorage === 'undefined';\n",
            )],
            0,
        ),
        (
            "b1-builddir",
            vec![
                ("src/env.js", "export { server } from './build/env.js';\n"),
                ("src/build/env.js", "export const server = false;\n"),
            ],
            0,
        ),
        (
            "b1-package",
            vec![
                ("src/env.js", "export { server } from 'env-pkg';\n"),
                ("node_modules/env-pkg/package.json", pkg),
            ],
            0,
        ),
        (
            "b1-imports",
            vec![
                ("package.json", imports),
                ("src/env.js", "export { server } from '#env';\n"),
            ],
            0,
        ),
        (
            "b1-define",
            vec![
                ("vite.config.js", &per_build),
                ("src/env.js", "export const server = __SERVER__;\n"),
            ],
            0,
        ),
        (
            "b1-caught",
            vec![(
                "src/env.js",
                "let found = false;\ntry { found = !!window; } catch {}\nexport const server = !found;\n",
            )],
            0,
        ),
    ];
    for (name, extra, expected) in cases {
        let mut files = vec![("src/Aria.jsx", ARIA)];
        files.extend(extra);
        let dir = attested_project(name, Some("solid({ ssr: true })"), &files);
        assert_eq!(rows(&dir), expected, "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    // Outside the root, and through a link the walk does not follow.
    let dir = attested_project(
        "b1-outside",
        Some("solid({ ssr: true })"),
        &[("src/Aria.jsx", ARIA)],
    );
    let shared = dir.with_extension("shared");
    let _ = std::fs::remove_dir_all(&shared);
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("env.js"), "export const server = false;\n").unwrap();
    let up = format!(
        "export {{ server }} from '../../{}/env.js';\n",
        shared.file_name().unwrap().to_str().unwrap()
    );
    std::fs::write(dir.join("src/env.js"), &up).unwrap();
    assert_eq!(rows(&dir), 0, "b1-outside");
    std::fs::remove_file(dir.join("src/env.js")).unwrap();
    std::os::unix::fs::symlink(shared.join("env.js"), dir.join("src/env.js")).unwrap();
    assert_eq!(rows(&dir), 0, "b1-symlink");
    std::fs::remove_file(dir.join("src/env.js")).unwrap();
    std::fs::write(dir.join("src/env.js"), "export const server = false;\n").unwrap();
    assert_eq!(rows(&dir), 1, "b1-outside-control");
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(shared).unwrap();
}

/// H1 in `--watch`, a directory's contents its events may not name (inotify never reports a
/// file written in a new directory before it watched it; a directory moved in is one event):
/// the watch reads what a directory created or moved in holds. `mkdir -p` with a second app's
/// config at once; a directory moved in, holding one and a component (loaded and checked);
/// a directory created with a `.gitignore` hiding it, written at once (nothing withdrawn);
/// the second app's directory removed.
#[test]
fn watch_reads_a_directory_created_or_moved_in() {
    let dir = attested_project("h1-watch-dirs", Some("solid()"), &[]);
    // The rule off, so "no problems" reads the rest whatever it holds.
    let watch = Watch::start(
        &dir,
        &[
            "--timings",
            "--rule",
            "solid/no-boolean-enumerated-attribute=off",
        ],
    );
    watch.started("solid/style-prop");
    std::fs::create_dir_all(dir.join("web/app")).unwrap();
    std::fs::write(dir.join("web/app/vite.config.ts"), "export default {};\n").unwrap();
    watch.until("App.jsx: no problems");
    std::fs::remove_dir_all(dir.join("web")).unwrap();
    let seen = watch.until("solid/style-prop");
    assert!(seen.last().unwrap().contains("App.jsx"), "{seen:#?}");
    // Moved in from beside the root: one event, for the directory.
    let staging = dir.with_extension("staging");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(staging.join("site/src")).unwrap();
    std::fs::write(staging.join("site/vite.config.ts"), "export default {};\n").unwrap();
    std::fs::write(staging.join("site/src/Other.jsx"), ATTESTED_APP).unwrap();
    std::fs::rename(staging.join("site"), dir.join("site")).unwrap();
    // The component moved in is loaded and checked: its batch's timings name it.
    let seen = watch.until_timing("site/src/Other.jsx");
    if !seen
        .iter()
        .any(|line| line.contains("App.jsx: no problems"))
    {
        watch.until("App.jsx: no problems");
    }
    std::fs::remove_dir_all(dir.join("site")).unwrap();
    let seen = watch.until("solid/style-prop");
    assert!(seen.last().unwrap().contains("App.jsx"), "{seen:#?}");
    // A second app hidden from the walk as it is created: nothing withdrawn before the edit
    // after it.
    std::fs::write(dir.join(".gitignore"), "web/\n").unwrap();
    std::fs::create_dir_all(dir.join("web")).unwrap();
    std::fs::write(dir.join("web/vite.config.ts"), "export default {};\n").unwrap();
    std::fs::write(
        dir.join("src/fns.js"),
        format!("{ATTESTED_FNS}export const more = 1;\n"),
    )
    .unwrap();
    let seen = watch.until_timing("src/fns.js");
    assert!(
        !seen
            .iter()
            .any(|line| line.contains("App.jsx: no problems")),
        "{seen:#?}"
    );
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
    let _ = std::fs::remove_dir_all(staging);
}

/// H1 in `--watch`: creating a second Vite app in the project withdraws what the root's
/// config proved, and removing it brings it back.
#[test]
fn watch_follows_a_second_vite_app() {
    let dir = attested_project("h1-watch", Some("solid()"), &[]);
    // The rule off, so "no problems" reads the rest whatever it holds.
    let watch = Watch::start(
        &dir,
        &["--rule", "solid/no-boolean-enumerated-attribute=off"],
    );
    let seen = watch.started("solid/style-prop");
    assert!(
        seen.iter().any(|line| line.contains("solid/style-prop")),
        "{seen:#?}"
    );
    std::fs::create_dir_all(dir.join("web")).unwrap();
    std::fs::write(dir.join("web/vite.config.ts"), "export default {};\n").unwrap();
    let seen = watch.until("App.jsx: no problems");
    assert!(
        !seen.iter().any(|line| line.contains("solid/style-prop")),
        "{seen:#?}"
    );
    std::fs::remove_file(dir.join("web/vite.config.ts")).unwrap();
    let seen = watch.until("solid/style-prop");
    assert!(seen.last().unwrap().contains("App.jsx"), "{seen:#?}");
    // An ignore file moves which configs the walk sees: one hiding the second app's.
    std::fs::write(dir.join("web/vite.config.ts"), "export default {};\n").unwrap();
    watch.until("App.jsx: no problems");
    std::fs::write(dir.join(".gitignore"), "web/\n").unwrap();
    let seen = watch.until("solid/style-prop");
    assert!(seen.last().unwrap().contains("App.jsx"), "{seen:#?}");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A server function reading `document`, in a project whose manifest is `manifest` and whose
/// `solid-check.json` is `config` (`solid/no-browser-globals-in-server-function`, #291).
fn dom_project(name: &str, manifest: &str, config: &str) -> PathBuf {
    layout(
        name,
        &[
            GIT,
            ("package.json", manifest),
            ("solid-check.json", config),
            (
                "src/a.js",
                "export const f = async () => {\n  \"use server\";\n  return document.title;\n};\n",
            ),
        ],
    )
}

const DOM_RULE: [&str; 3] = [
    "--rule",
    "solid/no-browser-globals-in-server-function=warn",
    "--no-cache",
];

/// The pass and a DOM-free server, both attested by the project.
const DOM_ATTESTED: &str =
    r#"{ "serverDirective": "use server", "render": { "serverInstallsDom": false } }"#;

const DOM_PLAIN: &str =
    r#"{ "name": "p", "type": "module", "dependencies": { "solid-js": "2.0.4" } }"#;

/// A DOM-free server is the project's word (#291): the rule reports where the project attests
/// it, is silent where it does not (whatever its manifests list), and where it does but a
/// manifest names a known DOM installer.
#[test]
fn a_dom_free_server_is_the_project_s_attestation() {
    let reports = |name: &str, manifest: &str, config: &str| {
        let dir = dom_project(name, manifest, config);
        let (_, out, _) = run(&dir, &DOM_RULE);
        std::fs::remove_dir_all(dir).unwrap();
        out.contains("src/a.js:3:10") && out.contains("no-browser-globals-in-server-function")
    };
    assert!(reports("dom-attested", DOM_PLAIN, DOM_ATTESTED));
    let unattested = r#"{ "serverDirective": "use server" }"#;
    assert!(!reports("dom-unattested", DOM_PLAIN, unattested));
    // No package a shim: still the project's word, not the manifests'.
    let bare = r#"{ "name": "p", "type": "module" }"#;
    assert!(!reports("dom-unattested-bare", bare, unattested));
    let jsdom = r#"{ "name": "p", "devDependencies": { "jsdom": "26" } }"#;
    assert!(!reports("dom-attested-jsdom", jsdom, DOM_ATTESTED));
    // The command line's `--render` attests it too.
    let dir = dom_project("dom-flag", DOM_PLAIN, unattested);
    let (_, out, _) = run(
        &dir,
        &[
            &DOM_RULE[..],
            &["--render", r#"{ "serverInstallsDom": false }"#],
        ]
        .concat(),
    );
    std::fs::remove_dir_all(dir).unwrap();
    assert!(out.contains("src/a.js:3:10"), "{out}");
}

/// `--watch` reads the attestation again: removing it silences the report, and a DOM installer
/// added to the manifest overrides it.
#[test]
fn watch_follows_the_dom_attestation() {
    let dir = dom_project("dom-watch", DOM_PLAIN, DOM_ATTESTED);
    let watch = Watch::start(&dir, &DOM_RULE[..2]);
    watch.started("no-browser-globals-in-server-function");
    watch.after(
        || {
            std::fs::write(
                dir.join("solid-check.json"),
                r#"{ "serverDirective": "use server" }"#,
            )
            .unwrap()
        },
        "src/a.js: no problems",
    );
    watch.after(
        || std::fs::write(dir.join("solid-check.json"), DOM_ATTESTED).unwrap(),
        "no-browser-globals-in-server-function",
    );
    watch.after(
        || {
            std::fs::write(
                dir.join("package.json"),
                r#"{ "name": "p", "devDependencies": { "happy-dom": "14" } }"#,
            )
            .unwrap()
        },
        "src/a.js: no problems",
    );
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// What the project's manifests say of its packages (lane A): a package whose manifest names
/// React's runtime and none of Solid's compiles its JSX with React's transform (a React site
/// beside a Solid app: synkopa's `site/redesign-react`), where `aria-checked={a === b}` prints
/// `"true"`/`"false"`: silent there, reported in the Solid package; and a VS Code extension's
/// manifest (`engines.vscode`): its webviews check no spelling, so `spellcheck={false}` changes
/// nothing.
#[test]
fn the_manifests_say_whose_jsx_and_which_browser() {
    let write = |dir: &Path, files: &[(&str, &str)]| {
        let _ = std::fs::remove_dir_all(dir);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    };
    let config = r#"{ "render": { "generate": "dom", "hydratable": false } }"#;
    // A component that destructures its props too (`solid/no-destructure`): every rule is
    // silent on a React package's module (the lane A delta: a React site in a Solid repo).
    let aria = "import { render } from \"@solidjs/web\";\nconst A = (p) => <button role=\"radio\" aria-checked={p.a === p.b}>x</button>;\nexport const B = ({ label }) => <b>{label}</b>;\nrender(() => <A a={1} b={2} />, document.getElementById(\"root\"));\n";
    let page = "<!doctype html><body><div id=\"root\"></div></body>\n";
    let dir = std::env::temp_dir().join(format!("solid-check-cli-{}-jsx", std::process::id()));
    write(
        &dir,
        &[
            // A repository: where TypeScript's programs end is known (the coverage gate).
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("solid-check.json", config),
            ("package.json", r#"{ "name": "root", "private": true }"#),
            ("index.html", page),
            // Solid 2 installed (the context's `.Provider` row: every copy exports `isEqual`).
            SOLID_2_MANIFEST,
            SOLID_2_MODULE,
            (
                "app/package.json",
                r#"{ "dependencies": { "solid-js": "2.0.4" } }"#,
            ),
            ("app/src/a.jsx", aria),
            (
                "site/package.json",
                r#"{ "dependencies": { "react": "19.0.0", "react-dom": "19.0.0" } }"#,
            ),
            ("site/src/a.jsx", aria),
            // Review lane-a F1: in the React package, a module with no JSX that imports Solid
            // is Solid's; one with JSX and a Solid import may be React's (solid-js as a state
            // library), with Solid's own JSX pragma too (review 8 B5: a pragma proves nothing
            // against a Babel plugin, and the packages do not tell Babel from React apart).
            (
                "site/src/pragma.jsx",
                "/** @jsxImportSource @solidjs/web */\nimport { render } from \"@solidjs/web\";\nconst A = (p) => <button role=\"radio\" aria-checked={p.a === p.b}>x</button>;\nexport const B = ({ label }) => <b>{label}</b>;\nrender(() => <A a={1} b={2} />, document.getElementById(\"root\"));\n",
            ),
            (
                "site/src/context.js",
                "import { createContext } from \"solid-js\";\nconst Theme = createContext();\nexport const App = () => Theme.Provider({ value: \"app\" });\n",
            ),
            (
                "site/src/state.jsx",
                "import { createSignal } from \"solid-js\";\nexport const A = (p) => <button role=\"radio\" aria-checked={p.a === p.b}>x</button>;\nexport const B = ({ label }) => <b>{label}</b>;\n",
            ),
            // React beside Solid: Solid's transform may compile it.
            (
                "mixed/package.json",
                r#"{ "dependencies": { "react": "19.0.0", "solid-js": "2.0.4" } }"#,
            ),
            ("mixed/src/a.jsx", aria),
        ],
    );
    let (_, stdout, stderr) = run(
        &dir,
        &[
            "--no-cache",
            "--rule",
            "solid/no-boolean-enumerated-attribute=error",
            "--rule",
            "solid/no-destructure=error",
            "--rule",
            "solid/removed-api=error",
            "--format",
            "json",
        ],
    );
    let reported: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_else(|_| {
        panic!("{stdout}\n{stderr}");
    });
    let removed: Vec<&str> = reported["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|file| {
            file["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|diagnostic| diagnostic["rule"] == "solid/removed-api")
        })
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(removed, ["site/src/context.js"], "{stdout}");
    let mut destructured: Vec<&str> = reported["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|file| {
            file["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|diagnostic| diagnostic["rule"] == "solid/no-destructure")
        })
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    destructured.sort_unstable();
    // Base floor (review 6): base reports the destructured props wherever they are; a
    // manifest naming React withholds only the reports base never made.
    assert_eq!(
        destructured,
        [
            "app/src/a.jsx",
            "mixed/src/a.jsx",
            "site/src/a.jsx",
            "site/src/pragma.jsx",
            "site/src/state.jsx"
        ],
        "{stdout}"
    );
    let mut paths: Vec<&str> = reported["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|file| {
            file["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|diagnostic| diagnostic["rule"] == "solid/no-boolean-enumerated-attribute")
        })
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    paths.sort_unstable();
    assert_eq!(paths, ["app/src/a.jsx", "mixed/src/a.jsx"], "{stdout}");

    let spellcheck = "import { render } from \"@solidjs/web\";\nconst A = () => <input spellcheck={false} />;\nrender(() => <A />, document.getElementById(\"root\"));\n";
    for (manifest, reported) in [
        (r#"{ "name": "app" }"#, 1),
        (
            r#"{ "name": "ext", "engines": { "vscode": "^1.90.0" } }"#,
            0,
        ),
    ] {
        let dir = std::env::temp_dir().join(format!(
            "solid-check-cli-{}-vscode-{reported}",
            std::process::id()
        ));
        write(
            &dir,
            &[
                (".git/HEAD", "ref: refs/heads/main\n"),
                ("solid-check.json", config),
                ("package.json", manifest),
                ("index.html", page),
                ("src/a.jsx", spellcheck),
            ],
        );
        let (_, stdout, _) = run(
            &dir,
            &[
                "--no-cache",
                "--no-packages",
                "--rule",
                "solid/no-boolean-enumerated-attribute=error",
                "--format",
                "json",
            ],
        );
        assert_eq!(
            stdout
                .matches("solid/no-boolean-enumerated-attribute")
                .count(),
            reported,
            "{manifest}: {stdout}"
        );
    }
}

/// The project facts read from the root (`Config::with_root_facts`: the spell checker, the
/// packages another JSX runtime owns, the pages and the marks around a mount point), case by case from the table
/// the compiler's binding is held to with `projectRoot`
/// (`packages/compiler/tests/host_facts_parity.rs`): the same reports from both hosts.
#[test]
fn root_facts_match_the_compilers_project_root() {
    let table: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            // The repository's, from this crate or from `tools/types`' build of this file.
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .map(|dir| dir.join("packages/compiler/tests/host_facts_parity.json"))
                .find(|table| table.is_file())
                .expect("the parity table"),
        )
        .unwrap(),
    )
    .unwrap();
    let rule = table["rule"].as_str().unwrap();
    for (index, case) in table["cases"].as_array().unwrap().iter().enumerate() {
        let name = case["name"].as_str().unwrap();
        let files: Vec<(String, String)> = case["files"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(path, text)| (path.clone(), text.as_str().unwrap().to_owned()))
            .collect();
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let dir = layout(&format!("root-facts-{index}"), &files);
        let (_, out, err) = run(&dir, &["--format", "json", "--no-cache"]);
        let value: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|_| panic!("{name}: {out}\n{err}"));
        let module = case["module"].as_str().unwrap();
        let reports: Vec<String> = value["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|file| file["path"] == module)
            .flat_map(|file| file["diagnostics"].as_array().unwrap())
            .filter(|diagnostic| diagnostic["rule"] == rule)
            .map(|diagnostic| format!("{}:{}", diagnostic["line"], diagnostic["column"]))
            .collect();
        let expected: Vec<&str> = case["withRoot"]
            .as_array()
            .unwrap()
            .iter()
            .map(|at| at.as_str().unwrap())
            .collect();
        assert_eq!(reports, expected, "{name}\n{out}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Review 5, `solid/no-accessor-as-prop` with the program scan: a function set as `title` is
/// reported unless code outside the element may write it after Solid does. B1: another
/// module's `ref` handing its element to a prop's function, which walks to the sibling
/// (destructured `nextElementSibling`). B2: the children handed to a component under another
/// prop. B3: the checked module's own import landing outside the root on project code. A
/// query of any id may reach any element (review 6).
#[test]
fn outside_writers_of_a_function_title() {
    const RULE: &str = "solid/no-accessor-as-prop";
    const PAGE: &str = "<!doctype html><div id=\"banner\"></div><div id=\"root\"></div><script type=\"module\" src=\"./src/App.jsx\"></script>\n";
    let case = |name: &str, root: &str, files: &[(&str, &str)]| {
        let mut all = vec![GIT, ("index.html", PAGE)];
        all.extend_from_slice(files);
        let dir = layout(name, &all);
        let (_, out, _) = run(&dir.join(root), &["--no-cache"]);
        std::fs::remove_dir_all(&dir).unwrap();
        out.contains(RULE)
    };
    const TITLE: &str = "<div id=\"label\" title={() => \"Save\"}>Save</div>";
    let app = |before: &str, jsx: &str| {
        format!(
            "// @ts-nocheck\nimport {{ render }} from '@solidjs/web';\n{before}\nrender(() => {jsx}, document.getElementById('root'));\n"
        )
    };
    // FN1 is withdrawn (review 6 B5 and its directive): a query may reach any element (ARIA
    // element reflection, an ancestor's style), whatever id it spells. Base is silent.
    let banner = app("document.getElementById('banner').title = 'Status';", TITLE);
    assert!(!case("r5-fn1", "", &[("src/App.jsx", &banner)]));
    let same = app("document.getElementById('label').title = 'Save';", TITLE);
    assert!(!case("r5-fn1-same", "", &[("src/App.jsx", &same)]));
    let walked = app(
        "document.getElementById('banner').nextElementSibling.title = 'Save';",
        TITLE,
    );
    assert!(!case("r5-fn1-walk", "", &[("src/App.jsx", &walked)]));
    // B1, and its control (the decorator's `ref` keeps its element).
    let decorated = app(
        "import { Decorator } from './Decorator.jsx';\nconst labelNext = (el) => queueMicrotask(() => { const { nextElementSibling } = el; nextElementSibling.title = 'Save'; });",
        &format!("<main><Decorator elementRef={{labelNext}} />{TITLE}</main>"),
    );
    let forwarding = "// @ts-nocheck\nexport const Decorator = (props) => {\n  const forward = (el) => props.elementRef(el);\n  return <span ref={forward} />;\n};\n";
    assert!(!case(
        "r5-b1",
        "",
        &[
            ("src/App.jsx", &decorated),
            ("src/Decorator.jsx", forwarding)
        ]
    ));
    let plain = app(
        "import { Decorator } from './Decorator.jsx';",
        &format!("<main><Decorator />{TITLE}</main>"),
    );
    let keeping = "// @ts-nocheck\nlet span;\nexport const Decorator = () => <span ref={(el) => (span = el)} onClick={() => span.focus()} />;\n";
    assert!(case(
        "r5-b1-control",
        "",
        &[("src/App.jsx", &plain), ("src/Decorator.jsx", keeping)]
    ));
    // B2, and the children inserted in place.
    let labeler = |handed: &str| {
        app(
            &format!(
                "import {{ untrack }} from 'solid-js';\nfunction Labeler(props) {{ const target = untrack(() => props.target); target.title = 'Save'; return target; }}\nconst Card = (props) => <section>{{props.children}}</section>;\nconst Layout = (props) => {handed};"
            ),
            &format!("<Layout>{TITLE}</Layout>"),
        )
    };
    assert!(!case(
        "r5-b2",
        "",
        &[(
            "src/App.jsx",
            &labeler("<Labeler target={props.children} />")
        )]
    ));
    // The control holds no `Labeler`, but children handed to a local component are placed
    // where it chooses, which the mounts do not follow (review 7 B7: a new report needs its
    // element proven placed; the local children passthrough is a listed follow-up): silent too.
    let card = app(
        "const Card = (props) => <section>{props.children}</section>;\nconst Layout = (props) => <Card>{props.children}</Card>;",
        &format!("<Layout>{TITLE}</Layout>"),
    );
    assert!(!case("r5-b2-control", "", &[("src/App.jsx", &card)]));
    // B3: the root is `app/`; the import lands beside it, on project code.
    let outside = app("import { label } from '../../shared.js';\nlabel();", TITLE);
    let shared = "export function label() { queueMicrotask(() => { document.getElementById('label').title = 'Save'; }); }\n";
    assert!(!case(
        "r5-b3",
        "app",
        &[
            ("app/index.html", PAGE),
            ("app/src/App.jsx", &outside),
            ("shared.js", shared)
        ]
    ));
    let inside = app("", TITLE);
    assert!(case(
        "r5-b3-control",
        "app",
        &[
            ("app/index.html", PAGE),
            ("app/src/App.jsx", &inside),
            ("shared.js", shared)
        ]
    ));
}

/// A minimal installed `@solidjs/web` 2.0.4 (the review 6 probes'): its entry exports what the
/// probes import, and no server-function helper (`valid-use-server`'s namespace rows).
const SOLID_WEB_MANIFEST: (&str, &str) = (
    "node_modules/@solidjs/web/package.json",
    r#"{ "name": "@solidjs/web", "version": "2.0.4", "type": "module", "exports": { ".": "./dist/web.js" } }"#,
);
const SOLID_WEB_MODULE: (&str, &str) = (
    "node_modules/@solidjs/web/dist/web.js",
    "export function render() {}\nexport function hydrate() {}\nexport const isServer = false;\nexport function Portal() {}\nexport function Dynamic() {}\n",
);

/// Review 6's probes (`tests/review6.json`, from the reviewer's generator, each a project
/// with the page `#banner`/`#root`, hydration off): the seven rules' rows on this branch. The
/// blockers' lost reports (B1, B2, B3, B7, B8) are base's rows exactly (checked against the
/// base binary at 7a2402433: the base floor); the new reports' false positives (B4, B5, B6,
/// B11's page writer) are gone; B9's `only={label}` is reported (ordinary JavaScript: no
/// `toString` replaced); B10's rows say what Solid 2 lacks and `provider-dead` is silent.
/// A `pad` entry grows a file to that many bytes with a comment (an oversized file, unread).
#[test]
fn review_6_probes() {
    // B1 (a disjoint write, a read, an unread file, a foreign `ref`), B2 (a literal spread, a
    // `ref`, an unknown spread), B3 (JSX whitespace), B7 (a nested React manifest), B8 (an
    // unknown SSR font attribute).
    const BASE_FLOOR: [&str; 17] = [
        "accessor-disjoint-query",
        "autocorrect-editable-disjoint",
        "event-unrelated-query",
        "readonly-id-query",
        "unread-unrelated-source",
        "autocorrect-foreign-ref",
        "three-disjoint-reports",
        "event-literal-spread",
        "event-ref",
        "accessor-ref",
        "accessor-unknown-spread",
        "accessor-text-gate",
        "accessor-text-gate-tab",
        "react-package-autocorrect",
        "react-package-event",
        "react-package-style",
        "nesting-unrelated-font",
    ];
    let probes: serde_json::Value = serde_json::from_str(include_str!("review6.json")).unwrap();
    let rules = [
        "style-prop",
        "no-boolean-enumerated-attribute",
        "event-handlers",
        "no-accessor-as-prop",
        "removed-api",
        "valid-use-server",
        "validate-jsx-nesting",
    ];
    let mut wrong = Vec::new();
    for (name, probe) in probes.as_object().unwrap() {
        let mut files: Vec<(String, String)> = probe["files"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(path, text)| (path.clone(), text.as_str().unwrap().to_owned()))
            .collect();
        for (path, size) in probe["pad"].as_object().unwrap() {
            let size = size.as_u64().unwrap() as usize;
            let file = files.iter_mut().find(|(file, _)| file == path).unwrap();
            let body = size - file.1.len() - 4;
            file.1 = format!("{}/*{}*/", file.1, " ".repeat(body));
            assert_eq!(file.1.len(), size);
        }
        let mut all: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        all.extend([
            GIT,
            SOLID_2_MANIFEST,
            SOLID_2_MODULE,
            SOLID_WEB_MANIFEST,
            SOLID_WEB_MODULE,
        ]);
        let dir = layout(&format!("r6-{name}"), &all);
        let mut args = vec!["--no-cache", "--format", "json"];
        let flags: Vec<String> = rules
            .iter()
            .map(|rule| format!("solid/{rule}=warn"))
            .collect();
        for flag in &flags {
            args.extend(["--rule", flag.as_str()]);
        }
        let (_, out, err) = run(&dir, &args);
        let json: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|_| panic!("{name}: {out}\n{err}"));
        let mut rows: Vec<String> = json["files"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|file| {
                file["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|diagnostic| {
                        format!(
                            "{}:{} {}",
                            file["path"].as_str().unwrap(),
                            diagnostic["line"],
                            diagnostic["rule"]
                                .as_str()
                                .unwrap()
                                .trim_start_matches("solid/")
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        rows.sort();
        let expected: Vec<String> = probe["expected"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row.as_str().unwrap().to_owned())
            .collect();
        if rows != expected {
            wrong.push(format!("{name}: {rows:?} != {expected:?}"));
        }
        // The base floor: the lost-report probes give base's rows (recorded from the base
        // binary), every one of them.
        if BASE_FLOOR.contains(&name.as_str()) && serde_json::json!(rows) != probe["base"] {
            wrong.push(format!(
                "{name} (base floor): {rows:?} != {}",
                probe["base"]
            ));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Review 7's probes (`tests/review7.json`, from the reviewer's fixtures, each a project in
/// `app/` with the page's `#root`, hydration off, and `outside` files beside it: the writer an
/// import outside the root loads, `{OUTSIDE}` naming their directory): the seven rules' rows on
/// this branch. `base` is the base binary's (7a2402433) on the same layout. Every probe gives
/// base's rows (the floor, and no new report on the blockers B1, B3, B4, B5, B7, B8, B9, B11)
/// but the listed ones: proven replacements the review accepted (a literal spread's key, a
/// nullish key), the owner's out-of-premise rulings (B2's `const undefined`, B6's prototype
/// setter, B10's serialized function source), reports the review accepted (`aria-hidden={true}`,
/// a missing callee, a dead directive string, a branch a build runs) and the positive controls
/// (`control-…`), each a new report the fixes keep (`control-accessor-prop-title`: a reflecting
/// `prop:` is a proven later writer, silent on both).
#[test]
fn review_7_probes() {
    const NOT_BASE: [&str; 14] = [
        "base-accessor-undefined-spread",
        "base-event-nonfolded-literal",
        "base-event-shadow-undefined",
        "new-accessor-ref-arrow-native-setter",
        "new-accessor-ref-native-setter",
        "new-aria-aria-hidden-true",
        "new-event-ordinary-attribute",
        "provider-arg-throws",
        "provider-direct",
        "provider-wrong-build",
        "server-arg-throws",
        "server-dead-directive",
        "server-direct",
        "server-wrong-build",
    ];
    let probes: serde_json::Value = serde_json::from_str(include_str!("review7.json")).unwrap();
    let rules = [
        "style-prop",
        "no-boolean-enumerated-attribute",
        "event-handlers",
        "no-accessor-as-prop",
        "removed-api",
        "valid-use-server",
        "validate-jsx-nesting",
    ];
    let mut wrong = Vec::new();
    let mut controls = 0;
    for (name, probe) in probes.as_object().unwrap() {
        let top =
            std::env::temp_dir().join(format!("solid-check-cli-{}-r7-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let outside = top.to_str().unwrap().to_owned();
        let mut files: Vec<(String, String)> = [
            GIT,
            SOLID_2_MANIFEST,
            SOLID_2_MODULE,
            SOLID_WEB_MANIFEST,
            SOLID_WEB_MODULE,
        ]
        .iter()
        .map(|(path, text)| (format!("app/{path}"), (*text).to_owned()))
        .collect();
        for (key, prefix) in [("files", "app/"), ("outside", "")] {
            for (path, text) in probe[key].as_object().unwrap() {
                files.push((
                    format!("{prefix}{path}"),
                    text.as_str().unwrap().replace("{OUTSIDE}", &outside),
                ));
            }
        }
        for (path, text) in &files {
            let path = top.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let mut args = vec!["--no-cache", "--format", "json"];
        let flags: Vec<String> = rules
            .iter()
            .map(|rule| format!("solid/{rule}=warn"))
            .collect();
        for flag in &flags {
            args.extend(["--rule", flag.as_str()]);
        }
        let (_, out, err) = run(&top.join("app"), &args);
        let json: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|_| panic!("{name}: {out}\n{err}"));
        let mut rows: Vec<String> = json["files"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|file| {
                file["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|diagnostic| {
                        format!(
                            "{}:{} {}",
                            file["path"].as_str().unwrap(),
                            diagnostic["line"],
                            diagnostic["rule"]
                                .as_str()
                                .unwrap()
                                .trim_start_matches("solid/")
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        rows.sort();
        if serde_json::json!(rows) != probe["expected"] {
            wrong.push(format!("{name}: {rows:?} != {}", probe["expected"]));
        }
        let control = name.starts_with("control-");
        controls += usize::from(control && probe["expected"] != probe["base"]);
        if !control
            && !NOT_BASE.contains(&name.as_str())
            && serde_json::json!(rows) != probe["base"]
        {
            wrong.push(format!("{name} (base): {rows:?} != {}", probe["base"]));
        }
        std::fs::remove_dir_all(top).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The positive controls report what base did not (the gates are not vacuous).
    assert_eq!(controls, 7);
}

/// Review 8's probes (`tests/review8.json`: the reviewer's fixtures and the leads of the earlier
/// attempt's evidence, `lead-…`, each a project in `app/` with the page's `#root`, hydration
/// off, and the Babel plugins and page writer beside it). `base` is the base binary's
/// (7a2402433) on the same layout. Every probe gives base's rows (B1: `prop:`/case on SVG and
/// MathML elements; B2: two spellings of a non-delegated event; B3: a Babel config; B4: JSX
/// never returned by `&&`/`||`/`??`, a `Switch`'s later `Match` and `fallback`; B5: Babel and
/// the nesting `<input>`, a Solid pragma, a git-ignored `.babelrc`; B6: an import landing on no
/// file yet; the leads: an extensionless import, a `node_modules`-relative one, an import map,
/// an `onerror` string in JSX or a spread, forced markup, a spread on `Show`, `prop:outerText`
/// above, `.map` of an empty array) but the listed ones: proven replacements (an HTML
/// element's reflecting `prop:title`, a later literal spread key, a nullish key), the owner's
/// out-of-premise rulings (a replaced `toString`, an own `map` on an array) and the positive
/// controls, each a new report the fixes keep. The `r9-…` probes are review 9's: where a server
/// may print the markup (`render.generate` not known `"dom"`), a `prop:` write or another
/// spelling of the name is no proof of replacement (the server drops one and prints the other
/// beside it), so base's report stands. The `r10-…` probes are review 10's, each run in a
/// client-only build, a server's and a server's hydrated (`@solidjs/web` 2.0.4 skips
/// `setAttribute` while hydrating but applies a `prop:`): `generate: "dom"` with `hydratable`
/// not known `false` keeps base's report for another spelling (B3); a `prop:` or another
/// spelling in any case, before or after, keeps a new report out where a server may print the
/// markup (B1, B2); a `javascript:` URL in JSX, a spread or the page is code that may write any
/// attribute (B4). The `r11-…` probes are review 11's: a key repeated in one object literal
/// keeps its first place with its last value (F1); a string spelling a `javascript:` URL
/// anywhere is page code (F2), but an inert one as a URL's whole value (N1). The `r12-…`
/// probes are review 12's: the scheme starting a JS string is code whatever follows (A1); an
/// inert value is exempt only as a JSX attribute's or a literal spread key's (A2); a template's
/// escapes and a JSX string's references are decoded; an `undefined` or an accessor under a
/// new key of a delegated slot is no proof (G1); a non-`null` `__proto__` makes a spread
/// unknown (G2). The `r13-…` probes are review 13's: a search method's argument is exempt only
/// as the bare scheme (S1); an inert URL handed to a component may be joined to code (A2'); a
/// native element's JSX string is its whole value (F2r'); a delegated slot keeps another key's
/// binding past an `undefined`, which supersedes only its own key (G1').
#[test]
fn review_8_probes() {
    const NOT_BASE: [&str; 53] = [
        "a3n-event-null-spread",
        "d1-nesting-input",
        "d2c-adds-control",
        "lead-accessor-control",
        "lead-aria-control",
        "lead-coercion-accessor",
        "lead-coercion-event",
        "lead-event-control",
        "lead-floor-accessor-spread-setchildren",
        "lead-floor-event-distinct-listeners-null-spread",
        "lead-map-own-method-accessor",
        "lead-map-own-method-aria",
        "lead-map-own-method-event",
        "lead-nesting-input-duplicates",
        "lead-nesting-input-visible",
        // Review 9 B1: proven replacements only where no server prints the markup
        // (`generate: "dom"`) or where a same-key merge or duplicate attribute decides.
        "r9-case-c5",
        "r9-casessr-c5",
        "r9-dup-ssr",
        "r9-ev-ssr-3",
        "r9-s4-dom-only-prop",
        // Review 10: a `prop:` applies while hydrating; a same-key merge decides on the server;
        // the new report where nothing else writes the name, and in a client-only build where
        // the later-placed spelling is what the element keeps.
        "r10-h2-domhyd-prop",
        "r10-s5-ssr-case-c5",
        "r10-s6-ssr-null-same",
        "r10-t1c-upper-fn-alone",
        "r10-t2d-earlier-spelling-dom",
        // Review 11: a client-only build's proven case replacement; a repeated key in one
        // literal keeps its first place and takes the last value (F1: base's `onClick` report
        // stands, the discarded `"x"`'s goes); the new reports where no other writer may
        // write the name (an inert `javascript:void(0)` link is none: N1).
        "r11-b1-dom-case",
        "r11-j0-control",
        "r11-j8-void0",
        "r11-r4-static-after-unk",
        "r11-r5-dup-static-around-unk",
        "r11-r5d-dup-static-around-dom",
        "r11-r6-deleg-dupkey-unk",
        "r11-r6d-deleg-dupkey-dom",
        "r11-r6n-deleg-later-null",
        "r11-r8c-nested-later-dom",
        "r11-u2-unk-later",
        // Review 12: a nested or `const` key that moves the last writer (a correct drop); the
        // new reports an inert link, a sanitizer's search string, a markup-escaped `&`, or a
        // literal spread do not withhold.
        "r12-c0-void0-control",
        "r12-e3-entity-expr",
        "r12-k0-control",
        "r12-k2-sanitizer",
        "r12-k2c-sanitizer-regex",
        "r12-m1-nested-mid-unk",
        "r12-m2-const-mid-unk",
        "r12-pp1c-spread-control-dom",
        // Review 13: `null` across keys clears a delegated slot; the gains a search for the bare
        // scheme, prose holding the word, and an escaped `&` do not withhold.
        "r13-a6-aria-ctl",
        "r13-e7-amp-double-svgset",
        "r13-g1n-cross-null-dom",
        "r13-g1n-cross-null-unk",
        "r13-g3-static-cross-undef-dom",
        "r13-k3-page-meta-prose",
        "r13-k4-jsx-title-prose",
        "r13-s4-method-scheme-only-ref",
        "r13-s5-string-replace-control",
    ];
    // New reports the fixes keep: the gates are not vacuous.
    const CONTROLS: [&str; 27] = [
        "d1-nesting-input",
        "d2c-adds-control",
        "lead-accessor-control",
        "lead-aria-control",
        "lead-event-control",
        "lead-nesting-input-duplicates",
        "lead-nesting-input-visible",
        "r10-t1c-upper-fn-alone",
        "r10-t2d-earlier-spelling-dom",
        "r11-j0-control",
        "r11-j8-void0",
        "r11-r4-static-after-unk",
        "r11-r5-dup-static-around-unk",
        "r11-r5d-dup-static-around-dom",
        "r11-u2-unk-later",
        "r12-c0-void0-control",
        "r12-e3-entity-expr",
        "r12-k0-control",
        "r12-k2-sanitizer",
        "r12-k2c-sanitizer-regex",
        "r12-pp1c-spread-control-dom",
        "r13-a6-aria-ctl",
        "r13-e7-amp-double-svgset",
        "r13-k3-page-meta-prose",
        "r13-k4-jsx-title-prose",
        "r13-s4-method-scheme-only-ref",
        "r13-s5-string-replace-control",
    ];
    let probes: serde_json::Value = serde_json::from_str(include_str!("review8.json")).unwrap();
    let rules = [
        "style-prop",
        "no-boolean-enumerated-attribute",
        "event-handlers",
        "no-accessor-as-prop",
        "removed-api",
        "valid-use-server",
        "validate-jsx-nesting",
    ];
    let outside = [
        (
            "outside-writer.js",
            "addEventListener(\"load\", () => { document.getElementById(\"label\").title = \"Save\"; });",
        ),
        (
            "remove-forced-title.cjs",
            "module.exports = () => ({visitor:{JSXAttribute(p){if(p.node.name.type === \"JSXNamespacedName\" && p.node.name.namespace.name === \"prop\") p.remove();}}});",
        ),
        (
            "hide-input.cjs",
            "module.exports = ({types:t}) => ({visitor:{JSXElement(p) {\n  if (p.node.openingElement.name.name !== \"table\") return;\n  const wrap = (name, children) => t.jsxElement(\n    t.jsxOpeningElement(t.jsxIdentifier(name), [], false),\n    t.jsxClosingElement(t.jsxIdentifier(name)), children\n  );\n  p.node.children = [wrap(\"tbody\", [wrap(\"tr\", [wrap(\"td\", p.node.children)])])];\n}}});\n",
        ),
        (
            "aria.cjs",
            "module.exports = ({types:t}) => ({visitor:{JSXAttribute(p) { if (p.node.name.name === \"aria-pressed\") p.node.value = t.stringLiteral(\"true\"); }}});",
        ),
    ];
    let mut wrong = Vec::new();
    for (name, probe) in probes.as_object().unwrap() {
        let top =
            std::env::temp_dir().join(format!("solid-check-cli-{}-r8-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let mut files: Vec<(String, String)> = [
            GIT,
            SOLID_2_MANIFEST,
            SOLID_2_MODULE,
            SOLID_WEB_MANIFEST,
            SOLID_WEB_MODULE,
        ]
        .iter()
        .map(|(path, text)| (format!("app/{path}"), (*text).to_owned()))
        .collect();
        for (path, text) in probe["files"].as_object().unwrap() {
            files.push((format!("app/{path}"), text.as_str().unwrap().to_owned()));
        }
        for (path, text) in outside {
            files.push((path.to_owned(), text.to_owned()));
        }
        for (path, text) in &files {
            let path = top.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let mut args = vec!["--no-cache", "--format", "json"];
        let flags: Vec<String> = rules
            .iter()
            .map(|rule| format!("solid/{rule}=warn"))
            .collect();
        for flag in &flags {
            args.extend(["--rule", flag.as_str()]);
        }
        let (_, out, err) = run(&top.join("app"), &args);
        let json: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|_| panic!("{name}: {out}\n{err}"));
        let mut rows: Vec<String> = json["files"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|file| {
                file["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|diagnostic| {
                        format!(
                            "{}:{} {}",
                            file["path"].as_str().unwrap(),
                            diagnostic["line"],
                            diagnostic["rule"]
                                .as_str()
                                .unwrap()
                                .trim_start_matches("solid/")
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        rows.sort();
        if serde_json::json!(rows) != probe["expected"] {
            wrong.push(format!("{name}: {rows:?} != {}", probe["expected"]));
        }
        if !NOT_BASE.contains(&name.as_str()) && serde_json::json!(rows) != probe["base"] {
            wrong.push(format!("{name} (base): {rows:?} != {}", probe["base"]));
        }
        if CONTROLS.contains(&name.as_str()) && probe["expected"] == probe["base"] {
            wrong.push(format!("{name}: a control that reports nothing new"));
        }
        std::fs::remove_dir_all(top).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
