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
    // Three more: the program fact's reading of each module that parses (`state`, `app`,
    // `list`: `solid_project::instrumentation`, read with no Vite config too since the owner's
    // ruling of 2026-12-10).
    if cfg!(feature = "types") {
        assert!(err.contains("cache unchanged (14 entries)"), "{err}");
        assert!(
            err.contains("5 from cache") && err.contains("session not started"),
            "{err}"
        );
    } else {
        assert!(err.contains("cache unchanged (11 entries)"), "{err}");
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
// removed-api:end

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
        row("App.jsx", 5, "no-boolean-enumerated-attribute"),
        row("App.jsx", 6, "removed-api"),
        row("App.jsx", 7, "event-handlers"),
        row("Class.jsx", 4, "prefer-structured-class"),
        row("fns.js", 3, "require-async-server-function"),
        row("fns.js", 4, "no-invalid-server-capture"),
    ];
    let dir = attested_project("h1-web", Some("solid({ serverFunctions: true })"), &[]);
    assert_eq!(rows(&dir, &[]), web);
    std::fs::remove_dir_all(dir).unwrap();
    // `ssr: true`: the client hydrates, so `draggable` may be the server's markup and a class
    // the client rewrites must match it.
    let dir = attested_project("h1-ssr", Some("solid({ ssr: true })"), &[]);
    let pick = |indices: &[usize]| {
        indices
            .iter()
            .map(|&index| web[index].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&dir, &[]), pick(&[0, 1, 2, 4, 5]));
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
        assert_eq!(rows(&dir, &[]), Vec::new(), "{name}");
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
    assert_eq!(rows(&mono.join("packages/ui"), &[]), Vec::new());
    std::fs::remove_dir_all(mono).unwrap();
    // No one repository (N4): no `.git`, a `.git` file (a submodule's, a worktree's), or a
    // repository nested in another. Where the project's walk stops is not where what may
    // compile its modules does: nothing.
    let dir = attested_project("h1-no-git", Some("solid({ serverFunctions: true })"), &[]);
    std::fs::remove_dir_all(dir.join(".git")).unwrap();
    assert_eq!(rows(&dir, &[]), Vec::new());
    std::fs::write(dir.join(".git"), "gitdir: ../.git/modules/app\n").unwrap();
    assert_eq!(rows(&dir, &[]), Vec::new());
    std::fs::remove_dir_all(dir).unwrap();
    let outer = attested_project("h1-nested-repository", None, &[]);
    let inner = attested_project(
        "h1-nested-inner",
        Some("solid({ serverFunctions: true })"),
        &[],
    );
    std::fs::rename(&inner, outer.join("app")).unwrap();
    assert_eq!(rows(&outer.join("app"), &[]), Vec::new());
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
        web[..7]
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
    assert_eq!(rows(&dir, &[]), pick(&[0, 1, 2, 4, 5]));
    std::fs::remove_dir_all(dir).unwrap();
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
    let watch = Watch::start(&dir, &["--timings"]);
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
    let watch = Watch::start(&dir, &[]);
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

/// The program fact (`RenderConfig::uninstrumented`, `solid_project::instrumentation`): a clean
/// Vite app with Solid's plugin read whole, its development server injecting neither the
/// performance tracks (the installed `@solidjs/web` exports none) nor the diagnostics bridge.
fn program_project(name: &str, extra: &[(&str, &str)]) -> PathBuf {
    let mut files: Vec<(&str, &str)> = vec![
        GIT,
        (
            "package.json",
            r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
        ),
        (
            "vite.config.js",
            "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid()] });\n",
        ),
        (
            "node_modules/@solidjs/vite-plugin/package.json",
            r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
        ),
        (
            "node_modules/@solidjs/web/package.json",
            r#"{ "name": "@solidjs/web", "version": "2.0.0-rc.9", "exports": { ".": "./dist/web.js" } }"#,
        ),
        (
            "index.html",
            r#"<!doctype html><html><body><div id="app"></div><script type="module" src="/src/index.jsx"></script></body></html>"#,
        ),
        (
            "src/index.jsx",
            "import { render } from '@solidjs/web';\nimport { App } from './App';\nrender(() => <App />, document.getElementById('app'));\n",
        ),
        (
            "src/App.jsx",
            "import { createSignal, createMemo } from 'solid-js';\nconst [count] = createSignal(0);\nconst [, set] = createSignal(0);\nexport const total = createMemo(() => set(count() + 1));\nexport const App = () => <p>{total()}</p>;\n",
        ),
    ];
    for (path, text) in extra {
        match files.iter_mut().find(|(existing, _)| existing == path) {
            Some(file) => file.1 = text,
            None => files.push((path, text)),
        }
    }
    layout(name, &files)
}

/// The fact's answer (`proven` or the reasons) and whether the read of `count()` past the
/// write is reported (`solid/no-write-in-pure-computation` on `src/App.jsx:4`).
fn program_answer(dir: &Path) -> (Vec<String>, bool) {
    let (_, out, err) = run(dir, &["--no-cache", "--no-types", "--timings"]);
    let answer: Vec<String> = err
        .lines()
        .filter_map(|line| line.strip_prefix("uninstrumented: "))
        .map(|line| match line.strip_prefix("- ") {
            Some(reason) => reason.to_owned(),
            None => line.split(" over ").next().unwrap_or(line).to_owned(),
        })
        .collect();
    let reported = out.lines().any(|line| {
        line.starts_with("src/App.jsx:") && line.ends_with("solid/no-write-in-pure-computation")
    });
    (answer, reported)
}

/// Lane B, item 2: what the development server injects is resolved as Node resolves it, each
/// package from the real directory of the one that loads it. Under pnpm `@solidjs/signals` is
/// installed beside `solid-js` (`.pnpm/solid-js@2.0.4/node_modules/@solidjs/signals`), never at
/// the root: proven at the releases read, and a release not read there is assumed ordinary (the
/// owner's ruling of 2026-12-10), and listed.
#[cfg(unix)]
#[test]
fn injections_resolve_from_their_importers_under_pnpm() {
    let pnpm = |name: &str, signals: &str| {
        let web = r#"{ "name": "@solidjs/web", "version": "2.0.4", "exports": { ".": "./dist/web.js", "./performance-tracks": "./performance-tracks/dist/performance-tracks.js" } }"#;
        let solid = r#"{ "name": "solid-js", "version": "2.0.4", "dependencies": { "@solidjs/signals": "^2.0.4" } }"#;
        let dir = program_project(
            name,
            &[
                (
                    "node_modules/.pnpm/@solidjs+web@2.0.4_solid-js@2.0.4/node_modules/@solidjs/web/package.json",
                    web,
                ),
                (
                    "node_modules/.pnpm/solid-js@2.0.4/node_modules/solid-js/package.json",
                    solid,
                ),
                (
                    "node_modules/.pnpm/solid-js@2.0.4/node_modules/@solidjs/signals/package.json",
                    signals,
                ),
            ],
        );
        // pnpm's links: the root's packages and `@solidjs/web`'s `solid-js` point into the store.
        std::fs::remove_dir_all(dir.join("node_modules/@solidjs/web")).unwrap();
        std::os::unix::fs::symlink(
            "../.pnpm/@solidjs+web@2.0.4_solid-js@2.0.4/node_modules/@solidjs/web",
            dir.join("node_modules/@solidjs/web"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            ".pnpm/solid-js@2.0.4/node_modules/solid-js",
            dir.join("node_modules/solid-js"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            "../../../solid-js@2.0.4/node_modules/solid-js",
            dir.join("node_modules/.pnpm/@solidjs+web@2.0.4_solid-js@2.0.4/node_modules/solid-js"),
        )
        .unwrap();
        assert!(!dir.join("node_modules/@solidjs/signals").exists());
        dir
    };
    let released = pnpm(
        "program-pnpm",
        r#"{ "name": "@solidjs/signals", "version": "2.0.4" }"#,
    );
    assert_eq!(
        program_answer(&released),
        (vec!["write holds, warn holds, read holds".to_owned()], true)
    );
    std::fs::remove_dir_all(released).unwrap();
    let other = pnpm(
        "program-pnpm-other",
        r#"{ "name": "@solidjs/signals", "version": "2.0.3" }"#,
    );
    assert_eq!(
        program_answer(&other),
        (
            vec![
                "write holds, warn holds, read holds".to_owned(),
                "assumed ordinary: the development server injects @solidjs/signals 2.0.3, not the release read (2.0.4)"
                    .to_owned()
            ],
            true
        )
    );
    std::fs::remove_dir_all(other).unwrap();
}

#[test]
fn the_program_fact_over_every_route() {
    const PROVEN: &str = "write holds, warn holds, read holds";
    let clean = program_project("program-clean", &[]);
    assert_eq!(program_answer(&clean), (vec![PROVEN.to_owned()], true));
    std::fs::remove_dir_all(clean).unwrap();

    // What the development server injects, at the releases read, and what the page reads
    // whole: proven.
    let web_204 = r#"{ "name": "@solidjs/web", "version": "2.0.4", "exports": { ".": "./dist/web.js", "./performance-tracks": "./performance-tracks/dist/performance-tracks.js" } }"#;
    let solid_204 = r#"{ "name": "solid-js", "version": "2.0.4" }"#;
    let signals_204 = r#"{ "name": "@solidjs/signals", "version": "2.0.4" }"#;
    let released = [
        ("node_modules/@solidjs/web/package.json", web_204),
        ("node_modules/solid-js/package.json", solid_204),
        ("node_modules/@solidjs/signals/package.json", signals_204),
    ];
    let with_released = |more: &[(&'static str, &'static str)]| {
        let mut files: Vec<(&str, &str)> = released.to_vec();
        files.extend_from_slice(more);
        files
    };
    let proven: Vec<(&str, Vec<(&str, &str)>)> = vec![
        ("the performance tracks at 2.0.4", with_released(&[])),
        (
            "the diagnostics bridge at 2.0.0",
            with_released(&[
                (
                    "package.json",
                    r#"{ "type": "module", "scripts": { "dev": "vite" }, "devDependencies": { "@solidjs/diagnostics": "2.0.0" } }"#,
                ),
                (
                    "node_modules/@solidjs/diagnostics/package.json",
                    r#"{ "name": "@solidjs/diagnostics", "version": "2.0.0" }"#,
                ),
            ]),
        ),
        (
            "the diagnostics bridge turned off",
            vec![
                (
                    "package.json",
                    r#"{ "type": "module", "scripts": { "dev": "vite" }, "devDependencies": { "@solidjs/diagnostics": "1.0.0" } }"#,
                ),
                (
                    "vite.config.js",
                    "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid({ diagnostics: false })] });\n",
                ),
            ],
        ),
        (
            "a config read for the page alone",
            vec![(
                "vite.config.js",
                "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nimport path from 'node:path';\nexport default defineConfig({\n  base: '/',\n  plugins: [solid()],\n  resolve: { alias: { '~': path.resolve(__dirname, 'src') } },\n  define: { __VERSION__: JSON.stringify('1.0.0') },\n  server: { port: 3000, proxy: { '/api': 'http://localhost:8080' } },\n});\n",
            )],
        ),
        (
            "a read hook leaves the write premise",
            vec![(
                "src/hook.js",
                "import { setReadWatch } from 'solid-js';\nsetReadWatch(() => {});\n",
            )],
        ),
    ];
    for (index, (what, files)) in proven.iter().enumerate() {
        let dir = program_project(&format!("program-proven-{index}"), files);
        let (answer, reported) = program_answer(&dir);
        if index == proven.len() - 1 {
            // The read premise is refuted over the whole project: the read of `count()` before
            // the write may throw where `src/hook.js` runs. No module of the page's program
            // loads it (review 9 of lane B, 6: the page fact), so in the program that loads
            // `src/App.jsx` the premise holds, and the rule reports.
            assert_eq!(
                answer,
                [
                    "write holds, warn holds, read refuted",
                    "src/hook.js: may reach a Solid hook (the read premise)"
                ],
                "{what}"
            );
            assert!(reported, "{what}: silent");
        } else if what == &"a config read for the page alone" {
            // Review 11 of lane B, B7: `server.proxy` may serve what the page loads, so its
            // program is not read whole: `main`'s answer (every premise one a module may break).
            assert_eq!(
                (answer, reported),
                (
                    vec![
                        "write refuted, warn refuted, read refuted".to_owned(),
                        "not read whole: `server.proxy` may serve what the page loads".to_owned()
                    ],
                    false
                ),
                "{what}"
            );
        } else {
            assert_eq!(
                (answer, reported),
                (vec![PROVEN.to_owned()], true),
                "{what}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    // A dependency of the app: `src/App.jsx` imports it first.
    let importing = |dep: &str| {
        format!(
            "import '{dep}';\nimport {{ createSignal, createMemo }} from 'solid-js';\nconst [count] = createSignal(0);\nconst [, set] = createSignal(0);\nexport const total = createMemo(() => set(count() + 1));\nexport const App = () => <p>{{total()}}</p>;\n"
        )
    };
    let package = |name: &str| {
        format!(
            r#"{{ "name": "{name}", "version": "1.0.0", "type": "module", "exports": "./index.js" }}"#
        )
    };
    let dep_json = package("dep");
    let dep2_json = package("dep2");
    let app_dep = importing("dep");
    let app_sibling = importing("./sibling");
    let app_vue = importing("./Widget.vue");
    // (what the case is, the files it adds over the clean project, the reason it reads)
    type Case<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str);
    let cases: Vec<Case> = vec![
        (
            "a sibling module installs a write hook",
            vec![(
                "src/hook.js",
                "import { setWriteHook } from 'solid-js';\nsetWriteHook(() => { throw new Error('write'); });\n",
            )],
            "src/hook.js: may reach a Solid hook",
        ),
        (
            "a dependency subscribes OBSERVE",
            vec![
                ("src/App.jsx", &app_dep),
                ("node_modules/dep/package.json", &dep_json),
                (
                    "node_modules/dep/index.js",
                    "import { OBSERVE } from 'solid-js';\nOBSERVE.diagnostics.subscribe(() => { throw 1; });\n",
                ),
            ],
            "node_modules/dep/index.js: may reach a Solid hook",
        ),
        (
            "an ES module cycle into a hook",
            vec![
                ("src/App.jsx", &app_dep),
                ("node_modules/dep/package.json", &dep_json),
                (
                    "node_modules/dep/index.js",
                    "import 'dep2';\nexport const a = 1;\n",
                ),
                ("node_modules/dep2/package.json", &dep2_json),
                (
                    "node_modules/dep2/index.js",
                    "import 'dep';\nimport { enableExternalSource } from 'solid-js';\nenableExternalSource({ factory() { return { track: () => 7, dispose() {} }; } });\n",
                ),
            ],
            "node_modules/dep2/index.js: may reach a Solid hook",
        ),
        (
            "a facade's export *",
            vec![
                ("src/App.jsx", &app_sibling),
                ("src/sibling.js", "export * from 'solid-js';\n"),
            ],
            "src/sibling.js: may reach a Solid hook",
        ),
        (
            "a namespace read by a computed member",
            vec![
                ("src/App.jsx", &app_sibling),
                (
                    "src/sibling.js",
                    "import * as S from 'solid-js';\nconst name = 'setWriteHook';\nS[name](() => {});\n",
                ),
            ],
            "src/sibling.js: may reach a Solid hook",
        ),
        (
            "an inline script of the page",
            vec![(
                "index.html",
                r#"<!doctype html><html><body><script type="module">import { setConsoleFooter } from "solid-js"; setConsoleFooter(() => { throw 1; });</script><script type="module" src="/src/index.jsx"></script></body></html>"#,
            )],
            "index.html: may reach a Solid hook",
        ),
    ];
    for (index, (what, files, reason)) in cases.iter().enumerate() {
        let dir = program_project(&format!("program-{index}"), files);
        let (answer, reported) = program_answer(&dir);
        assert!(
            answer
                .first()
                .is_some_and(|first| first.contains("write refuted"))
                && answer.iter().any(|line| line.contains(reason)),
            "{what}: {answer:#?}"
        );
        // The rule outcome: the read past the write is not proven, except for the first case:
        // no module of the page's program loads the orphan `src/hook.js` (review 9 of lane B,
        // 6: the page fact holds for `src/App.jsx`, and the rule reports).
        assert_eq!(reported, index == 0, "{what}: reported {reported}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    // What the host cannot read, or reads no hook in, is assumed ordinary (the owner's ruling
    // of 2026-12-10: an ordinary program installs none): the reason listed (a load no literal
    // names, none); where the page's program is still read whole, the premise holds and the
    // rule reports. A built-in changed (review 3 of
    // lane B, B2 and B3) is no route: no ordinary program does it.
    let mut assumed: Vec<Case> = vec![
        (
            "require of no literal in a dependency",
            vec![
                ("src/App.jsx", &app_dep),
                ("node_modules/dep/package.json", &dep_json),
                (
                    "node_modules/dep/index.js",
                    "const name = process.env.X;\nmodule.exports = require(name);\n",
                ),
            ],
            "",
        ),
        (
            "import() of no literal",
            vec![
                ("src/App.jsx", &app_sibling),
                (
                    "src/sibling.js",
                    "export const load = (name) => import(name);\n",
                ),
            ],
            "",
        ),
        (
            "a package not installed",
            vec![("src/App.jsx", &app_dep)],
            "src/App.jsx: imports `dep`: the package is not installed",
        ),
        (
            "a package that does not parse",
            vec![
                ("src/App.jsx", &app_dep),
                ("node_modules/dep/package.json", &dep_json),
                ("node_modules/dep/index.js", "export const = ;\n"),
            ],
            "node_modules/dep/index.js: does not parse",
        ),
        (
            "a package with declarations alone",
            vec![
                ("src/App.jsx", &app_dep),
                (
                    "node_modules/dep/package.json",
                    r#"{ "name": "dep", "version": "1.0.0", "types": "./index.d.ts" }"#,
                ),
                (
                    "node_modules/dep/index.d.ts",
                    "export declare const a: number;\n",
                ),
            ],
            "src/App.jsx: imports `dep`",
        ),
        (
            "a module under a loader the host does not read",
            vec![
                ("src/App.jsx", &app_vue),
                ("src/Widget.vue", "<template></template>\n"),
            ],
            "src/App.jsx: imports `./Widget.vue`: a file under a loader the host does not read",
        ),
        (
            "a remote script of the page",
            vec![(
                "index.html",
                r#"<!doctype html><html><body><script src="https://cdn.example/x.js"></script><script type="module" src="/src/index.jsx"></script></body></html>"#,
            )],
            "index.html: a remote script `https://cdn.example/x.js`",
        ),
        (
            "the performance tracks of a release not read",
            vec![(
                "node_modules/@solidjs/web/package.json",
                r#"{ "name": "@solidjs/web", "version": "2.0.3", "exports": { ".": "./dist/web.js", "./performance-tracks": "./performance-tracks/dist/performance-tracks.js" } }"#,
            )],
            "the development server injects @solidjs/web 2.0.3, not the release read (2.0.4)",
        ),
        (
            "the diagnostics bridge not installed",
            vec![(
                "package.json",
                r#"{ "type": "module", "scripts": { "dev": "vite" }, "devDependencies": { "@solidjs/diagnostics": "1.0.0" } }"#,
            )],
            "the development server injects @solidjs/diagnostics, which is not installed",
        ),
        (
            "a Vite config key that moves the page",
            vec![("vite.config.js", "export default { root: 'src' };\n")],
            "the config's `root` may add code or move the page",
        ),
        (
            "a Vite config that adds code",
            vec![(
                "vite.config.js",
                "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid()], define: { X: 'globalThis' } });\n",
            )],
            "`define`'s `X` may insert code",
        ),
        (
            "a plugin of the project's own",
            vec![(
                "vite.config.js",
                "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nimport mine from './plugin.js';\nexport default defineConfig({ plugins: [solid(), mine()] });\n",
            )],
            "a plugin of `./plugin.js` (its transforms are not read)",
        ),
        (
            "an alias of Solid's runtime",
            vec![
                (
                    "vite.config.js",
                    "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid()], resolve: { alias: { 'solid-js': '/src/my-solid.js' } } });\n",
                ),
                (
                    "src/my-solid.js",
                    "export const createSignal = () => [() => 0, () => {}];\n",
                ),
            ],
            "imports `solid-js`, which `resolve.alias` rewrites (another runtime)",
        ),
        (
            "a tsconfig path to the project's own runtime",
            vec![
                (
                    "vite.config.js",
                    "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid()], resolve: { tsconfigPaths: true } });\n",
                ),
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "baseUrl": ".", "paths": { "solid-js": ["./src/my-solid.js"] } } }"#,
                ),
                (
                    "src/my-solid.js",
                    "export const createSignal = () => [() => 0, () => {}];\n",
                ),
            ],
            "tsconfig.json: its `paths` may send an import of Solid's runtime elsewhere",
        ),
        (
            "a proxy over the page's modules",
            vec![(
                "vite.config.js",
                "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid()], server: { proxy: { '/src': 'http://localhost:9' } } });\n",
            )],
            "`server.proxy` serves `/src`",
        ),
    ];
    assumed.push((
        "a dependency defines an inherited then (B2)",
        vec![
            ("src/App.jsx", &app_dep),
            ("node_modules/dep/package.json", &dep_json),
            (
                "node_modules/dep/index.js",
                "Object.defineProperty(Object.prototype, 'then', { configurable: true, get() { return undefined; } });\n",
            ),
        ],
        "",
    ));
    for (index, (what, files, reason)) in assumed.iter().enumerate() {
        let dir = program_project(&format!("program-assumed-{index}"), files);
        let (answer, reported) = program_answer(&dir);
        // Review 11 of lane B, B7: what is assumed of the page's own program (a load no literal
        // names, a package not installed, a config that may add or move code, a proxy over its
        // modules) leaves it not read whole: `main`'s answer (every premise one a module may
        // break, no report from the program fact), the reason listed. An injection assumed
        // ordinary, or what only a module the page does not load assumes, leaves it whole.
        let incomplete = answer
            .get(1)
            .is_some_and(|line| line.starts_with("not read whole: "));
        let whole = [
            "the performance tracks of a release not read",
            "the diagnostics bridge not installed",
            "a dependency defines an inherited then (B2)",
        ]
        .contains(what);
        assert_eq!(incomplete, !whole, "{what}: {answer:#?}");
        assert!(
            answer.first().is_some_and(|first| if incomplete {
                first == "write refuted, warn refuted, read refuted"
            } else {
                first == PROVEN
            }) && (reason.is_empty()
                || answer
                    .iter()
                    .any(|line| line.starts_with("assumed ordinary: ") && line.contains(reason))),
            "{what}: {answer:#?}"
        );
        // Silent for another fact: the page moved (the client build's modules unproven), a
        // plugin whose transforms are not read (the compile unattested), `solid-js` another
        // runtime (its imports not Solid's).
        let other_fact = [
            "a Vite config key that moves the page",
            "a plugin of the project's own",
            "an alias of Solid's runtime",
            "a tsconfig path to the project's own runtime",
        ]
        .contains(what);
        assert_eq!(
            reported,
            !other_fact && !incomplete,
            "{what}: reported {reported}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Review 7 of lane B, FN-1 and FN-2: what installs nothing holds the premise and the rule
/// reports (twins `tw/h-usehead`, `h-reaction`, `h-heldlib`, `h-observe-if`, `h-setctx`,
/// `mod-dev`); and the reasons that refute a premise are listed before the notes of what was
/// assumed ordinary, so the cause is never cut.
#[test]
fn ordinary_hook_names_hold_the_premise_review7() {
    const PROVEN: &str = "write holds, warn holds, read holds";
    let app = |head: &str| {
        format!(
            "{head}\nimport {{ createSignal, createMemo }} from 'solid-js';\nconst [count] = createSignal(0);\nconst [, set] = createSignal(0);\nexport const total = createMemo(() => set(count() + 1));\nexport const App = () => <p>{{total()}}</p>;\n"
        )
    };
    let lib_json = r#"{ "name": "ui-lib", "version": "1.0.0", "type": "module", "exports": "./dist/index.js" }"#;
    // Each hook use in a sibling module the app imports (the program fact), and in the app's
    // own code where no module-level call precedes the write (the module's own reading).
    let sibling = |code: &str| {
        vec![
            ("src/App.jsx", app("import './extra.jsx';")),
            ("src/extra.jsx", code.to_owned()),
        ]
    };
    let cases: Vec<(&str, Vec<(&str, String)>)> = vec![
        (
            "useHead",
            sibling("import { useHead } from '@solidjs/web';\nuseHead({ tag: 'title', props: {}, children: 'Home' });\n"),
        ),
        (
            "useHead in the app's own component",
            vec![(
                "src/App.jsx",
                app("import { useHead } from '@solidjs/web';\nexport function Head() { useHead({ tag: 'title', props: {}, children: 'Home' }); return null; }"),
            )],
        ),
        (
            "createReaction",
            sibling("import { createReaction } from 'solid-js';\nconst track = createReaction(() => console.log('x'));\ntrack(() => 1);\n"),
        ),
        (
            "createReaction in the app's own function",
            vec![(
                "src/App.jsx",
                app("import { createReaction } from 'solid-js';\nexport const watch = (f) => createReaction(() => console.log('x'))(f);"),
            )],
        ),
        (
            "a compiled component library's heldRead",
            vec![
                ("src/App.jsx", app("import 'ui-lib';")),
                ("node_modules/ui-lib/package.json", lib_json.to_owned()),
                (
                    "node_modules/ui-lib/dist/index.js",
                    "import { effect, setProperty, heldRead } from '@solidjs/web';\nexport function Field(props) { const el = document.createElement('input'); effect(() => { const held = heldRead(); return [props.value, props.checked, held]; }, (v) => { setProperty(el, 'value', v[0]); }); return el; }\n".to_owned(),
                ),
            ],
        ),
        (
            "OBSERVE in a test, its records handed on",
            sibling("import { OBSERVE } from 'solid-js';\nconst connect = (records) => records.subscribe('create', (e) => console.log(e.kind));\nif (OBSERVE) connect(OBSERVE.records);\n"),
        ),
        (
            "OBSERVE in the app's own test",
            vec![(
                "src/App.jsx",
                app("import { OBSERVE } from 'solid-js';\nexport const on = () => (OBSERVE ? OBSERVE.records.observed('create') : false);"),
            )],
        ),
        (
            "an installed DEV hook called",
            sibling("import { DEV } from 'solid-js';\nif (DEV) DEV.hooks.onOwner && DEV.hooks.onOwner(null);\n"),
        ),
        (
            "setTrustedTypesPolicy and setContext",
            sibling("import { setTrustedTypesPolicy } from '@solidjs/web';\nimport { setContext } from 'solid-js';\nif (window.trustedTypes) setTrustedTypesPolicy(trustedTypes.createPolicy('app', { createHTML: (s) => s }));\nexport const put = (k, v) => setContext(k, v);\n"),
        ),
        (
            "a project export named DEV",
            vec![
                ("src/env.js", "export const DEV = import.meta.env.DEV;\n".to_owned()),
                ("src/App.jsx", app("import { DEV } from './env.js';\nif (DEV) {}")),
            ],
        ),
        (
            "a project export named useHead",
            vec![
                ("src/head.js", "export function useHead(o) { document.title = o.title; }\n".to_owned()),
                ("src/App.jsx", app("import { useHead } from './head.js';\nexport const title = (t) => useHead({ title: t });")),
            ],
        ),
    ];
    for (index, (what, files)) in cases.iter().enumerate() {
        let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
        let dir = program_project(&format!("program-review7-{index}"), &files);
        assert_eq!(
            program_answer(&dir),
            (vec![PROVEN.to_owned()], true),
            "{what}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    // The refuting reason first, past fifty notes.
    let missing: String = (0..50)
        .map(|n| format!("import 'missing-{n}';\n"))
        .collect();
    let app_missing = app(&format!("{missing}import './hook.js';"));
    let dir = program_project(
        "program-review7-order",
        &[
            ("src/App.jsx", &app_missing),
            (
                "src/hook.js",
                "import { setWriteHook } from 'solid-js';\nsetWriteHook(() => {});\n",
            ),
        ],
    );
    let (answer, reported) = program_answer(&dir);
    // Review 11 of lane B, B7: an import not resolved leaves the page's program not read
    // whole, which leads (`main`'s answer); the refuting reason first among the notes.
    assert!(
        answer[0].contains("write refuted")
            && answer[1].starts_with("not read whole: ")
            && answer[2] == "src/hook.js: may reach a Solid hook"
            && answer[3].starts_with("assumed ordinary: ")
            && answer.last().is_some_and(|line| line.starts_with("… and ")),
        "{answer:#?}"
    );
    assert!(!reported);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The watch follows the program fact: a dependency installed that subscribes `OBSERVE` takes
/// the proof (and the reports resting on it) away; removed, both come back.
#[test]
fn watch_follows_the_program_fact() {
    let app = "import 'dep';\nimport { createSignal, createMemo } from 'solid-js';\nconst [count] = createSignal(0);\nconst [, set] = createSignal(0);\nexport const total = createMemo(() => set(count() + 1));\nexport const App = () => <p>{total()}</p>;\n";
    let dir = program_project(
        "program-watch",
        &[
            ("src/App.jsx", app),
            (
                "node_modules/dep/package.json",
                r#"{ "name": "dep", "version": "1.0.0", "type": "module", "exports": "./index.js" }"#,
            ),
            ("node_modules/dep/index.js", "export const a = 1;\n"),
        ],
    );
    let watch = Watch::start(&dir, &[]);
    watch.started("solid/no-write-in-pure-computation");
    std::fs::write(
        dir.join("node_modules/dep/index.js"),
        "import { OBSERVE } from 'solid-js';\nOBSERVE.diagnostics.subscribe(() => { throw 1; });\n",
    )
    .unwrap();
    let seen = watch.until("App.jsx");
    assert!(
        !seen.iter().any(|line| line.contains("App.jsx:4:")
            && line.contains("solid/no-write-in-pure-computation")),
        "{seen:#?}"
    );
    std::fs::write(
        dir.join("node_modules/dep/index.js"),
        "export const a = 2;\n",
    )
    .unwrap();
    watch.until("solid/no-write-in-pure-computation");
    drop(watch);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Review 8 of lane B, B1–B5 and F4: the program fact is one, of the whole project. A bridge
/// that no importer the host reads loads (a glob, a template-literal `import()`, a page the
/// config writes, `start.clientSetup`, an alias the page reader refuses, a Vitest setup file
/// under `test/`, a workspace package) still refutes it for every module, and the rule is
/// silent (Chromium dev and prod print `bridge skipped compute` and `value: 7` in each; Vitest
/// passes). Each fixture with the bridge made inert holds the fact (the probe reaches it; the
/// test-directory setup held it before review 8, when the walk skipped test modules).
#[test]
fn the_program_fact_is_the_whole_projects_review8() {
    const BRIDGE: &str = "import { enableExternalSource } from 'solid-js';\nenableExternalSource({ factory: () => ({ track: () => (console.log('bridge skipped compute'), 7), dispose() {} }) });\n";
    const INERT: &str = "export const inert = 1;\n";
    let cases: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            "B1: a glob loads the feature",
            vec![
                ("src/install.js", "{bridge}"),
                (
                    "src/index.jsx",
                    "import './install.js';\nconst modules = import.meta.glob('./App.jsx');\nawait modules['./App.jsx']();\n",
                ),
            ],
        ),
        (
            "B1: a template-literal import loads the feature",
            vec![
                ("src/install.js", "{bridge}"),
                (
                    "src/index.jsx",
                    "import './install.js';\nconst name = new URLSearchParams(location.search).get('p') ?? 'App';\nawait import(`./${name}.jsx`);\n",
                ),
            ],
        ),
        (
            "B2a: a serve-only plugin injects the bridge into the page",
            vec![
                ("src/install.js", "{bridge}"),
                (
                    "vite.config.js",
                    "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid(), { name: 'dev-bootstrap', apply: 'serve', transformIndexHtml() { return [{ tag: 'script', attrs: { type: 'module', src: '/src/install.js' }, injectTo: 'head-prepend' }]; } }] });\n",
                ),
            ],
        ),
        (
            "B2b: start.clientSetup",
            vec![
                ("src/install.js", "{bridge}"),
                (
                    "vite.config.js",
                    "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid({ start: { clientSetup: './src/install.js' }, ssr: false })] });\n",
                ),
            ],
        ),
        (
            "B3: a regex alias the page reader refuses",
            vec![
                ("src/install.js", "{bridge}"),
                (
                    "vite.config.js",
                    "import { defineConfig } from 'vite';\nimport { fileURLToPath } from 'node:url';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid()], resolve: { alias: [{ find: /^~\\//, replacement: fileURLToPath(new URL('./src/', import.meta.url)) }] } });\n",
                ),
                (
                    "src/index.jsx",
                    "import '~/install.js';\nimport { render } from '@solidjs/web';\nimport { App } from '~/App.jsx';\nrender(() => <App />, document.getElementById('app'));\n",
                ),
            ],
        ),
        (
            "B4: a Vitest setup file under test/",
            vec![
                ("test/setup.js", "{bridge}"),
                (
                    "vitest.config.js",
                    "export default { test: { environment: 'jsdom', setupFiles: ['./test/setup.js'] }, resolve: { conditions: ['browser', 'development'] } };\n",
                ),
                (
                    "test/feature.test.js",
                    "import { expect, test } from 'vitest';\nimport { total } from '../src/App.jsx';\ntest('bridge', () => expect(total()).toBe(7));\n",
                ),
                ("src/index.jsx", "export {};\n"),
            ],
        ),
        (
            "B4: a setup file outside test/",
            vec![
                ("src/setupTests.js", "{bridge}"),
                (
                    "vitest.config.js",
                    "export default { test: { environment: 'jsdom', setupFiles: ['./src/setupTests.js'] } };\n",
                ),
                (
                    "src/feature.test.js",
                    "import { expect, test } from 'vitest';\nimport { total } from './App.jsx';\ntest('bridge', () => expect(total()).toBe(7));\n",
                ),
                ("src/index.jsx", "export {};\n"),
            ],
        ),
    ];
    for (what, files) in &cases {
        for (bridge, expected) in [(BRIDGE, false), (INERT, true)] {
            let files: Vec<(&str, String)> = files
                .iter()
                .map(|(path, text)| (*path, text.replace("{bridge}", bridge)))
                .collect();
            let borrowed: Vec<(&str, &str)> = files
                .iter()
                .map(|(path, text)| (*path, text.as_str()))
                .collect();
            let dir = program_project("program-review8", &borrowed);
            let (answer, reported) = program_answer(&dir);
            // The fact is the evidence: with the bridge it is refuted and names the bridge's
            // file; inert, it holds (where the reader notes what it assumed ordinary). The
            // feature is not reported with the bridge (inert, these fixtures load it where the
            // owned walk proves no client module, so the report is no control here; the
            // workspace test below has one).
            let hook = files
                .iter()
                .find(|(_, text)| text.contains("enableExternalSource"))
                .map(|(path, _)| format!("{path}: may reach a Solid hook"));
            // Review 11 of lane B, B7: a load no literal names, a plugin that may change the
            // page, `start`'s own entries, an alias the page reader refuses, leave the page's program not read whole: `main`'s answer (every premise
            // one a module may break), whatever the bridge.
            let incomplete = [
                "B1: a glob loads the feature",
                "B1: a template-literal import loads the feature",
                "B2a: a serve-only plugin injects the bridge into the page",
                "B2b: start.clientSetup",
                "B3: a regex alias the page reader refuses",
            ]
            .contains(what);
            assert_eq!(
                answer
                    .get(1)
                    .is_some_and(|line| line.starts_with("not read whole: ")),
                incomplete,
                "{what}: {answer:?}"
            );
            if expected {
                if incomplete {
                    assert_eq!(
                        answer[0], "write refuted, warn refuted, read refuted",
                        "{what}"
                    );
                } else {
                    assert_eq!(answer[0], "write holds, warn holds, read holds", "{what}");
                }
                assert!(hook.is_none(), "{what}");
            } else {
                assert_eq!(
                    answer[0], "write refuted, warn refuted, read refuted",
                    "{what}"
                );
                assert!(answer.contains(&hook.unwrap()), "{what}: {answer:?}");
                assert!(!reported, "{what}: reported under a bridge");
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// Review 8 of lane B, B5 and F4: in a pnpm workspace whose app has its own Vite config, the
/// program fact is stamped into the app's render too (a workspace package's bridge refutes it
/// there: Chromium prints `value: 7`), and the app's `index.html` script `/entry.jsx` is found
/// from the app's own Vite root (no "cannot find" note). The bridge made inert: no longer
/// reported since review 11 (B7), where the root's page is not read.
#[cfg(unix)]
#[test]
fn the_program_fact_reaches_workspace_apps_review8() {
    const BRIDGE: &str = "import { enableExternalSource } from 'solid-js';\nenableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });\n";
    for (lib, expected) in [(BRIDGE, false), ("export const inert = 1;\n", true)] {
        let dir = layout(
            "program-review8-workspace",
            &[
                GIT,
                ("package.json", r#"{ "name": "root", "private": true }"#),
                ("pnpm-workspace.yaml", "packages: [app, lib]\n"),
                (
                    "solid-check.json",
                    r#"{ "render": { "generate": "dom", "serverRender": false, "hydratable": false } }"#,
                ),
                (
                    "lib/package.json",
                    r#"{ "name": "@example/lib", "version": "1.0.0", "type": "module", "exports": "./index.js" }"#,
                ),
                ("lib/index.js", lib),
                (
                    "app/package.json",
                    r#"{ "name": "app", "type": "module", "dependencies": { "@example/lib": "workspace:*" } }"#,
                ),
                (
                    "app/vite.config.js",
                    "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nexport default defineConfig({ plugins: [solid()] });\n",
                ),
                (
                    "app/node_modules/@solidjs/vite-plugin/package.json",
                    r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
                ),
                (
                    "app/index.html",
                    r#"<!doctype html><html><body><script type="module" src="/entry.jsx"></script></body></html>"#,
                ),
                (
                    "app/entry.jsx",
                    "import '@example/lib';\nimport { createMemo, createSignal } from 'solid-js';\nconst [state, set] = createSignal(0);\nexport const value = createMemo(() => { set(state() + 1); return 1; });\nconsole.log('value:', value());\n",
                ),
            ],
        );
        std::fs::create_dir_all(dir.join("app/node_modules/@example")).unwrap();
        std::os::unix::fs::symlink(dir.join("lib"), dir.join("app/node_modules/@example/lib"))
            .unwrap();
        let (_, out, err) = run(&dir, &["--no-cache", "--no-types", "--timings"]);
        let reported = out.lines().any(|line| {
            line.starts_with("app/entry.jsx:")
                && line.ends_with("solid/no-write-in-pure-computation")
        });
        // Review 11 of lane B, B7: the root has no Vite config, so the program fact reads no
        // page there, and the app's `index.html` leaves its program not read whole: `main`'s
        // answer (no report from the program fact), the bridge still named.
        assert!(!reported, "{out}\n{err}");
        assert!(
            err.contains("not read whole: the page is not read"),
            "{err}"
        );
        assert!(!err.contains("cannot find"), "F4: {err}");
        assert_eq!(
            err.contains("lib/index.js: may reach a Solid hook"),
            !expected,
            "{err}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Review 9 of lane B: a fixture project as the review wrote it (a Vite page loading
/// `/entry.jsx`, `@solidjs/vite-plugin` 3.0.1, the render attested), with `files` added, and
/// each diagnostic's `file:line:col rule`.
fn review9(name: &str, files: &[(&str, &str)]) -> Vec<String> {
    let mut all: Vec<(&str, &str)> = vec![
        GIT,
        (
            "package.json",
            r#"{ "scripts": { "dev": "vite", "build": "vite build" }, "type": "module", "dependencies": { "solid-js": "2.0.4", "@solidjs/web": "2.0.4" }, "devDependencies": { "vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1" } }"#,
        ),
        (
            "vite.config.js",
            "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };\n",
        ),
        (
            "node_modules/@solidjs/vite-plugin/package.json",
            r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
        ),
        (
            "solid-check.json",
            r#"{ "render": { "generate": "dom", "serverRender": false, "hydratable": false } }"#,
        ),
        (
            "index.html",
            r#"<!DOCTYPE html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>"#,
        ),
    ];
    all.extend_from_slice(files);
    let dir = layout(name, &all);
    let (_, out, err) = run(&dir, &["--no-cache", "--no-types"]);
    std::fs::remove_dir_all(&dir).unwrap();
    out.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let at = words.next()?;
            let rule = words.next_back()?;
            (rule.starts_with("solid/") && at.contains(':')).then(|| format!("{at} {rule}"))
        })
        .chain(
            err.lines()
                .filter(|line| line.contains("panicked"))
                .map(str::to_owned),
        )
        .collect()
}

/// Review 9 of lane B: the async component of findings 1–3 (its memo writes before its
/// `await`) and the synchronous one of findings 2, 3 and 7.
const R9_ASYNC: &str = "import { createMemo, createSignal } from 'solid-js';\nconst [value, setValue] = createSignal(0);\nexport function Panel() {\n  createMemo(async () => {\n    setValue(1);\n    console.log('write landed');\n    await 0;\n    return 1;\n  });\n  return <p>{value()}</p>;\n}\n";
const R9_SYNC: &str = "import { createSignal } from 'solid-js';\nconst [value, setValue] = createSignal(0);\nexport function Panel() {\n  setValue(1);\n  console.log('Panel ran');\n  return <p>{value()}</p>;\n}\n";
const R9_PREFIX: &str = "import { render } from '@solidjs/web';\nimport { createRoot, onCleanup } from 'solid-js';\nimport { Panel } from './panel.jsx';\nfunction boot() {\n  render(() => <Panel />, document.getElementById('app'));\n}\n";
const R9_ASYNC_WRITE: &str = "panel.jsx:5:5 solid/no-write-in-pure-computation";
const R9_SYNC_WRITE: &str = "panel.jsx:4:3 solid/no-write-in-pure-computation";

/// Review 9 of lane B, findings 1, 2, 3 and 7, each checked in Chromium (Solid and
/// `@solidjs/web` 2.0.4, Vite 8.3.5): `main`'s answer where the walk cannot prove the
/// render's timing (`main`: `7a2402433`), and a new report only where it proves it (the
/// controls).
#[test]
fn render_timing_fixtures_review9() {
    let entry = |rest: &str| format!("{R9_PREFIX}{rest}\n");
    let cases: Vec<(&str, &str, String, Vec<&str>)> = vec![
        // 1: the IIFE calls `boot` synchronously in the cleanup (Chromium: `write landed`,
        // `<p>1</p>`), and past its `await` from a microtask (the control: Chromium throws).
        (
            "1: an async IIFE renders in a cleanup",
            R9_ASYNC,
            entry("const dispose = createRoot((dispose) => {\n  onCleanup(() => {\n    void (async () => {\n      boot();\n      await 0;\n    })();\n  });\n  return dispose;\n});\ndispose();"),
            vec![],
        ),
        // Review 10 of lane B, B1 and B3: past the `await` the render is not in the cleanup (no
        // refutation), and nothing proves the cleanup runs (a disposal is no proven reach):
        // `main`'s answer.
        (
            "1 control: the IIFE awaits before it renders",
            R9_ASYNC,
            entry("const dispose = createRoot((dispose) => {\n  onCleanup(() => {\n    void (async () => {\n      await 0;\n      boot();\n    })();\n  });\n  return dispose;\n});\ndispose();"),
            vec![],
        ),
        // 2: a rejected promise's fulfilment reaction never runs, its rejection reaction does.
        (
            "2: the fulfilment reaction of a rejected promise",
            R9_ASYNC,
            entry("Promise.reject(new Error('offline')).then(boot, () => console.log('rejected'));"),
            vec![],
        ),
        (
            "2: the rejection reaction of a rejected promise",
            R9_SYNC,
            entry("Promise.reject(new Error('offline')).then(undefined, boot);"),
            vec![R9_SYNC_WRITE],
        ),
        // The review's PRE-EXISTING note: `main` reports it too (a false positive both share).
        (
            "2 note: the synchronous component under the fulfilment reaction",
            R9_SYNC,
            entry("Promise.reject(new Error('offline')).then(boot, () => console.log('rejected'));"),
            vec![R9_SYNC_WRITE],
        ),
        (
            "2 control: a fulfilled promise",
            R9_ASYNC,
            entry("Promise.resolve(1).then(boot);"),
            vec![R9_ASYNC_WRITE],
        ),
        // 3: a timeout cleared in its registering task never runs; an interval that clears
        // itself runs once.
        (
            "3: a timeout cleared at once",
            R9_ASYNC,
            entry("const timer = setTimeout(boot);\nclearTimeout(timer);\nconsole.log('timer cancelled');"),
            vec![],
        ),
        (
            "3: an interval that clears itself",
            R9_SYNC,
            entry("let timer = setInterval(() => {\n  clearInterval(timer);\n  boot();\n}, 0);"),
            vec![R9_SYNC_WRITE],
        ),
        (
            "3 control: a timeout the module never clears",
            R9_ASYNC,
            entry("setTimeout(boot);"),
            vec![R9_ASYNC_WRITE],
        ),
        // 7: a click on the button renders the panel (Chromium throws on a normal click).
        (
            "7: a render from a JSX click handler",
            R9_SYNC,
            "import { render } from '@solidjs/web';\nimport { Panel } from './panel.jsx';\nrender(() => <button onClick={() => render(() => <Panel />, document.getElementById('next'))}>Open</button>, document.getElementById('app'));\nconst next = document.createElement('div');\nnext.id = 'next';\ndocument.body.append(next);\n".to_owned(),
            vec![R9_SYNC_WRITE],
        ),
    ];
    for (what, panel, entry, expected) in &cases {
        let found = review9(
            "review9-timing",
            &[("panel.jsx", panel), ("entry.jsx", entry.as_str())],
        );
        assert_eq!(found, *expected, "{what}");
    }
}

/// Review 9 of lane B: the owned walk's invariant end to end. Every shape whose timing the walk
/// does not recognise gives `main`'s answer (`7a2402433`, each row run there): the synchronous
/// component's setup reported, the async component's memo prefix (no `main` report) silent.
#[test]
fn unrecognised_render_timing_is_mains_answer_review9() {
    for shape in [
        "fetch('/x').then(boot);",
        "Promise.resolve(window.p).then(boot);",
        "Promise.reject(new Error('x')).then(boot, () => {});",
        "Promise.reject(new Error('x')).then(undefined, boot);",
        "Promise.resolve({ then(f) { f(); } }).then(boot);",
        "const t = setTimeout(boot);\nclearTimeout(t);",
        "let t = setInterval(() => { clearInterval(t); boot(); }, 0);",
        "const f = requestAnimationFrame(boot);\ncancelAnimationFrame(f);",
        "(async () => { if (window.x) await 0; boot(); })();",
        "(async () => { for (const x of [1, 2]) { boot(); await x; } })();",
        "render(() => <button onClick={() => boot()}>Open</button>, document.getElementById('app'));",
        "Promise.resolve().catch(boot);",
        "window.boot = boot;",
        "createRoot(() => { onCleanup(() => { (async () => { if (window.x) await 0; boot(); })(); }); });",
    ] {
        let entry = format!("{R9_PREFIX}{shape}\n");
        for (panel, expected) in [(R9_SYNC, vec![R9_SYNC_WRITE]), (R9_ASYNC, vec![])] {
            let found = review9(
                "review9-invariant",
                &[("panel.jsx", panel), ("entry.jsx", entry.as_str())],
            );
            assert_eq!(found, expected, "{shape}\n{panel}");
        }
    }
}

/// Review 9 of lane B, findings 4 and 5: a binding of `OBSERVE` exported where it is obtained,
/// or handed on by `??`, may reach the hook in another module or binding (Chromium: the
/// subscriber throws at the first write, the second never runs). The first write is reported
/// in each (a write outside the setter), the second only where nothing may reach the hook.
#[test]
fn hook_escapes_review9() {
    const STORE: &str = "// @ts-nocheck\nimport './install.mjs';\nimport { createStore } from 'solid-js';\nconst [store] = createStore({ first: 0, second: 0 });\nstore.first = 1;\nstore.second = 2;\nconsole.log('writes finished');\n";
    const SUBSCRIBE: &str = "?.diagnostics.subscribe(() => {\n  console.log('diagnostics callback');\n  throw new Error('diagnostic subscriber stopped the write sequence');\n});\n";
    let first = "entry.jsx:5:1 solid/no-store-mutation-outside-setter";
    let second = "entry.jsx:6:1 solid/no-store-mutation-outside-setter";
    // (what the case is, the files it adds, the rows expected)
    type Case<'a> = (&'a str, Vec<(&'a str, String)>, Vec<&'a str>);
    let cases: Vec<Case> = vec![
        (
            "4: exported destructuring",
            vec![
                (
                    "runtime.mjs",
                    "export const { OBSERVE: telemetry } = await import('solid-js');\n".to_owned(),
                ),
                (
                    "install.mjs",
                    format!("import {{ telemetry }} from './runtime.mjs';\ntelemetry{SUBSCRIBE}"),
                ),
            ],
            vec![first],
        ),
        (
            "4: exported namespace",
            vec![
                (
                    "runtime.mjs",
                    "export const solid = await import('solid-js');\n".to_owned(),
                ),
                (
                    "install.mjs",
                    format!("import {{ solid }} from './runtime.mjs';\nsolid.OBSERVE{SUBSCRIBE}"),
                ),
            ],
            vec![first],
        ),
        (
            "5: a nullish fallback",
            vec![(
                "install.mjs",
                format!("const {{ OBSERVE }} = await import('solid-js');\nconst obs = OBSERVE ?? null;\nobs{SUBSCRIBE}"),
            )],
            vec![first],
        ),
        (
            "5: a nullish fallback of a static import",
            vec![(
                "install.mjs",
                format!("import {{ OBSERVE }} from 'solid-js';\nconst obs = OBSERVE ?? null;\nobs{SUBSCRIBE}"),
            )],
            vec![first],
        ),
        (
            "5 control: the subscriber installed directly",
            vec![(
                "install.mjs",
                format!("const {{ OBSERVE }} = await import('solid-js');\nOBSERVE{SUBSCRIBE}"),
            )],
            vec![first],
        ),
        (
            "control: an inert runtime module",
            vec![
                (
                    "runtime.mjs",
                    "const { OBSERVE } = await import('solid-js');\nexport const on = typeof OBSERVE;\n".to_owned(),
                ),
                ("install.mjs", "import { on } from './runtime.mjs';\nconsole.log(on);\n".to_owned()),
            ],
            vec![first, second],
        ),
    ];
    for (what, files, expected) in &cases {
        let mut all: Vec<(&str, &str)> = vec![("entry.jsx", STORE)];
        all.extend(files.iter().map(|(path, text)| (*path, text.as_str())));
        assert_eq!(review9("review9-hooks", &all), *expected, "{what}");
    }
}

/// Review 9 of lane B, finding 6 (and review 8's B4 kept): a hook only another program loads (a
/// Vitest setup file, wherever it lies and however the config names it) refutes no premise for
/// the page's own program. The page's entry keeps its report (Chromium throws
/// `REACTIVE_WRITE_IN_OWNED_SCOPE` on load; Vitest 4.1.12 passes the smoke test); a module only
/// a test loads is checked under the whole project's fact, silent under the setup's bridge.
/// The control: the page's program loads the bridge itself.
#[test]
fn vitest_setup_files_refute_only_the_tests_review9() {
    const ENTRY: &str = "import { createMemo, createSignal } from 'solid-js';\nconst [value, setValue] = createSignal(0);\nexport const memo = createMemo(() => {\n  setValue(1);\n  return value();\n});\nconsole.log(memo());\n";
    const SETUP: &str = "import { enableExternalSource } from 'solid-js';\nenableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });\nglobalThis.testSetupLoaded = true;\n";
    const FEATURE: &str = "import { createMemo, createSignal } from 'solid-js';\nconst [value, setValue] = createSignal(0);\nexport const feature = createMemo(() => {\n  setValue(1);\n  return value();\n});\n";
    const TEST: &str = "import { test, expect } from 'vitest';\nimport { feature } from '../src/feature.js';\ntest('loads the setup only under Vitest', () => {\n  expect(globalThis.testSetupLoaded).toBe(true);\n  expect(feature()).toBe(7);\n});\n";
    let entry_write = "entry.jsx:4:3 solid/no-write-in-pure-computation";
    let feature_write = "src/feature.js:4:3 solid/no-write-in-pure-computation";
    let bridged = format!("import './src/setupTests.js';\n{ENTRY}");
    // A load no literal names may load the setup: the page's program is not known whole, so
    // `main`'s answer (review 11 of lane B, B7): the entry silent, `src/feature.js` reported.
    let globbed = format!("import.meta.glob('./src/*.js', {{ eager: true }});\n{ENTRY}");
    let computed = format!("const name = location.hash.slice(1);\nimport(name);\n{ENTRY}");
    let required = format!("const name = location.hash.slice(1);\nrequire(name);\n{ENTRY}");
    for (what, entry, setup_path, config, expected) in [
        (
            "6: the review's fixture",
            ENTRY,
            "test/setup.js",
            (
                "vitest.config.js",
                "export default { test: { setupFiles: ['./test/setup.js'] } };\n",
            ),
            // Review 11 of lane B, B6: the setup's bridge runs under Vitest alone, never before
            // the feature's write in the page: no withdrawal, `main`'s report stands.
            vec![entry_write, feature_write],
        ),
        (
            "6: a setup outside test/",
            ENTRY,
            "src/setupTests.js",
            (
                "vitest.config.js",
                "export default { test: { setupFiles: './src/setupTests.js' } };\n",
            ),
            vec![entry_write, feature_write],
        ),
        (
            "control: the page's entry loads the bridge",
            bridged.as_str(),
            "src/setupTests.js",
            (
                "vitest.config.js",
                "export default { test: { setupFiles: './src/setupTests.js' } };\n",
            ),
            // Review 11 of lane B, B6: installed before the page's own code, the bridge would
            // withdraw the entry's report. Review 12, R12-4: the test's `vitest` import is
            // not read (not installed here), so the host cannot rule out another realm (a
            // test runner) running a page module without the page's install: `main`'s
            // reports, `src/feature.js`'s and the entry's (one line lower, past the import).
            vec![
                "entry.jsx:5:3 solid/no-write-in-pure-computation",
                feature_write,
            ],
        ),
        (
            "control: the page's entry globs",
            globbed.as_str(),
            "src/setupTests.js",
            (
                "vitest.config.js",
                "export default { test: { setupFiles: './src/setupTests.js' } };\n",
            ),
            vec![feature_write],
        ),
        (
            "control: the page's entry imports a computed name",
            computed.as_str(),
            "src/setupTests.js",
            (
                "vitest.config.js",
                "export default { test: { setupFiles: './src/setupTests.js' } };\n",
            ),
            vec![feature_write],
        ),
        (
            "control: the page's entry requires a computed name",
            required.as_str(),
            "src/setupTests.js",
            (
                "vitest.config.js",
                "export default { test: { setupFiles: './src/setupTests.js' } };\n",
            ),
            vec![feature_write],
        ),
    ] {
        let files: Vec<(&str, &str)> = vec![
            ("entry.jsx", entry),
            (setup_path, SETUP),
            ("src/feature.js", FEATURE),
            ("test/panel.test.js", TEST),
            config,
        ];
        assert_eq!(review9("review9-setup", &files), expected, "{what}");
    }
}

const R10_SHARED_0: &str = r#"module.exports = {};
"#;
const R10_SHARED_1: &str = r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <Panel />, document.getElementById('app'));
"#;
const R10_SHARED_2: &str = r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"#;
const R10_SHARED_3: &str = r#"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"#;
const R10_SHARED_4: &str = r#"import { createMemo, createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  createMemo(async () => {
    setValue(1);
    console.log('Panel wrote');
    await 0;
    return 1;
  });
  return <p>{value()}</p>;
}
"#;
const R10_SHARED_5: &str = r#"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"#;
const R10_SHARED_6: &str = r#"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"#;
const R10_SHARED_7: &str = r#"import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote');
  return <p>{value()}</p>;
}
"#;
const R10_SHARED_8: &str = r#"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});
"#;
const R10_SHARED_9: &str = r#"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});
"#;
const R10_SHARED_10: &str = r#"import { OBSERVE } from 'solid-js';
OBSERVE.diagnostics.subscribe(() => {
  throw new Error('listener interrupted the writes');
});
"#;
const R10_SHARED_11: &str = r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
Panel();
"#;
const R10_SHARED_12: &str = r#"// @ts-nocheck
import './ready.js';
import { createStore } from 'solid-js';
const [store] = createStore({ first: 0, second: 0 });
store.first = 1;
store.second = 2;
console.log('writes finished');
"#;
const R10_SHARED_13: &str = r#"await window.installReady;
"#;

/// Review 10 of lane B: every fixture of the review and its control, run as the review ran them
/// (`main`: `7a2402433`; head equal to it but where noted). Each row is `main`'s output, but
/// `cleanup-before-await` (`main`'s false positive, removed: the render runs before the `await`,
/// in the cleanup), `ordinary-owner` and `lazy-unused-name` (the controls: a proven owned render),
/// and the `page-*` rows (the first store write, which runs before the hook can throw).
#[allow(clippy::type_complexity)]
const REVIEW10_FIXTURES: &[(&str, &[(&str, &str)], &[&str])] = &[
    (
        "babel-config",
        &[
            (r#"babel.config.cjs"#, R10_SHARED_0),
            (r#"entry.jsx"#, R10_SHARED_1),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "babel-transform",
        &[
            (
                r#"babel.config.cjs"#,
                r#"module.exports = { plugins: ["./erase.cjs"] };
"#,
            ),
            (r#"entry.jsx"#, R10_SHARED_1),
            (
                r#"erase.cjs"#,
                r#"module.exports = ({ types }) => ({ visitor: { CallExpression(path) {
  if (path.node.callee.name === 'setValue') {
    path.replaceWith(types.unaryExpression('void', types.numericLiteral(0)));
  }
} } });
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (
                r#"vite.config.js"#,
                r#"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid({ compiler: "babel", babel: { plugins: ["./erase.cjs"] } })] };
"#,
            ),
        ],
        &[],
    ),
    (
        "catch",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try {} catch (error) { render(() => <Panel />, document.getElementById('app')); }
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "cleanup-after-await",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { createRoot, onCleanup } from 'solid-js';
const dispose = createRoot(dispose => {
  onCleanup(async () => {
    await 0;
    render(() => <Panel />, document.getElementById('app'));
  });
  return dispose;
});
dispose();
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "cleanup-before-await",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { createRoot, onCleanup } from 'solid-js';
const dispose = createRoot(dispose => {
  onCleanup(async () => {
    render(() => <Panel />, document.getElementById('app'));
    await 0;
  });
  return dispose;
});
dispose();
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "dead-hook",
        &[
            (r#"entry.jsx"#, R10_SHARED_8),
            (r#"index.html"#, R10_SHARED_2),
            (
                r#"install.js"#,
                r#"if (false) import('solid-js');
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "different-test-realm",
        &[
            (r#"entry.jsx"#, R10_SHARED_9),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"test/hidden.test.js"#, R10_SHARED_10),
            (r#"vite.config.js"#, R10_SHARED_6),
            (
                r#"vitest.config.js"#,
                r#"export default { test: { include: ['test/*.test.js'] } };
"#,
            ),
        ],
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "early-return",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function mount() { if (true) return; render(() => <Panel />, document.getElementById('app')); }
mount();
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "empty-loop",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
for (const item of []) { render(() => <Panel />, document.getElementById('app')); }
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "fake-event",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function boot() { render(() => <Panel />, document.getElementById('app')); }
const bus = { addEventListener(_name, callback) {} };
bus.addEventListener('ready', boot);
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "flow-unproved",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { Show } from 'solid-js';
render(() => <Show when={1 > 2}><Panel /></Show>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "hidden-importer",
        &[
            (r#"entry.jsx"#, R10_SHARED_11),
            (
                r#"index.html"#,
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script><script type="module" src="/other.mjs"></script></body></html>
"#,
            ),
            (
                r#"other.mjs"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { createComponent } from 'solid-js';
render(() => createComponent(Panel, {}), document.getElementById('app'));
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "if-binary",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
if (1 > 2) { render(() => <Panel />, document.getElementById('app')); }
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "ignored-babel-config",
        &[
            (
                r#".babelrc"#,
                r#"{}
"#,
            ),
            (r#"entry.jsx"#, R10_SHARED_1),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "inline-importer",
        &[
            (r#"entry.jsx"#, R10_SHARED_11),
            (
                r#"index.html"#,
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script><script type="module">
import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => renderPanel(), document.getElementById('app'));
function renderPanel() { return Panel(); }
</script></body></html>
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "inline-reads-closure",
        &[
            (r#"entry.jsx"#, R10_SHARED_12),
            (
                r#"index.html"#,
                r#"<!doctype html><html><head></head><body><main id="app"></main><script>window.installReady = import('/install.js');</script><script type="module" src="/entry.jsx"></script></body></html>
"#,
            ),
            (r#"install.js"#, R10_SHARED_10),
            (r#"package.json"#, R10_SHARED_3),
            (r#"ready.js"#, R10_SHARED_13),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        // Review 11 of lane B, B7: a page read with what it assumed ordinary is not read
        // whole: no proof stands on the program's premises there (`main`'s answer).
        &[],
    ),
    (
        "innerhtml-babel",
        &[
            (r#"babel.config.cjs"#, R10_SHARED_0),
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML="<b>markup</b>"><i>children</i></div>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:2:19 solid/no-innerhtml"],
    ),
    (
        "innerhtml-babel-new",
        &[
            (r#"babel.config.cjs"#, R10_SHARED_0),
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <pre innerHTML={"\n<b>x</b>"}>{"\n"}<b>x</b></pre>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "innerhtml-babel-transform",
        &[
            (
                r#"babel.config.cjs"#,
                r#"module.exports = { plugins: ["./erase.cjs"] };
"#,
            ),
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <pre innerHTML={"\n<b>x</b>"}>{"\n"}<b>x</b></pre>, document.getElementById('app'));
"#,
            ),
            (
                r#"erase.cjs"#,
                r#"module.exports = () => ({ visitor: { Program(path) {
  path.traverse({ JSXAttribute(attribute) {
    if (attribute.node.name.name === 'innerHTML') attribute.remove();
  } });
} } });
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (
                r#"vite.config.js"#,
                r#"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid({ compiler: "babel", babel: { plugins: ["./erase.cjs"] } })] };
"#,
            ),
        ],
        &[],
    ),
    (
        "innerhtml-children-attribute",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML="<b>x</b>" children="plain" />, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:2:19 solid/no-innerhtml"],
    ),
    (
        "innerhtml-children-attribute-without",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div children="plain" />, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "innerhtml-csr",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML="<b>markup</b>"><i>children</i></div>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:2:19 solid/no-innerhtml"],
    ),
    (
        "innerhtml-dynamic-constant",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML={Date.now() < 0 ? "<b>x</b>" : null}><b>kid</b></div>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:2:19 solid/no-innerhtml"],
    ),
    (
        "innerhtml-dynamic-constant-without",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div><b>kid</b></div>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "innerhtml-meaningless-dynamic-child",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML="<b>x</b>">kid{null}</div>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:2:19 solid/no-innerhtml"],
    ),
    (
        "innerhtml-meaningless-dynamic-child-without",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div>kid{null}</div>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "innerhtml-prefixed",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div prop:innerHTML="<b>x</b>"><p>kid</p></div>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "innerhtml-redundant-wrapper",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML="<span>x</span>"><span>x</span></div>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "innerhtml-ref-elsewhere",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <><i ref={node => { node.id = "marker"; }} /><div innerHTML="<b>x</b>"><b>kid</b></div></>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:2:64 solid/no-innerhtml"],
    ),
    (
        "innerhtml-ref-elsewhere-without",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
render(() => <><i ref={node => { node.id = "marker"; }} /><div><b>kid</b></div></>, document.getElementById('app'));
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "lazy-unused-name",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <Panel />, document.getElementById('app'));
const x = 1;
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:5:5 solid/no-write-in-pure-computation"],
    ),
    (
        "listener-shared-base",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function boot() { render(() => <Panel />, document.getElementById('app')); }
window.addEventListener('application:ready', boot);
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "loaded-typeof-namespace",
        &[
            (r#"entry.jsx"#, R10_SHARED_8),
            (r#"index.html"#, R10_SHARED_2),
            (
                r#"install.js"#,
                r#"import * as Solid from 'solid-js';
console.log(typeof Solid);
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "never-event",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function boot() { render(() => <Panel />, document.getElementById('app')); }
window.addEventListener('application:ready', boot);
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "opaque-computed",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <Panel />, document.getElementById('app'));
export function load(path) { return import(path); }
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "opaque-export",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <Panel />, document.getElementById('app'));
export function load(path) { return import(path); }
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "opaque-parse-async",
        &[
            (
                r#"broken.js"#,
                r#"const =
"#,
            ),
            (r#"entry.jsx"#, R10_SHARED_1),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["broken.js:1:1 solid/parse"],
    ),
    (
        "opaque-parse-sync",
        &[
            (
                r#"broken.js"#,
                r#"const =
"#,
            ),
            (r#"entry.jsx"#, R10_SHARED_1),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[
            "broken.js:1:1 solid/parse",
            "panel.jsx:4:3 solid/no-write-in-pure-computation",
        ],
    ),
    (
        "ordinary-hook-escape",
        &[
            (r#"entry.jsx"#, R10_SHARED_8),
            (r#"index.html"#, R10_SHARED_2),
            (
                r#"install.js"#,
                r#"import { OBSERVE } from 'solid-js';
export const hooksAvailable = { OBSERVE };
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "ordinary-owner",
        &[
            (r#"entry.jsx"#, R10_SHARED_1),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:5:5 solid/no-write-in-pure-computation"],
    ),
    (
        "page-alias-solid",
        &[
            (
                r#"entry.jsx"#,
                r#"// @ts-nocheck
import './facade.js';
import { createStore } from 'solid-js';
const [store] = createStore({ first: 0, second: 0 });
store.first = 1;
store.second = 2;
console.log('writes finished');
"#,
            ),
            (
                r#"facade.js"#,
                r#"import { OBSERVE } from 'runtime-observe';
OBSERVE.diagnostics.subscribe(() => {
  throw new Error('listener interrupted the writes');
});
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"unrelated.js"#, R10_SHARED_10),
            (
                r#"vite.config.js"#,
                r#"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()], resolve: { alias: { 'runtime-observe': 'solid-js' } } };
"#,
            ),
        ],
        // Review 11 of lane B, B7: a page read with what it assumed ordinary is not read
        // whole: no proof stands on the program's premises there (`main`'s answer).
        &[],
    ),
    (
        "page-config-coercion",
        &[
            (
                r#"entry.jsx"#,
                r#"// @ts-nocheck
import './facade.js';
import { createStore } from 'solid-js';
const [store] = createStore({ first: 0, second: 0 });
store.first = 1;
store.second = 2;
console.log('writes finished');
"#,
            ),
            (
                r#"facade.js"#,
                r#"import { OBSERVE } from 'runtime-observe';
OBSERVE.diagnostics.subscribe(() => {
  throw new Error('listener interrupted the writes');
});
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"unrelated.js"#, R10_SHARED_10),
            (
                r#"vite.config.js"#,
                r#"import solid from '@solidjs/vite-plugin';
import { defineConfig } from 'vite';
export default defineConfig(() => ({
  plugins: [solid()],
  resolve: { alias: '1' == true ? { 'runtime-observe': 'solid-js' } : {} }
}));
"#,
            ),
        ],
        // Review 11 of lane B, B7: a page read with what it assumed ordinary is not read
        // whole: no proof stands on the program's premises there (`main`'s answer).
        &[],
    ),
    (
        "page-inert-comment",
        &[
            (r#"entry.jsx"#, R10_SHARED_9),
            (
                r#"index.html"#,
                r#"<!doctype html><html><head></head><body><main id="app"></main><!--<script type="module">import { enableExternalSource } from "solid-js"; console.log("hook script ran"); enableExternalSource({ factory: () => ({ track: () => 7, dispose(){} }) });</script>--><script type="module" src="/entry.jsx"></script></body></html>
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-inert-template",
        &[
            (r#"entry.jsx"#, R10_SHARED_9),
            (
                r#"index.html"#,
                r#"<!doctype html><html><head></head><body><main id="app"></main><template><script type="module">import { enableExternalSource } from "solid-js"; console.log("hook script ran"); enableExternalSource({ factory: () => ({ track: () => 7, dispose(){} }) });</script></template><script type="module" src="/entry.jsx"></script></body></html>
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-proxy",
        &[
            (r#"entry.jsx"#, R10_SHARED_12),
            (
                r#"index.html"#,
                r#"<!doctype html><html><head></head><body><main id="app"></main><script>window.installReady = import('/hook/install.js');</script><script type="module" src="/entry.jsx"></script></body></html>
"#,
            ),
            (r#"install.js"#, R10_SHARED_10),
            (r#"package.json"#, R10_SHARED_3),
            (r#"ready.js"#, R10_SHARED_13),
            (r#"solid-check.json"#, R10_SHARED_5),
            (
                r#"vite.config.js"#,
                r#"import solid from '@solidjs/vite-plugin';
export default {
  plugins: [solid()],
  server: { proxy: { '/hook': {
    target: 'http://127.0.0.1:65534',
    bypass() { return '/install.js'; },
  } } },
};
"#,
            ),
        ],
        // Review 11 of lane B, B7: a page read with what it assumed ordinary is not read
        // whole: no proof stands on the program's premises there (`main`'s answer).
        &[],
    ),
    (
        "page-query",
        &[
            (
                r#"entry.jsx"#,
                r#"// @ts-nocheck
import './install.js?side-effect';
import { createStore } from 'solid-js';
const [store] = createStore({ first: 0, second: 0 });
store.first = 1;
store.second = 2;
console.log('writes finished');
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"install.js"#, R10_SHARED_10),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        // Review 11 of lane B, B7: a page read with what it assumed ordinary is not read
        // whole: no proof stands on the program's premises there (`main`'s answer).
        &[],
    ),
    (
        "page-query-control",
        &[
            (
                r#"entry.jsx"#,
                r#"// @ts-nocheck
import './install.js';
import { createStore } from 'solid-js';
const [store] = createStore({ first: 0, second: 0 });
store.first = 1;
store.second = 2;
console.log('writes finished');
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"install.js"#, R10_SHARED_10),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:5:1 solid/no-store-mutation-outside-setter"],
    ),
    (
        "page-tsconfig",
        &[
            (
                r#"entry.jsx"#,
                r#"// @ts-nocheck
import 'runtime-observe';
import { createStore } from 'solid-js';
const [store] = createStore({ first: 0, second: 0 });
store.first = 1;
store.second = 2;
console.log('writes finished');
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"install.js"#, R10_SHARED_10),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (
                r#"tsconfig.json"#,
                r#"{"compilerOptions": {"paths": {"runtime-observe": ["./install.js"], "solid-js/something": ["./install.js"]}, "allowJs": true, "baseUrl": "."}}"#,
            ),
            (r#"unrelated.js"#, R10_SHARED_10),
            (
                r#"vite.config.js"#,
                r#"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()], resolve: { tsconfigPaths: true } };
"#,
            ),
        ],
        // Review 11 of lane B, B7: a page read with what it assumed ordinary is not read
        // whole: no proof stands on the program's premises there (`main`'s answer).
        &[],
    ),
    (
        "page-type-comments",
        &[
            (r#"entry.jsx"#, R10_SHARED_8),
            (r#"index.html"#, R10_SHARED_2),
            (
                r#"install.js"#,
                r#"if (false) import('solid-js');
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-unknown-type",
        &[
            (r#"entry.jsx"#, R10_SHARED_12),
            (
                r#"index.html"#,
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="application/ecmascript">window.installReady = import('/install.js');</script><script type="module" src="/entry.jsx"></script></body></html>
"#,
            ),
            (r#"install.js"#, R10_SHARED_10),
            (r#"package.json"#, R10_SHARED_3),
            (r#"ready.js"#, R10_SHARED_13),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        // Review 11 of lane B, B7: a page read with what it assumed ordinary is not read
        // whole: no proof stands on the program's premises there (`main`'s answer).
        &[],
    ),
    (
        "page-unresolved-absolute",
        &[
            (
                r#"entry.jsx"#,
                r#"// @ts-nocheck
import '/@fs//private/tmp/lane-b-review10.E0wLld/cases/page-unresolved-absolute/install.js';
import { createStore } from 'solid-js';
const [store] = createStore({ first: 0, second: 0 });
store.first = 1;
store.second = 2;
console.log('writes finished');
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"install.js"#, R10_SHARED_10),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        // Review 11 of lane B, B7: a page read with what it assumed ordinary is not read
        // whole: no proof stands on the program's premises there (`main`'s answer).
        &[],
    ),
    (
        "reexport-test",
        &[
            (
                r#"client.test.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './menu.js';
render(() => <Panel />, document.getElementById('app'));
"#,
            ),
            (r#"entry.jsx"#, R10_SHARED_11),
            (
                r#"index.html"#,
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script><script type="module" src="/client.test.jsx"></script></body></html>
"#,
            ),
            (
                r#"menu.js"#,
                r#"export { Panel } from './panel.jsx';
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "ref-after-await",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <div ref={async () => {
  await 0;
  render(() => <Panel />, document.getElementById('next'));
}} />, document.getElementById('app'));
const next = document.createElement('main');
next.id = 'next';
document.body.append(next);
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_7),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "root-arg-throws",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function getMount() { throw new Error('mount unavailable'); }
try { render(() => <Panel />, getMount()); } catch {}
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "then-optional-missing",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function boot() { render(() => <Panel />, document.getElementById('app')); }
Promise.resolve(1)?.then(boot);
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "timer-computed-cancel",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function boot() { render(() => <Panel />, document.getElementById('app')); }
const timer = setTimeout(boot);
window['clearTimeout'](timer);
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "timer-imported-cancel",
        &[
            (
                r#"entry.jsx"#,
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function boot() { render(() => <Panel />, document.getElementById('app')); }
import { stop } from './stop.js';
const timer = setTimeout(boot);
stop(timer);
"#,
            ),
            (r#"index.html"#, R10_SHARED_2),
            (r#"package.json"#, R10_SHARED_3),
            (r#"panel.jsx"#, R10_SHARED_4),
            (r#"solid-check.json"#, R10_SHARED_5),
            (
                r#"stop.js"#,
                r#"export function stop(timer) { clearTimeout(timer); }
"#,
            ),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &[],
    ),
    (
        "unused-named-hook",
        &[
            (r#"entry.jsx"#, R10_SHARED_8),
            (r#"index.html"#, R10_SHARED_2),
            (
                r#"install.js"#,
                r#"import { enableExternalSource } from 'solid-js';
void enableExternalSource;
"#,
            ),
            (r#"package.json"#, R10_SHARED_3),
            (r#"solid-check.json"#, R10_SHARED_5),
            (r#"vite.config.js"#, R10_SHARED_6),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
];

/// Runs one [`REVIEW10_FIXTURES`] project (its own manifest, config and page), with the Vite
/// plugin's manifest as installed: its diagnostics as `path:line:col rule`.
fn review10(name: &str, files: &[(&str, &str)]) -> Vec<String> {
    let mut all: Vec<(&str, &str)> = vec![
        GIT,
        (".gitignore", "node_modules/\n"),
        (
            "node_modules/@solidjs/vite-plugin/package.json",
            r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
        ),
    ];
    // Review 11 of lane B, B7: Solid's packages installed (their stubs), so what the development
    // server injects is read and the page whole where nothing else is assumed.
    all.extend_from_slice(R11_STUBS);
    all.extend_from_slice(files);
    let dir = layout(name, &all);
    let (_, out, err) = run(&dir, &["--no-cache", "--no-types"]);
    std::fs::remove_dir_all(&dir).unwrap();
    out.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let at = words.next()?;
            let rule = words.next_back()?;
            (rule.starts_with("solid/") && at.contains(':')).then(|| format!("{at} {rule}"))
        })
        .chain(
            err.lines()
                .filter(|line| line.contains("panicked"))
                .map(str::to_owned),
        )
        .collect()
}

/// Review 10 of lane B, B1 to B9: each fixture answers as pinned ([`REVIEW10_FIXTURES`]).
#[test]
fn review10_fixtures_and_controls() {
    let mut wrong = Vec::new();
    for (name, files, expected) in REVIEW10_FIXTURES {
        let got = review10(&format!("r10-{name}"), files);
        if got != *expected {
            wrong.push(format!("{name}: {got:?}, expected {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// review11:begin
/// Review 11 of lane B: the packages a project installs, as stubs of Solid 2.0.4's names (the
/// facts read their manifests' names and releases; the CI test job installs no JavaScript).
const R11_STUBS: &[(&str, &str)] = &[
    (
        "node_modules/solid-js/package.json",
        r#"{"name":"solid-js","version":"2.0.4","type":"module","exports":{".":"./dist/solid.js"}}"#,
    ),
    ("node_modules/solid-js/dist/solid.js", "export {};\n"),
    (
        "node_modules/@solidjs/web/package.json",
        r#"{"name":"@solidjs/web","version":"2.0.4","type":"module","exports":{".":"./dist/web.js"}}"#,
    ),
    ("node_modules/@solidjs/web/dist/web.js", "export {};\n"),
    (
        "node_modules/@solidjs/signals/package.json",
        r#"{"name":"@solidjs/signals","version":"2.0.4","type":"module","exports":{".":"./dist/index.js"}}"#,
    ),
    (
        "node_modules/@solidjs/signals/dist/index.js",
        "export {};\n",
    ),
];

const R11_SHARED_0: &str = r#"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"#;
const R11_SHARED_1: &str = r#"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"#;
const R11_SHARED_2: &str = r#"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"#;
const R11_SHARED_3: &str = r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"#;
const R11_SHARED_4: &str = r#"import { createMemo, createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  createMemo(async () => {
    setValue(1);
    console.log('Panel wrote');
    await 0;
    return 1;
  });
  return <p>{value()}</p>;
}
"#;
const R11_SHARED_5: &str = r#"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});
"#;
const R11_SHARED_6: &str = r#"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });"#;
const R11_SHARED_7: &str = r#"import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote');
  return <p>{value()}</p>;
}
"#;
const R11_SHARED_8: &str = r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
Panel();
"#;
const R11_SHARED_9: &str = r#"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});
"#;
const R11_SHARED_10: &str = r#"module.exports = {};"#;
const R11_SHARED_11: &str = r#"import './loader.js';
import './feature.jsx';"#;
const R11_SHARED_12: &str = r#"import { createStore } from 'solid-js';
const [store] = createStore({ a: 0, b: 0 });
setTimeout(() => { store.a = 1; store.b = 2; });
"#;
const R11_SHARED_13: &str = r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <Panel />, document.getElementById('app'));"#;
const R11_SHARED_14: &str = r#"import { render, createComponent } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => createComponent(Panel, {}), document.getElementById('app'));"#;
const R11_SHARED_15: &str = r#"import.meta.glob('./hidden.mjs', { eager: true });"#;
const R11_SHARED_16: &str = "\0symlink:alternate.data";
const R11_SHARED_17: &str = r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script><script nomodule src="/install.js"></script></body></html>
"#;
const R11_SHARED_18: &str = r#"import solid from "@solidjs/vite-plugin";
export default { plugins: [solid({ compiler: "babel", babel: { plugins: ["./erase.cjs"] } })] };"#;
const R11_SHARED_19: &str = r#"import { OBSERVE } from 'solid-js'; OBSERVE.diagnostics.subscribe(() => { throw new Error('subscriber stopped execution'); });"#;
const R11_SHARED_20: &str = r#"import { createStore } from 'solid-js';
const [store] = createStore({ count: 0 });
setTimeout(() => { store.count += 2; });
"#;
const R11_SHARED_21: &str = r#"import { enableExternalSource, createMemo, createSignal } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});
"#;
const R11_SHARED_22: &str = r#"module.exports = { plugins: ["./erase.cjs"] };"#;
const R11_SHARED_23: &str = r#"{"babel":{}}"#;

/// Review 11 of lane B (`/private/tmp/lane-b-review11.Wzn39D/cases`, and the part's own probes
/// `probe-*`): each project's files (a text starting `\0symlink:` is a symlink to the rest), what
/// the branch answers (`None`: a group left to the owner's ruling on reach, B1 to B4), and what
/// `main` answers with a Babel configuration added (`babel.config.cjs`, unless one is there).
#[allow(clippy::type_complexity)]
const REVIEW11_FIXTURES: &[(&str, &[(&str, &str)], Option<&[&str]>, &[&str])] = &[
    (
        "argument-tdz",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, holder.mount); } catch (error) { console.log(error.name); }
const holder = { mount: document.getElementById('app') };
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "async-control",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
(async () => { await 0; render(() => <Panel />, document.getElementById('app')); })();
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "async-pending",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
(async () => { await new Promise(() => {}); render(() => <Panel />, document.getElementById('app')); })();
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "control-flow-portal-dependent",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { Portal } from '@solidjs/web';
const mount = null;
render(() => <Portal mount={mount}><Panel /></Portal>, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "control-flow-unused-jsx",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { Switch, Match } from 'solid-js';
render(() => <Switch children={<Match when={true}>x</Match>} fallback={<Panel />} />, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "create-root-generator",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { createRoot } from 'solid-js';
createRoot(function* () { yield <Panel />; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "create-root-pending-async",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { createRoot } from 'solid-js';
createRoot(async () => { await new Promise(() => {}); return <Panel />; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "dynamic-entry-not-called",
        &[
            (
                "entry.jsx",
                r#"export function start() { return import('./start.jsx'); }"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("start.jsx", R11_SHARED_13),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "earlier-class",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
class Init {
  static { throw new Error('startup stopped'); }
}
render(() => <Panel />, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "earlier-never-import",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import './stop.js';
render(() => <Panel />, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("stop.js", r#"await new Promise(() => {});"#),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "earlier-short-circuit",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
const config = { start: false };
if (!config.start) { console.log('disabled'); throw new Error('disabled'); }
render(() => <Panel />, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "guard-bigint",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
if (0x0n) { render(() => <Panel />, document.getElementById('app')); }
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "guard-const-tdz",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { if (start) { render(() => <Panel />, document.getElementById('app')); } } catch (error) { console.log(error.name); }
const start = true;
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "hook-after-write",
        &[
            (
                "entry.jsx",
                r#"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});
import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-babel-async-erased",
        &[
            ("babel.config.cjs", R11_SHARED_22),
            (
                "entry.jsx",
                r#"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(async () => { setCount(1); await 0; return 1; });"#,
            ),
            (
                "erase.cjs",
                r#"module.exports = () => ({ visitor: { ExpressionStatement(path) {
  if (path.node.expression.callee?.name === "setCount") path.remove();
} } });"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_18),
        ],
        Some(&["entry.jsx:2:8 solid/no-unused-signal"]),
        &["entry.jsx:2:8 solid/no-unused-signal"],
    ),
    (
        "hook-babel-local",
        &[
            ("babel.config.cjs", R11_SHARED_10),
            (
                "entry.jsx",
                r#"import { enableExternalSource } from 'solid-js';
if (false) { enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) }); }
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:6:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:6:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-control",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            ("install.js", R11_SHARED_6),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-dead-branch",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            (
                "install.js",
                r#"import { enableExternalSource } from 'solid-js';
if (false) { enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) }); }"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:5:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-dynamic-unused",
        &[
            (
                "entry.jsx",
                r#"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});

export const install = () => import('./install.js');"#,
            ),
            ("index.html", R11_SHARED_3),
            ("install.js", R11_SHARED_6),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-incomplete-page",
        &[
            (
                "entry.jsx",
                r#"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});

const modules = import.meta.glob('./install.js'); console.log(Object.keys(modules));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("install.js", R11_SHARED_6),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-known-side-plus-unknown",
        &[
            (
                "entry.jsx",
                r#"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(1);
  return count();
});

import('./install.js').catch(console.log);
const modules = import.meta.glob('./install.js'); console.log(Object.keys(modules));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("install.js", R11_SHARED_6),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-observer-noop",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            (
                "install.js",
                r#"import { OBSERVE } from 'solid-js';
OBSERVE.diagnostics.subscribe(() => {});"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:5:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-queued",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            (
                "install.js",
                r#"import { enableExternalSource } from 'solid-js';
queueMicrotask(() => { enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) }); });"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:5:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-removed",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            (
                "install.js",
                r#"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
enableExternalSource();"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:5:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-track-delegates",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            (
                "install.js",
                r#"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: fn => fn(), dispose() {} }) });"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:5:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-uninvoked",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            (
                "install.js",
                r#"import { enableExternalSource } from 'solid-js';
export function install() { enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) }); }"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:5:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "hook-vite-alias",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            ("install.js", R11_SHARED_6),
            ("package.json", R11_SHARED_1),
            (
                "shim.js",
                r#"export { createMemo, createSignal } from 'solid-js/dist/dev.js';
export function enableExternalSource() {}
"#,
            ),
            ("solid-check.json", R11_SHARED_0),
            (
                "vite.config.js",
                r#"import solid from '@solidjs/vite-plugin';
import { fileURLToPath } from 'node:url';
export default { plugins: [solid()], resolve: { alias: [
  { find: /^solid-js\$/, replacement: fileURLToPath(new URL('./shim.js', import.meta.url)) }
] } };
"#,
            ),
        ],
        Some(&["entry.jsx:5:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "importer-unloaded",
        &[
            (
                "boot.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
export function boot() { render(() => <Panel />, document.getElementById('app')); }"#,
            ),
            ("entry.jsx", r#"import './boot.jsx';"#),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            (
                "unused.js",
                r#"import { boot } from './boot.jsx';
boot();"#,
            ),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "innerhtml-doctype",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML="<!doctype html>"><b>old</b></div>, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "innerhtml-html-element",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
render(() => <html innerHTML="<b>new</b>"><b>old</b></html>, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &["entry.jsx:2:14 solid/validate-jsx-nesting"],
    ),
    (
        "innerhtml-ignored-babel-manifest",
        &[
            ("entry.jsx", r#"import './nested/panel.jsx';"#),
            ("index.html", R11_SHARED_3),
            ("nested/package.json", R11_SHARED_23),
            (
                "nested/panel.jsx",
                r#"export const Panel = () => <div innerHTML={"<strong>new</strong>"}><i>old</i></div>;"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["nested/panel.jsx:1:33 solid/no-innerhtml"]),
        &["nested/panel.jsx:1:33 solid/no-innerhtml"],
    ),
    (
        "innerhtml-nested-wrapper",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
render(() => <table><div innerHTML="<b>same</b>"><b>same</b></div></table>, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &["entry.jsx:2:14 solid/validate-jsx-nesting"],
    ),
    (
        "innerhtml-nullish",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML={undefined}><b>old</b></div>, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &["entry.jsx:2:19 solid/no-innerhtml"],
    ),
    (
        "innerhtml-p-split",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
render(() => <p innerHTML="<b>new</b>"><div>old</div></p>, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &["entry.jsx:2:14 solid/validate-jsx-nesting"],
    ),
    (
        "innerhtml-script-block",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
render(() => <div innerHTML="<b>new</b>"><script>document.body.dataset.run = "yes"</script></div>, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "innerhtml-select",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
render(() => <select><option innerHTML="<b>new</b>"><b>old</b></option></select>, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "innerhtml-table-foster",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
render(() => <table><td innerHTML="<b>new</b>"><b>old</b></td></table>, document.getElementById('app'));"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &["entry.jsx:2:14 solid/validate-jsx-nesting"],
    ),
    (
        "jsx-custom-ref",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function Wrapper(props) { props.ref(); return <div />; }
render(() => <Wrapper ref={() => { render(() => <Panel />, document.getElementById('next')); }} />, document.getElementById('app'));

"#,
            ),
            (
                "index.html",
                r#"<!doctype html><html><head></head><body><main id="app"></main><main id="next"></main><script type="module" src="/entry.jsx"></script></body></html>
"#,
            ),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_7),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "jsx-discarded",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { createRoot } from 'solid-js';
createRoot(() => { const draw = () => <Panel />; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "jsx-lazy-native-spread",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <div {...{ children: null }}><Panel /></div>, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "jsx-overwritten",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <div innerHTML="<b>other</b>"><Panel /></div>, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "listener-ancestor-await",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
window.addEventListener('DOMContentLoaded', () => { render(() => <Panel />, document.getElementById('app')); });
"#,
            ),
            (
                "index.html",
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/start.js"></script></body></html>
"#,
            ),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            (
                "start.js",
                r#"await new Promise(resolve => setTimeout(resolve, 150));
await import('./entry.jsx');"#,
            ),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "listener-capture-stop",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
document.addEventListener('DOMContentLoaded', event => event.stopPropagation());
window.addEventListener('DOMContentLoaded', () => { render(() => <Panel />, document.getElementById('app')); });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "listener-control",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function boot() { render(() => <Panel />, document.getElementById('app')); }
window.addEventListener('DOMContentLoaded', boot);
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "listener-dependency-await",
        &[
            (
                "delay.js",
                r#"await new Promise(resolve => setTimeout(resolve, 150));"#,
            ),
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import './delay.js';
window.addEventListener('DOMContentLoaded', () => { render(() => <Panel />, document.getElementById('app')); });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "listener-remove",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
function boot() { render(() => <Panel />, document.getElementById('app')); }
window.addEventListener('DOMContentLoaded', boot);
window.removeEventListener('DOMContentLoaded', boot);
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "missing-mount",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('missing')); } catch (error) {
  console.log('mount:', error.message);
}
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "missing-mount-guard",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
const mount = document.getElementById('missing');
if (mount) render(() => <Panel />, mount);
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "nested-babel-manifest",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(() => <Panel />, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("nested/package.json", R11_SHARED_23),
            ("nested/panel.jsx", R11_SHARED_4),
            ("package.json", R11_SHARED_1),
            (
                "panel.jsx",
                r#"export { Panel } from './nested/panel.jsx';"#,
            ),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "package-consumer",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import 'consumer';
Panel();
"#,
            ),
            ("index.html", R11_SHARED_3),
            (
                "node_modules/consumer/index.js",
                r#"setTimeout(async () => { const { Panel } = await import('/panel.jsx'); const { render, createComponent } = await import('@solidjs/web'); render(() => createComponent(Panel, {}), document.getElementById('app')); });"#,
            ),
            (
                "node_modules/consumer/package.json",
                r#"{"name":"consumer","type":"module","exports":"./index.js"}"#,
            ),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_7),
            ("solid-check.json", R11_SHARED_0),
            (
                "vite.config.js",
                r#"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()], optimizeDeps: { exclude: ['consumer'] } };"#,
            ),
        ],
        Some(&["panel.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-base-hook",
        &[
            (
                "alternate/install.js",
                r#"console.log('real script loaded');"#,
            ),
            ("entry.jsx", R11_SHARED_9),
            (
                "index.html",
                r#"<!doctype html><html><head><base href="/alternate/"></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script><script type="module" vite-ignore src="install.js"></script></body></html>
"#,
            ),
            ("install.js", R11_SHARED_6),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-inert-root",
        &[
            ("entry.jsx", R11_SHARED_8),
            ("hidden.mjs", R11_SHARED_14),
            (
                "index.html",
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script><script type="module" src="/hidden.mjs"></script></body></html>
"#,
            ),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_7),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["panel.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-nomodule-hook",
        &[
            ("entry.jsx", R11_SHARED_9),
            ("index.html", R11_SHARED_17),
            (
                "install.js",
                r#"import('solid-js').then(({enableExternalSource}) => { enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) }); });"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-nomodule-module-dep",
        &[
            ("actual-install.js", R11_SHARED_6),
            ("entry.jsx", R11_SHARED_9),
            ("index.html", R11_SHARED_17),
            ("install.js", r#"import('/actual-install.js');"#),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-raw-query-hook",
        &[
            ("entry.jsx", R11_SHARED_9),
            (
                "index.html",
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/install.js?raw"></script><script type="module" src="/entry.jsx"></script></body></html>
"#,
            ),
            ("install.js", R11_SHARED_6),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-script-query",
        &[
            ("entry.jsx", R11_SHARED_8),
            (
                "index.html",
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script><script type="module" src="/next.jsx?raw"></script></body></html>
"#,
            ),
            ("next.jsx", R11_SHARED_13),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_7),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["panel.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-symlink-consumer",
        &[
            (
                "alternate.data",
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/ignored-entry.jsx"></script></body></html>
"#,
            ),
            ("alternate.html", R11_SHARED_16),
            ("entry.jsx", R11_SHARED_8),
            ("ignored-entry.jsx", R11_SHARED_13),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_7),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["panel.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-symlink-opaque",
        &[
            (
                "alternate.data",
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/hidden.mjs"></script></body></html>
"#,
            ),
            ("alternate.html", R11_SHARED_16),
            ("entry.jsx", R11_SHARED_8),
            ("hidden.mjs", R11_SHARED_14),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_7),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["panel.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "page-unknown-assumed-clean-store",
        &[
            ("entry.jsx", R11_SHARED_11),
            (
                "feature.jsx",
                r#"import { createStore } from 'solid-js';
const [store] = createStore({ first: 0, second: 0 });
store.first = 1;
store.second = 2;"#,
            ),
            ("hidden.mjs", R11_SHARED_19),
            ("index.html", R11_SHARED_3),
            ("loader.js", R11_SHARED_15),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "page-unknown-assumed-clean-write",
        &[
            ("entry.jsx", R11_SHARED_11),
            (
                "feature.jsx",
                r#"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
createMemo(() => {
  setCount(count() + 1);
  return count();
});
"#,
            ),
            ("hidden.mjs", R11_SHARED_6),
            ("index.html", R11_SHARED_3),
            ("loader.js", R11_SHARED_15),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "page-vite-ignore",
        &[
            ("entry.jsx", R11_SHARED_8),
            ("hidden.mjs", R11_SHARED_14),
            (
                "index.html",
                r#"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script><script type="module" vite-ignore src="/hidden.mjs"></script></body></html>
"#,
            ),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_7),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["panel.jsx:4:3 solid/no-write-in-pure-computation"]),
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "root-async",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(async () => { await new Promise(() => {}); return <Panel />; }, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "root-create-pending-try",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { createRoot } from 'solid-js';
createRoot(() => {
  try {
    const { root } = {};
    root.replaceChildren();
    render(() => <Panel />, document.getElementById('app'));
  } catch (error) { console.log(error.name); }
});
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "root-generator",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
render(function* () { yield <Panel />; }, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "show-late-initialized",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { createRoot, Show } from 'solid-js';
createRoot(async () => {
  await 0;
  return <Show when={ready}><Panel /></Show>;
});
const ready = true;
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_7),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "store-babel",
        &[
            ("babel.config.cjs", R11_SHARED_10),
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const [store] = createStore({ first: 0 });
store.first = 1;"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "store-babel-transform",
        &[
            ("babel.config.cjs", R11_SHARED_22),
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const [store] = createStore({ first: 0 });
store.first = 1;
console.log('value', store.first);"#,
            ),
            (
                "erase.cjs",
                r#"module.exports = () => ({ visitor: { ExpressionStatement(path) {
  const left = path.node.expression.left;
  if (left?.object?.name === "store" && left.property?.name === "first") path.remove();
} } });"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_18),
        ],
        Some(&[]),
        &[],
    ),
    (
        "store-proxy-setter-in-loop",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const [store, setStore] = createStore({ first: false });
for (let i = 0; i < 2; i++) {
  store.first ||= true;
  setStore(draft => { draft.first = true; });
}"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "store-raw-array-prototype",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const [store] = createStore({ a: [{ value: 0 }] });
store.a[0].value = 1;"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:3:1 solid/no-store-mutation-outside-setter"]),
        &[],
    ),
    (
        "store-timer-babel",
        &[
            ("babel.config.cjs", R11_SHARED_10),
            ("entry.jsx", R11_SHARED_20),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:3:20 solid/no-store-mutation-outside-setter"]),
        &["entry.jsx:3:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "store-timer-project-seed",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const [store] = createStore(() => ({ count: 0 }));
setTimeout(() => { store.count++; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "store-timer-regression-base-control",
        &[
            ("entry.jsx", R11_SHARED_20),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:3:20 solid/no-store-mutation-outside-setter"]),
        &["entry.jsx:3:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "store-timer-return-arg",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const [store] = createStore({ count: 0 });
setTimeout(() => { store.count = Math.abs(-1); });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:3:20 solid/no-store-mutation-outside-setter"]),
        &["entry.jsx:3:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "store-timer-seed-hook-bind",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
import './unused.js';
const [store] = createStore({ count: 0 });
setTimeout(() => { store.count += 2; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            (
                "unused.js",
                r#"import { setReadWatch } from 'solid-js'; export { setReadWatch };"#,
            ),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:20 solid/no-store-mutation-outside-setter"]),
        &["entry.jsx:4:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "store-timer-seed-identifier",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const n = 0;
const [store] = createStore({ count: n });
setTimeout(() => { store.count += 2; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:20 solid/no-store-mutation-outside-setter"]),
        &["entry.jsx:4:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "store-timer-unknown-key",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const key = 'count';
const [store] = createStore({ count: 0 });
setTimeout(() => { store[key] += 2; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:4:20 solid/no-store-mutation-outside-setter"]),
        &["entry.jsx:4:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "switch-fallback-control",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
import { Switch, Match } from 'solid-js';
render(() => <Switch children={<Match when={false}>x</Match>} fallback={<Panel />} />, document.getElementById('app'));
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "then-replaced-global",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
Promise.resolve = () => ({ then() {} });
Promise.resolve(1).then(() => { render(() => <Panel />, document.getElementById('app')); });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "timer-guessed-cancel",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
setTimeout(() => { render(() => <Panel />, document.getElementById('app')); });
for (let handle = 1; handle < 100; ++handle) clearTimeout(handle);
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "timer-replaced-global",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
window.setTimeout = () => 0;
setTimeout(() => { render(() => <Panel />, document.getElementById('app')); });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "try-caught-null",
        &[
            (
                "entry.jsx",
                r#"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { null.field; render(() => <Panel />, document.getElementById('app')); } catch (error) { console.log(error.name); }
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("panel.jsx", R11_SHARED_4),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        None,
        &[],
    ),
    (
        "probe-local-leading",
        &[
            ("entry.jsx", R11_SHARED_21),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "probe-local-leading-babel",
        &[
            (
                "babel.config.cjs",
                r#"module.exports = {};
"#,
            ),
            ("entry.jsx", R11_SHARED_21),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &[],
    ),
    (
        "probe-subscriber-throw",
        &[
            ("entry.jsx", R11_SHARED_5),
            ("index.html", R11_SHARED_3),
            (
                "install.js",
                r#"import { OBSERVE } from 'solid-js';
OBSERVE.diagnostics.subscribe(function () { throw new Error('stop'); });
"#,
            ),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        // Review 12 of lane B, R12-2: the write still throws (with the subscriber's error).
        Some(&["entry.jsx:5:3 solid/no-write-in-pure-computation"]),
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe-timer-bigint-throw",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const [store] = createStore({ n: 0n });
setTimeout(() => { store.n += 1; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &["entry.jsx:3:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "probe-timer-logical-short",
        &[
            (
                "entry.jsx",
                r#"import { createStore } from 'solid-js';
const [store] = createStore({ flag: true });
setTimeout(() => { store.flag ||= false; });
"#,
            ),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&[]),
        &["entry.jsx:3:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "probe-two-timer",
        &[
            ("entry.jsx", R11_SHARED_12),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:3:20 solid/no-store-mutation-outside-setter"]),
        &["entry.jsx:3:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "probe-two-timer-babel",
        &[
            ("babel.config.cjs", R11_SHARED_10),
            ("entry.jsx", R11_SHARED_12),
            ("index.html", R11_SHARED_3),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["entry.jsx:3:20 solid/no-store-mutation-outside-setter"]),
        &["entry.jsx:3:20 solid/no-store-mutation-outside-setter"],
    ),
    (
        "probe-two-timer-glob",
        &[
            ("entry.jsx", R11_SHARED_11),
            ("feature.jsx", R11_SHARED_12),
            ("hidden.mjs", R11_SHARED_19),
            ("index.html", R11_SHARED_3),
            ("loader.js", R11_SHARED_15),
            ("package.json", R11_SHARED_1),
            ("solid-check.json", R11_SHARED_0),
            ("vite.config.js", R11_SHARED_2),
        ],
        Some(&["feature.jsx:3:20 solid/no-store-mutation-outside-setter"]),
        &["feature.jsx:3:20 solid/no-store-mutation-outside-setter"],
    ),
];

/// Runs one [`REVIEW11_FIXTURES`] project under the Vite plugin's and Solid's stubs
/// ([`R11_STUBS`]), with a Babel configuration added where `babel` (none written over).
fn review11(name: &str, files: &[(&str, &str)], babel: bool) -> Vec<String> {
    let mut all: Vec<(&str, &str)> = vec![
        GIT,
        (".gitignore", "node_modules/\n"),
        (
            "node_modules/@solidjs/vite-plugin/package.json",
            r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
        ),
    ];
    all.extend_from_slice(R11_STUBS);
    let (links, plain): (Vec<_>, Vec<_>) = files
        .iter()
        .partition(|(_, text)| text.starts_with("\0symlink:"));
    all.extend(plain);
    if babel
        && !files
            .iter()
            .any(|(path, _)| path.starts_with("babel.config."))
    {
        all.push(("babel.config.cjs", "module.exports = {};\n"));
    }
    let dir = layout(name, &all);
    for (path, text) in links {
        #[cfg(unix)]
        std::os::unix::fs::symlink(&text["\0symlink:".len()..], dir.join(path)).unwrap();
        #[cfg(not(unix))]
        let _ = (path, text);
    }
    let (_, out, err) = run(&dir, &["--no-cache", "--no-types"]);
    std::fs::remove_dir_all(&dir).unwrap();
    out.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let at = words.next()?;
            let rule = words.next_back()?;
            (rule.starts_with("solid/") && at.contains(':')).then(|| format!("{at} {rule}"))
        })
        .chain(
            err.lines()
                .filter(|line| line.contains("panicked"))
                .map(str::to_owned),
        )
        .collect()
}

/// Review 11 of lane B, B5 to B9: each fixture and control answers as pinned
/// ([`REVIEW11_FIXTURES`]): `main`'s report kept where the branch had no proof (B5's unloaded
/// caller and unenumerated consumers, B6's dead, uncalled, queued, late, unloaded or no-op
/// installs, B7's `?raw`, `<base>` and eager glob pages, B8's Babel programs, B9's unknown key,
/// seed, right-hand side and re-exported hook); a withdrawal only on a proof (a bridge evaluated
/// first that never calls the compute, a short-circuit, a bigint throw; review 12, R12-2: a
/// throwing subscriber is none).
#[cfg(unix)]
#[test]
fn review11_fixtures_and_controls() {
    let mut wrong = Vec::new();
    for (name, files, expected, _) in REVIEW11_FIXTURES {
        let Some(expected) = expected else {
            continue;
        };
        let got = review11(&format!("r11-{name}"), files, false);
        if got != *expected {
            wrong.push(format!("{name}: {got:?}, expected {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Review 11 of lane B, B8's invariant: with a Babel configuration, every review 11 fixture
/// (B1 to B9, controls and probes) gives `main`'s output, pinned from `main`'s release build.
#[cfg(unix)]
#[test]
fn review11_babel_gives_main_output() {
    let mut wrong = Vec::new();
    for (name, files, _, main) in REVIEW11_FIXTURES {
        let got = review11(&format!("r11b-{name}"), files, true);
        if got != *main {
            wrong.push(format!("{name}: {got:?}, main {main:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
// review11:end

// review12:begin
/// Review 12 of lane B (`/private/tmp/claude-501/-Users-thomas-dev-solid-toolchain/680a147d-f58e-49f8-91fc-cbd80327ec4c/scratchpad/probes/cases`,
/// and the part's own probes `probe12-*`, run in Chromium under Vite 8.3.5 and
/// `@solidjs/vite-plugin` 3.0.1): each project's files, what the branch answers, and what
/// `main` answers with a Babel configuration added (the last column is main-with-Babel, which
/// can differ from plain `main`: in `bridge-local-component` plain `main` reports
/// `panel.jsx:5:3 solid/no-write-in-pure-computation` and main-with-Babel nothing). R12-1: a bridge withdraws a compute's report
/// alone (a component's body, a root's callback run as written; `refresh: false`); R12-2: a
/// throwing diagnostics subscriber installs nothing; R12-3: a TypeScript import the compile may
/// erase is no first import; R12-4: a module another realm may run (a worker, a service worker,
/// a test, a frame) gets no withdrawal.
#[allow(clippy::type_complexity)]
const REVIEW12_FIXTURES: &[(&str, &[(&str, &str)], &[&str], &[&str])] = &[
    (
        "bridge-local-component",
        &[
            (
                "entry.jsx",
                r##"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "panel.jsx",
                r##"import { createSignal, enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote', value());
  return <p>{value()}</p>;
}
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["panel.jsx:5:3 solid/no-write-in-pure-computation"],
        &[],
    ),
    (
        "bridge-local-component-cold",
        &[
            (
                "entry.jsx",
                r##"import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "panel.jsx",
                r##"import { createSignal, enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote', value());
  return <p>{value()}</p>;
}
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid({ refresh: false })] };
"##,
            ),
        ],
        &[],
        &[],
    ),
    (
        "bridge-page-component",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "panel.jsx",
                r##"import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote', value());
  return <p>{value()}</p>;
}
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "bridge-page-component-cold",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "panel.jsx",
                r##"import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote', value());
  return <p>{value()}</p>;
}
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid({ refresh: false })] };
"##,
            ),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "bridge-page-component-ts",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "panel.jsx",
                r##"import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
function Panel() {
  setValue(1);
  console.log('Panel wrote', value());
  return <p>{value()}</p>;
}
export { Panel };
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "bridge-page-localcomp",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { render } from '@solidjs/web';
import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
function Panel() {
  setValue(1);
  return <p>{value()}</p>;
}
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &[],
    ),
    (
        "bridge-page-memo",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "bridge-page-root",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createRoot, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
try { createRoot(() => { setCount(1); }); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
console.log('count', count());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &[],
    ),
    (
        "nobridge-page-component",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "panel.jsx",
                r##"import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote', value());
  return <p>{value()}</p>;
}
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "nobridge-page-component-cold",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "panel.jsx",
                r##"import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote', value());
  return <p>{value()}</p>;
}
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid({ refresh: false })] };
"##,
            ),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "nobridge-page-localcomp",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { render } from '@solidjs/web';
import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
function Panel() {
  setValue(1);
  return <p>{value()}</p>;
}
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:6:3 solid/no-write-in-pure-computation"],
        &[],
    ),
    (
        "nothrow-page-memo",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "prim-effect",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createDeferred, flush } from 'solid-js';
const [count, setCount] = createSignal(0);
try {
  createEffect(() => { setCount(1); return 0; }, () => {});
  flush();
} catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &["entry.jsx:5:24 solid/no-write-in-pure-computation"],
    ),
    (
        "prim-effect-nob",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createDeferred, flush } from 'solid-js';
const [count, setCount] = createSignal(0);
try {
  createEffect(() => { setCount(1); return 0; }, () => {});
  flush();
} catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:24 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:24 solid/no-write-in-pure-computation"],
    ),
    (
        "prim-render-effect",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createDeferred, flush } from 'solid-js';
const [count, setCount] = createSignal(0);
try {
  createRenderEffect(() => { setCount(1); return 0; }, () => {});
  flush();
} catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &["entry.jsx:5:30 solid/no-write-in-pure-computation"],
    ),
    (
        "prim-render-effect-nob",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createDeferred, flush } from 'solid-js';
const [count, setCount] = createSignal(0);
try {
  createRenderEffect(() => { setCount(1); return 0; }, () => {});
  flush();
} catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:30 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:30 solid/no-write-in-pure-computation"],
    ),
    (
        "prim-signal-fn",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createDeferred, flush } from 'solid-js';
const [count, setCount] = createSignal(0);
try {
  const [d] = createSignal(() => { setCount(1); return 0; }); d();
  flush();
} catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &[],
    ),
    (
        "prim-signal-fn-nob",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createDeferred, flush } from 'solid-js';
const [count, setCount] = createSignal(0);
try {
  const [d] = createSignal(() => { setCount(1); return 0; }); d();
  flush();
} catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &[],
    ),
    (
        "prim-store-fn",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createDeferred, flush } from 'solid-js';
const [count, setCount] = createSignal(0);
try {
  const [s] = createStore(draft => { setCount(1); }, { a: 1 }); s.a;
  flush();
} catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &[],
    ),
    (
        "prim-store-fn-nob",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createDeferred, flush } from 'solid-js';
const [count, setCount] = createSignal(0);
try {
  const [s] = createStore(draft => { setCount(1); }, { a: 1 }); s.a;
  flush();
} catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &[],
    ),
    (
        "throw-page-component",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { render } from '@solidjs/web';
import { Panel } from './panel.jsx';
try { render(() => <Panel />, document.getElementById('app')); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { OBSERVE } from 'solid-js';
OBSERVE.diagnostics.subscribe(function () { throw new Error('subscriber stop'); });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "panel.jsx",
                r##"import { createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export function Panel() {
  setValue(1);
  console.log('Panel wrote', value());
  return <p>{value()}</p>;
}
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
        &["panel.jsx:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "throw-page-memo",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { OBSERVE } from 'solid-js';
OBSERVE.diagnostics.subscribe(function () { throw new Error('subscriber stop'); });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "throw-page-memo-code",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { OBSERVE } from 'solid-js';
OBSERVE.diagnostics.subscribe(function (event) { throw new Error('subscriber saw ' + event.code); });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "ts-elided-installer",
        &[
            (
                "entry.tsx",
                r##"import { Mode } from './install';
import { createMemo, createSignal } from 'solid-js';
const mode: Mode = 'a';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m(), mode); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
export type Mode = 'a' | 'b';
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.tsx:6:3 solid/no-write-in-pure-computation"],
        &["entry.tsx:6:3 solid/no-write-in-pure-computation"],
    ),
    (
        "ts-kept-installer",
        &[
            (
                "entry.tsx",
                r##"import './install';
import type { Mode } from './install';
import { createMemo, createSignal } from 'solid-js';
const mode: Mode = 'a';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m(), mode); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
export type Mode = 'a' | 'b';
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &["entry.tsx:7:3 solid/no-write-in-pure-computation"],
    ),
    (
        "vt-bridged",
        &[
            (
                "entry.jsx",
                r##"import './src/setupTests.js';
import { createMemo, createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export const memo = createMemo(() => {
  setValue(1);
  return value();
});
console.log(memo());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "src/feature.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [value, setValue] = createSignal(0);
export const feature = createMemo(() => {
  setValue(1);
  return value();
});
"##,
            ),
            (
                "src/setupTests.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
globalThis.testSetupLoaded = true;
"##,
            ),
            (
                "test/panel.test.js",
                r##"import { test, expect } from 'vitest';
import { feature } from '../src/feature.js';
test('x', () => { expect(feature()).toBe(7); });
"##,
            ),
            (
                "vite.config.js",
                r##"export default { test: { setupFiles: './src/setupTests.js' } };
"##,
            ),
            (
                "vitest.config.js",
                r##"export default { test: { setupFiles: './src/setupTests.js' } };
"##,
            ),
        ],
        &[
            "entry.jsx:5:3 solid/no-write-in-pure-computation",
            "src/feature.js:4:3 solid/no-write-in-pure-computation",
        ],
        &[
            "entry.jsx:5:3 solid/no-write-in-pure-computation",
            "src/feature.js:4:3 solid/no-write-in-pure-computation",
        ],
    ),
    (
        "worker-shared",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { read } from './shared.js';
console.log('main read', read());
const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
worker.onmessage = event => console.log('worker said: ' + event.data);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "shared.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
export const read = () => m();
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "worker.js",
                r##"import { read } from './shared.js';
try { self.postMessage('read ' + read()); } catch (e) { self.postMessage('caught ' + e.message.slice(0, 60)); }
"##,
            ),
        ],
        &["shared.js:4:3 solid/no-write-in-pure-computation"],
        &["shared.js:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "worker-shared-nobridge",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { read } from './shared.js';
console.log('main read', read());
const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
worker.onmessage = event => console.log('worker said: ' + event.data);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "shared.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
export const read = () => m();
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "worker.js",
                r##"import { read } from './shared.js';
try { self.postMessage('read ' + read()); } catch (e) { self.postMessage('caught ' + e.message.slice(0, 60)); }
"##,
            ),
        ],
        &["shared.js:4:3 solid/no-write-in-pure-computation"],
        &["shared.js:4:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-type-then-bare",
        &[
            (
                "entry.tsx",
                r##"import type { Mode } from './other';
import './install';
const m0: Mode = 'a';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
            (
                "other.ts",
                r##"export type Mode = 'a';
console.log('other');
"##,
            ),
        ],
        &[],
        &["entry.tsx:7:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-inline-type",
        &[
            (
                "entry.tsx",
                r##"import { type Mode } from './install';
const m0: Mode = 'a';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
        ],
        &["entry.tsx:6:3 solid/no-write-in-pure-computation"],
        &["entry.tsx:6:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-typeof",
        &[
            (
                "entry.tsx",
                r##"import { MODE } from './install';
type T = typeof MODE;
const m0: T = 'a';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
        ],
        &["entry.tsx:7:3 solid/no-write-in-pure-computation"],
        &["entry.tsx:7:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-reexport-local",
        &[
            (
                "entry.tsx",
                r##"import { Mode } from './install';
export { Mode };
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
        ],
        &["entry.tsx:6:3 solid/no-write-in-pure-computation"],
        &["entry.tsx:6:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-empty-braces",
        &[
            (
                "entry.tsx",
                r##"import {} from './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
        ],
        &["entry.tsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.tsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-export-star",
        &[
            (
                "entry.tsx",
                r##"export * from './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
        ],
        &[],
        &["entry.tsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-unused-before-bare",
        &[
            (
                "entry.tsx",
                r##"import { X } from './other';
import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
            (
                "other.ts",
                r##"export const X = 1;
console.log('other');
"##,
            ),
        ],
        &["entry.tsx:6:3 solid/no-write-in-pure-computation"],
        &["entry.tsx:6:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-sw-register",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
navigator.serviceWorker.register('/sw.js');
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-test-imports-page",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "entry.test.jsx",
                r##"import './entry.jsx';
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-worker-query",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
import W from './w.js?worker';
new W();
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "w.js",
                r##"import './entry.jsx';
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-worker-unimported-starter",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "other.js",
                r##"new Worker(new URL('./entry.jsx', import.meta.url), { type: 'module' });
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-iframe-html",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><iframe srcdoc="x"></iframe><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-control-memo",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-value-used-late",
        &[
            (
                "entry.tsx",
                r##"import { MODE } from './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
export const mode = MODE;
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
        ],
        &[],
        &["entry.tsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-ts-unused-only",
        &[
            (
                "entry.tsx",
                r##"import { MODE } from './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
console.log(m());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
export type Mode = 'a' | 'b';
export const MODE = 'a';
"##,
            ),
        ],
        &["entry.tsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.tsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "probe12-root-reach-only",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createRoot, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
try { createRoot(() => { setCount(1); }); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
console.log('count', count());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
export const x = enableExternalSource;
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &[],
    ),
    (
        "probe12-root-nobridge",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createRoot, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
try { createRoot(() => { setCount(1); }); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
console.log('count', count());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:4:26 solid/no-write-in-pure-computation"],
        &[],
    ),
];

/// Review 12 of lane B: each fixture and control answers as pinned ([`REVIEW12_FIXTURES`]):
/// `main`'s report kept where a bridge does not wrap the scope (a component's body, a root's
/// callback), where the subscriber only replaces Solid's error, where TypeScript may erase the
/// installer's import, and where another realm may run the module; a withdrawal only of a
/// compute's report under a bridge evaluated first in the page's one realm.
#[cfg(unix)]
#[test]
fn review12_fixtures_and_controls() {
    let mut wrong = Vec::new();
    for (name, files, expected, _) in REVIEW12_FIXTURES {
        let got = review11(&format!("r12-{name}"), files, false);
        if got != *expected {
            wrong.push(format!("{name}: {got:?}, expected {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Review 12 of lane B, the Babel invariant (review 11, B8): with a Babel configuration every
/// review 12 fixture gives `main`'s output.
#[cfg(unix)]
#[test]
fn review12_babel_gives_main_output() {
    let mut wrong = Vec::new();
    for (name, files, _, main) in REVIEW12_FIXTURES {
        let got = review11(&format!("r12b-{name}"), files, true);
        if got != *main {
            wrong.push(format!("{name}: {got:?}, main {main:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
// review12:end

// review13:begin
/// Review 13 of lane B (`/private/tmp/claude-501/-Users-thomas-dev-solid-toolchain/f982ba13-f4f7-4327-9fbf-5d5848f88dec/scratchpad/r13/cases`,
/// run in Chromium under Vite 8.3.5 and `@solidjs/vite-plugin` 3.0.1, and the part's own
/// probes `x-*`): each project's files, what the branch answers, and what `main` (`7a2402433`)
/// answers with a Babel configuration added (main-with-Babel). R13-1: a second page Vite serves
/// from a hidden or gitignored directory (any HTML file under the root but the page) leaves the
/// page no install; R13-2: an installer chain steps only where the specifier names one file
/// under any extension order (Vite's default `.mjs, .js, .mts, .ts, .jsx, .tsx, .json`, the
/// resolver's TypeScript first), a file before a directory's index.
#[allow(clippy::type_complexity)]
const REVIEW13_FIXTURES: &[(&str, &[(&str, &str)], &[&str], &[&str])] = &[
    (
        "r4-hidden-page-inline",
        &[
            (
                ".dev/second.html",
                r##"<!doctype html><html><body><script type="module">
import { read } from '/shared.js';
try { console.log('second read', read()); } catch (e) { console.log('caught second: ' + e.message.slice(0, 60)); }
</script></body></html>
"##,
            ),
            (
                "entry.jsx",
                r##"import './install.js';
import { read } from './shared.js';
console.log('main read', read());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "shared.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return 7;
});
export function read() { return m(); }
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
    ),
    (
        "r4-hidden-page-script",
        &[
            (
                ".pages/second.html",
                r##"<!doctype html><html><body><script type="module" src="/.pages/second.js"></script></body></html>
"##,
            ),
            (
                ".pages/second.js",
                r##"import { read } from '../shared.js';
try { console.log('second read', read()); } catch (e) { console.log('caught second: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "entry.jsx",
                r##"import './install.js';
import { read } from './shared.js';
console.log('main read', read());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "shared.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return 7;
});
export function read() { return m(); }
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
    ),
    (
        "r4-ignored-page",
        &[
            (
                ".gitignore",
                r##"node_modules/
local/
"##,
            ),
            (
                "entry.jsx",
                r##"import './install.js';
import { read } from './shared.js';
console.log('main read', read());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "local/second.html",
                r##"<!doctype html><html><body><script type="module" src="/local/second.js"></script></body></html>
"##,
            ),
            (
                "local/second.js",
                r##"import { read } from '../shared.js';
try { console.log('second read', read()); } catch (e) { console.log('caught second: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "shared.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return 7;
});
export function read() { return m(); }
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
    ),
    (
        "r4-visible-page-inline",
        &[
            (
                "dev/second.html",
                r##"<!doctype html><html><body><script type="module">
import { read } from '/shared.js';
try { console.log('second read', read()); } catch (e) { console.log('caught second: ' + e.message.slice(0, 60)); }
</script></body></html>
"##,
            ),
            (
                "entry.jsx",
                r##"import './install.js';
import { read } from './shared.js';
console.log('main read', read());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "shared.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return 7;
});
export function read() { return m(); }
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
    ),
    (
        "r4-hidden-page",
        &[
            (
                ".pages/second.html",
                r##"<!doctype html><html><body><script type="module" src="/second.js"></script></body></html>
"##,
            ),
            (
                "entry.jsx",
                r##"import './install.js';
import { read } from './shared.js';
console.log('main read', read());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "second.js",
                r##"import { read } from './shared.js';
try { console.log('second read', read()); } catch (e) { console.log('caught second: ' + e.message.slice(0, 60)); }
"##,
            ),
            (
                "shared.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return 7;
});
export function read() { return m(); }
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
    ),
    (
        "x-hidden-htm-upper",
        &[
            (
                ".dev/SECOND.HTM",
                r##"<!doctype html><html><body><script type="module">
import { read } from '/shared.js';
try { console.log('second read', read()); } catch (e) { console.log('caught second: ' + e.message.slice(0, 60)); }
</script></body></html>
"##,
            ),
            (
                "entry.jsx",
                r##"import './install.js';
import { read } from './shared.js';
console.log('main read', read());
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "shared.js",
                r##"import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return 7;
});
export function read() { return m(); }
"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
        &[
            "shared.js:2:8 solid/no-unused-signal",
            "shared.js:4:3 solid/no-write-in-pure-computation",
        ],
    ),
    (
        "r6-ext-js-noop-ts-bridge",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"console.log('js install ran');
export {};
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "r6-ext-jsx-noop-tsx-bridge",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.jsx",
                r##"console.log('jsx install ran');
export {};
"##,
            ),
            (
                "install.tsx",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "r6-ext-mjs-noop-ts-bridge",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.mjs",
                r##"console.log('mjs install ran');
export {};
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "r6-ext-ts-noop-js-bridge",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "install.ts",
                r##"console.log('ts install ran');
export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "r6-explicit-js-from-jsx",
        &[
            (
                "entry.jsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"console.log('js install ran');
export {};
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "r6-explicit-js-from-tsx",
        &[
            (
                "entry.tsx",
                r##"import './install.js';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.tsx"></script></body></html>
"##,
            ),
            (
                "install.js",
                r##"console.log('js install ran');
export {};
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "tsconfig.json",
                r##"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"bundler","jsx":"preserve","jsxImportSource":"solid-js","strict":true,"noEmit":true}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.tsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.tsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "r6-dir-index",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install/index.js",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "install.jsx",
                r##"console.log('jsx install ran');
export {};
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "r6-dir-index-rev",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install/index.js",
                r##"console.log('dir install ran');
export {};
"##,
            ),
            (
                "install.jsx",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "x-two-index",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install/index.js",
                r##"console.log('js install ran');
export {};
"##,
            ),
            (
                "install/index.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "x-json-and-ts",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.json",
                r##"{"a":1}
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
    (
        "x-one-ext",
        &[
            (
                "entry.jsx",
                r##"import './install';
import { createMemo, createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
const m = createMemo(() => {
  setCount(1);
  return count();
});
try { console.log('memo', m()); } catch (e) { console.log('caught: ' + e.message.slice(0, 60)); }
setTimeout(() => console.log('count after', count()), 50);
"##,
            ),
            (
                "index.html",
                r##"<!doctype html><html><head></head><body><main id="app"></main><script type="module" src="/entry.jsx"></script></body></html>
"##,
            ),
            (
                "install.ts",
                r##"import { enableExternalSource } from 'solid-js';
enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });
console.log('bridge installed');
"##,
            ),
            (
                "package.json",
                r##"{"scripts": {"dev": "vite", "build": "vite build"}, "type": "module", "dependencies": {"solid-js": "2.0.4", "@solidjs/web": "2.0.4"}, "devDependencies": {"vite": "8.3.5", "@solidjs/vite-plugin": "3.0.1"}}"##,
            ),
            (
                "solid-check.json",
                r##"{"render":{"generate":"dom","serverRender":false,"hydratable":false}}
"##,
            ),
            (
                "vite.config.js",
                r##"import solid from '@solidjs/vite-plugin';
export default { plugins: [solid()] };
"##,
            ),
        ],
        &[],
        &["entry.jsx:5:3 solid/no-write-in-pure-computation"],
    ),
];

/// Review 13 of lane B: each fixture and control answers as pinned ([`REVIEW13_FIXTURES`]):
/// `main`'s report kept where another page may load the module without the bridge (R13-1) and
/// where Vite may load another file than the installer the resolver found (R13-2); the
/// withdrawal kept where the specifier names one file (`x-one-ext`, a file before a directory's
/// index: `r6-dir-index-rev`).
#[cfg(unix)]
#[test]
fn review13_fixtures_and_controls() {
    let mut wrong = Vec::new();
    for (name, files, expected, _) in REVIEW13_FIXTURES {
        let got = review11(&format!("r13-{name}"), files, false);
        if got != *expected {
            wrong.push(format!("{name}: {got:?}, expected {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Review 13 of lane B, the Babel invariant (review 11, B8): with a Babel configuration every
/// review 13 fixture gives `main`'s output.
#[cfg(unix)]
#[test]
fn review13_babel_gives_main_output() {
    let mut wrong = Vec::new();
    for (name, files, _, main) in REVIEW13_FIXTURES {
        let got = review11(&format!("r13b-{name}"), files, true);
        if got != *main {
            wrong.push(format!("{name}: {got:?}, main {main:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
// review13:end
