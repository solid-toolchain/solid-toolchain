//! `solid/prefer-for` against `typescript@7.0.2`'s types (facts-gaps L2): a `.map` child is
//! reported only over a receiver proven an array: with the `<For>` fix over one the facts prove
//! a dense array (`Origins::dense_array`), without a fix over one only the type layer proves
//! (`Ask::ArrayMap` at the `map` token, with `Ask::Checked`: a project checks the module, #171).
//! A custom collection's own `.map` (`<For>` over it renders nothing) is never reported, with
//! or without the type layer; a `createSignal<T[]>` accessor's array only with it. The real
//! rule runs through the project store with this type layer, on a scratch project with Solid
//! 2.0.4's own types (the repository's `node_modules`: `pnpm install` first).

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

struct Row {
    name: &'static str,
    /// The file's extension (`tsx`, or `jsx`: the project allows JavaScript, without `checkJs`).
    extension: &'static str,
    text: &'static str,
    /// What the rule shows without the type layer: the `.map` call's text, and `(fix)`.
    fast: &'static [&'static str],
    /// What it shows with the type layer's answers.
    typed: &'static [&'static str],
}

const ROWS: &[Row] = &[
    // L2's reproducer: `Paginator` has its own `.map`.
    Row {
        name: "pager",
        extension: "tsx",
        text: "class Paginator<T> {\n  constructor(public rows: T[]) {}\n  map<U>(fn: (r: T) => U): U[] { return this.rows.map(fn); }\n}\nexport function List(props: { pager: Paginator<string> }) {\n  return <ul>{props.pager.map((r) => <li>{r}</li>)}</ul>;\n}\n",
        fast: &[],
        typed: &[],
    },
    // A `createSignal<T[]>` accessor's array: only the type layer proves it, and no type is
    // trusted for the fix (#171: the accessor may hold a sparse array).
    Row {
        name: "signal",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function List() {\n  const [rows] = createSignal<string[]>([]);\n  return <ul>{rows().map((r) => <li>{r}</li>)}</ul>;\n}\n",
        fast: &[],
        typed: &["rows().map((r) => <li>{r}</li>)"],
    },
    // An array literal: the facts prove it.
    Row {
        name: "literal",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function List() {\n  const [a] = createSignal(\"a\");\n  return <ul>{[a(), \"b\"].map((r) => <li>{r}</li>)}</ul>;\n}\n",
        fast: &["[a(), \"b\"].map((r) => <li>{r}</li>) (fix)"],
        typed: &["[a(), \"b\"].map((r) => <li>{r}</li>) (fix)"],
    },
    // #171: a type-only proof is reported only in a module TypeScript checks. Under
    // `// @ts-nocheck`, `items` may be given a custom collection with its own `.map`: not
    // reported.
    Row {
        name: "nocheck",
        extension: "tsx",
        text: "// @ts-nocheck\nexport function List(props: { items: string[] }) {\n  return <ul>{props.items.map((r) => <li>{r}</li>)}</ul>;\n}\n",
        fast: &[],
        typed: &[],
    },
    // So in JavaScript without `checkJs`, whatever its JSDoc says.
    Row {
        name: "jsdoc",
        extension: "jsx",
        text: "/** @type {string[]} */\nconst rows = globalThis.rows;\nexport const Rows = () => <ul>{rows.map((r) => <li>{r}</li>)}</ul>;\n",
        fast: &[],
        typed: &[],
    },
    // `// @ts-check` JavaScript, in a project without `checkJs`: the file's own canonical pragma
    // makes TypeScript check it, so `Ask::Checked` reads it as an effective `checkJs` for the
    // file (#188, research T3): reported, as in TypeScript.
    Row {
        name: "jsdoc_checked",
        extension: "jsx",
        text: "// @ts-check\nimport { Show } from \"solid-js\";\n/** @type {string[]} */\nconst rows = globalThis.rows;\nexport const Rows = () => <Show when={rows}><ul>{rows.map((r) => <li>{r}</li>)}</ul></Show>;\n",
        fast: &[],
        typed: &["rows.map((r) => <li>{r}</li>)"],
    },
];

/// The repository's installed package `name` (`packages/compiler/node_modules`), resolved.
fn installed(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../packages/compiler/node_modules")
        .join(name);
    std::fs::canonicalize(&path).unwrap_or_else(|_| {
        panic!(
            "{} is not installed: run `pnpm install --frozen-lockfile` at the repository root",
            path.display()
        )
    })
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target, at).unwrap();
}

#[cfg(windows)]
fn link(target: &Path, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::os::windows::fs::symlink_dir(target, at).unwrap();
}

fn shown(project: &Project<NodeResolver>, path: &str, text: &str) -> Vec<String> {
    let file = project.graph().file(path).unwrap();
    project
        .diagnostics(file)
        .iter()
        .map(|diagnostic| {
            let fix = if diagnostic.suggestions.is_empty() {
                ""
            } else {
                " (fix)"
            };
            format!(
                "{}{fix}",
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize]
            )
        })
        .collect()
}

#[test]
fn reported_only_over_a_proven_array() {
    let root = std::env::temp_dir().join(format!("solid-types-prefer-for-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true, "allowJs": true }, "include": ["src"] }"#,
    )
    .unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    link(&installed("solid-js"), &root.join("node_modules/solid-js"));
    link(
        &installed("@solidjs/web"),
        &root.join("node_modules/@solidjs/web"),
    );
    let files: Vec<(String, String)> = ROWS
        .iter()
        .map(|row| {
            let path = root.join(format!("src/{}.{}", row.name, row.extension));
            std::fs::write(&path, row.text).unwrap();
            (path.to_string_lossy().into_owned(), row.text.to_owned())
        })
        .collect();
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/prefer-for").expect("the rule");
    let mut project = Project::with_checks(
        resolver,
        Checks {
            render: RenderConfig {
                generate: Known::Known(OutputMode::Dom),
                ..Checks::default_render()
            },
            rules: vec![RuleSetting::new(rule, Severity::Warning)],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    project.update_many_owned(files.clone());
    let mut wrong = Vec::new();
    for (row, (path, text)) in ROWS.iter().zip(&files) {
        let fast = shown(&project, path, text);
        if fast != row.fast {
            wrong.push(format!(
                "{path}: fast facts {fast:?}, expected {:?}",
                row.fast
            ));
        }
    }
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    for (row, (path, text)) in ROWS.iter().zip(&files) {
        let typed = shown(&project, path, text);
        if typed != row.typed {
            wrong.push(format!("{path}: typed {typed:?}, expected {:?}", row.typed));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}

/// Runs the rule with the type layer on `files` (paths under a scratch root, with their
/// texts) and returns what it shows in `probed`.
fn typed_run(name: &str, files: &[(&str, &str)], probed: &str) -> Vec<String> {
    let root = std::env::temp_dir().join(format!(
        "solid-types-prefer-for-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let mut sources = Vec::new();
    for (path, text) in files {
        let at = root.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, text).unwrap();
        if !path.ends_with(".json") {
            sources.push((at.to_string_lossy().into_owned(), (*text).to_owned()));
        }
    }
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/prefer-for").expect("the rule");
    let mut project = Project::with_checks(
        resolver,
        Checks {
            render: RenderConfig {
                generate: Known::Known(OutputMode::Dom),
                ..Checks::default_render()
            },
            rules: vec![RuleSetting::new(rule, Severity::Warning)],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    project.update_many_owned(sources);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    let path = root.join(probed).to_string_lossy().into_owned();
    let text = files.iter().find(|(at, _)| *at == probed).unwrap().1;
    let out = shown(&project, &path, text);
    let _ = std::fs::remove_dir_all(&root);
    out
}

/// opus-23 B3: a `// @ts-check` JavaScript file is checked by the programs that hold it, as
/// with `checkJs`, and only by them: under `noCheck`, or outside every config, a custom
/// collection's `.map` (JSDoc typed as an array, given an object with its own `map`) is not
/// reported. Held by a checking program, it is (the `jsdoc_checked` row, #188).
#[test]
fn a_ts_check_pragma_is_check_js_for_its_file_only() {
    const LIST: &str = "// @ts-check\n/** @param {{items: string[]}} props */\nexport function List(props) {\n  return <ul>{props.items.map(item => <li>{item}</li>)}</ul>;\n}\nList({items: {map(render) { return render(\"custom\"); }}});\n";
    const MAP: &str = "props.items.map(item => <li>{item}</li>)";
    let config = |options: &str, include: &str| {
        format!(
            r#"{{"compilerOptions":{{"allowJs":true,"checkJs":false,{options}"noEmit":true,"jsx":"preserve"}},"include":[{include}]}}"#
        )
    };
    let checked = config("", r#""*.jsx""#);
    assert_eq!(
        typed_run(
            "pragma-checked",
            &[("tsconfig.json", &checked), ("list.jsx", LIST)],
            "list.jsx"
        ),
        [MAP]
    );
    let no_check = config(r#""noCheck":true,"#, r#""*.jsx""#);
    assert_eq!(
        typed_run(
            "pragma-nocheck",
            &[("tsconfig.json", &no_check), ("list.jsx", LIST)],
            "list.jsx"
        ),
        Vec::<String>::new()
    );
    let elsewhere = config("", r#""src""#);
    assert_eq!(
        typed_run(
            "pragma-outside",
            &[
                ("tsconfig.json", &elsewhere),
                ("src/index.js", "export const x = 1;\n"),
                ("list.jsx", LIST)
            ],
            "list.jsx"
        ),
        Vec::<String>::new()
    );
}
