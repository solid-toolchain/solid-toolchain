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

/// Research T3's declaration form (#171): a `.map` the type layer proves `Array`'s is reported
/// only when every name the receiver is read through is declared where TypeScript checks it
/// (`Ask::Declared`). An array type JSDoc states in unchecked JavaScript (no `checkJs`, no
/// `// @ts-check`), a declaration file states, or a `declare` states, is given a custom
/// collection with its own `.map` here: `<For>` over it renders nothing.
#[test]
fn reported_only_over_a_receiver_declared_where_typescript_checks_it() {
    const CONFIG: &str = r#"{"compilerOptions":{"allowJs":true,"checkJs":false,"strict":true,"noEmit":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler","target":"esnext"},"include":["src"]}"#;
    const CUSTOM: &str = "{ map(render) { return [render(\"custom\")]; } }";
    let unchecked = format!(
        "/** @type {{string[]}} */\nexport const rows = {CUSTOM};\n/** @returns {{string[]}} */\nexport function getRows() {{ return rows; }}\n"
    );
    let ts_check = format!("// @ts-check\n{unchecked}");
    let nocheck_ts = "// @ts-nocheck\nexport const rows: string[] = { map: (f: any) => [f(\"custom\")] } as any;\nexport function getRows(): string[] { return rows; }\n";
    let checked_ts = "export const rows: string[] = [\"a\"];\nexport function getRows(): string[] { return rows; }\n";
    let declared_ts =
        "export declare const rows: string[];\nexport declare function getRows(): string[];\n";
    let list = |import: &str, receiver: &str| {
        format!(
            "{import}\nexport const List = () => <ul>{{{receiver}.map((r) => <li>{{r}}</li>)}}</ul>;\n"
        )
    };
    let map = |receiver: &str| format!("{receiver}.map((r) => <li>{{r}}</li>)");
    struct Case {
        name: &'static str,
        rows: (&'static str, String),
        import: &'static str,
        receiver: &'static str,
        reported: bool,
    }
    let import = "import { rows, getRows } from \"./rows\";";
    let cases = [
        // The reproducer: JSDoc in JavaScript TypeScript does not check.
        Case {
            name: "unchecked",
            rows: ("rows.js", unchecked.clone()),
            import,
            receiver: "rows",
            reported: false,
        },
        Case {
            name: "unchecked-call",
            rows: ("rows.js", unchecked.clone()),
            import,
            receiver: "getRows().filter(Boolean)",
            reported: false,
        },
        Case {
            name: "unchecked-namespace",
            rows: ("rows.js", unchecked.clone()),
            import: "import * as R from \"./rows\";",
            receiver: "R.rows",
            reported: false,
        },
        Case {
            name: "unchecked-reexport",
            rows: ("rows.js", unchecked.clone()),
            import: "import { rows } from \"./again\";",
            receiver: "rows",
            reported: false,
        },
        // The same file under `// @ts-check` (#188): TypeScript checks the JSDoc against the value.
        Case {
            name: "ts-check",
            rows: ("rows.js", ts_check.clone()),
            import,
            receiver: "rows",
            reported: true,
        },
        Case {
            name: "ts-check-call",
            rows: ("rows.js", ts_check),
            import,
            receiver: "getRows().filter(Boolean)",
            reported: true,
        },
        Case {
            name: "checked",
            rows: ("rows.ts", checked_ts.to_owned()),
            import,
            receiver: "rows",
            reported: true,
        },
        Case {
            name: "nocheck",
            rows: ("rows.ts", nocheck_ts.to_owned()),
            import,
            receiver: "rows",
            reported: false,
        },
        Case {
            name: "declare",
            rows: ("rows.ts", declared_ts.to_owned()),
            import,
            receiver: "rows",
            reported: false,
        },
        Case {
            name: "declare-call",
            rows: ("rows.ts", declared_ts.to_owned()),
            import,
            receiver: "getRows()",
            reported: false,
        },
        // A declaration file.
        Case {
            name: "dts",
            rows: ("rows.d.ts", declared_ts.to_owned()),
            import,
            receiver: "rows",
            reported: false,
        },
        // An optional chain, `??`: every name along it.
        Case {
            name: "chain",
            rows: ("rows.js", unchecked.clone()),
            import: "import { rows } from \"./rows\";\nconst local: string[] = [];",
            receiver: "(local ?? rows)",
            reported: false,
        },
    ];
    let mut wrong = Vec::new();
    for case in &cases {
        let text = list(case.import, case.receiver);
        let again = "export { rows } from \"./rows\";\n";
        let files = [
            ("tsconfig.json", CONFIG),
            (&*format!("src/{}", case.rows.0), case.rows.1.as_str()),
            ("src/again.ts", again),
            ("src/list.tsx", text.as_str()),
        ];
        let shown = typed_run(case.name, &files, "src/list.tsx");
        let expected = if case.reported {
            vec![map(case.receiver)]
        } else {
            Vec::new()
        };
        if shown != expected {
            wrong.push(format!("{}: {shown:?}, expected {expected:?}", case.name));
        }
    }
    // Declared in the file itself: a `declare`, a global from a declaration file, a parameter.
    let local = [
        (
            "declare-local",
            "declare const rows: string[];",
            "rows",
            false,
        ),
        ("global-dts", "", "globalRows", false),
        (
            "props",
            "export const Other = (props: { items: string[] }) => <ul>{props.items.map((r) => <li>{r}</li>)}</ul>;",
            "",
            true,
        ),
    ];
    for (name, header, receiver, reported) in local {
        let text = if receiver.is_empty() {
            format!("{header}\n")
        } else {
            list(header, receiver)
        };
        let files = [
            ("tsconfig.json", CONFIG),
            ("src/globals.d.ts", "declare const globalRows: string[];\n"),
            ("src/list.tsx", text.as_str()),
        ];
        let shown = typed_run(name, &files, "src/list.tsx");
        let expected = match (reported, receiver.is_empty()) {
            (false, _) => Vec::new(),
            (true, true) => vec!["props.items.map((r) => <li>{r}</li>)".to_owned()],
            (true, false) => vec![map(receiver)],
        };
        if shown != expected {
            wrong.push(format!("{name}: {shown:?}, expected {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// An `Ask::Declared` answer reads the declaring file's pragmas, which its declaration emit
/// does not show: an edit adding or removing `// @ts-check` there asks the importer again
/// (no signature cutoff), and the report follows. Removing it must withdraw the report.
#[test]
fn a_pragma_edit_in_the_declaring_file_asks_again() {
    const CONFIG: &str = r#"{"compilerOptions":{"allowJs":true,"checkJs":false,"strict":true,"noEmit":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler","target":"esnext"},"include":["src"]}"#;
    const ROWS: &str = "/** @type {string[]} */\nexport const rows = [\"a\"];\n";
    const LIST: &str = "import { rows } from \"./rows\";\nexport const List = () => <ul>{rows.map((r) => <li>{r}</li>)}</ul>;\n";
    const MAP: &str = "rows.map((r) => <li>{r}</li>)";
    let root = std::env::temp_dir().join(format!(
        "solid-types-prefer-for-pragma-edit-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(root.join("tsconfig.json"), CONFIG).unwrap();
    let rows = root.join("src/rows.js");
    let list = root.join("src/list.tsx");
    std::fs::write(&rows, ROWS).unwrap();
    std::fs::write(&list, LIST).unwrap();
    let rows_path = rows.to_string_lossy().into_owned();
    let list_path = list.to_string_lossy().into_owned();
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
    project.update_many_owned(vec![
        (rows_path.clone(), ROWS.to_owned()),
        (list_path.clone(), LIST.to_owned()),
    ]);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let mut pass = |project: &mut Project<NodeResolver>| {
        let batch = project.type_plan();
        let reply = oracle.answer(&batch);
        assert!(reply.is_ok(), "{reply:?}");
        project.apply_types(&batch, reply);
    };
    pass(&mut project);
    assert_eq!(shown(&project, &list_path, LIST), Vec::<String>::new());
    for (text, expected) in [
        (format!("// @ts-check\n{ROWS}"), vec![MAP]),
        (ROWS.to_owned(), Vec::new()),
    ] {
        std::fs::write(&rows, &text).unwrap();
        project.update(&rows_path, &text);
        pass(&mut project);
        assert_eq!(shown(&project, &list_path, LIST), expected, "{text:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
