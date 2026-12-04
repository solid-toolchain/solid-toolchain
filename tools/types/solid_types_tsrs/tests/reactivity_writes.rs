//! `solid/reactivity`'s writes kind against `typescript@7.0.2`: a write to a prop is reported
//! only where TypeScript accepts it (the gate form, `report_where_accepted`: TS2540 on a
//! `readonly` prop, TS2339 on a prop the type lacks, ... starting in the written member). The
//! real rule runs through the project store with this type layer, on a scratch project with
//! Solid 2.0.4's own types (the repository's `node_modules`: `pnpm install` first).
//!
//! Each row's `tsc` column is what `tsc -p . --pretty false` (7.0.2, `strict`, `jsx: preserve`,
//! `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`) reported on the row, recorded
//! once from these sources; `reported` is the written members the rule must then show.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

const HEADER: &str = "import { createSignal, merge, omit, type Component } from \"solid-js\";\nconst [s, setS] = createSignal(\"a\");\nexport const w = setS;\n";

struct Row {
    name: &'static str,
    /// The statements after [`HEADER`]; `Child` is rendered by `App`.
    code: &'static str,
    tsc: &'static str,
    reported: &'static [&'static str],
}

const APP: &str = "\nexport const App = () => <Child label={s()} />;";

const ROWS: &[Row] = &[
    Row {
        name: "component_type",
        code: "const Child: Component<{ label?: string; n?: number }> = (props) => { props.label = \"x\"; return <b>{props.label}</b>; };",
        tsc: "none",
        reported: &["props.label"],
    },
    Row {
        name: "annotated",
        code: "function Child(props: { label: string }) { props.label += \"!\"; return <b>{props.label}</b>; }",
        tsc: "none",
        reported: &["props.label"],
    },
    Row {
        name: "merged",
        code: "function Child(props: { label?: string; size?: number }) { const m = merge({ size: 1 }, props); m.size = 2; const o = omit(props, \"size\"); o.label = \"y\"; return <b>{m.size}{o.label}</b>; }",
        tsc: "none",
        reported: &["m.size", "o.label"],
    },
    Row {
        name: "readonly",
        code: "function Child(props: { readonly label: string }) { props.label = \"x\"; return <b>{props.label}</b>; }",
        tsc: "TS2540 at `label`",
        reported: &[],
    },
    Row {
        name: "missing",
        code: "function Child(props: { label: string }) { props.other = 1; return <b>{props.label}</b>; }",
        tsc: "TS2339 at `other`",
        reported: &[],
    },
    Row {
        name: "wrong_type",
        code: "function Child(props: { label: string }) { props.label = 1; return <b>{props.label}</b>; }",
        tsc: "TS2322 at `props.label`",
        reported: &[],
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

#[test]
fn prop_writes_are_reported_only_where_typescript_accepts_them() {
    let root = std::env::temp_dir().join(format!("solid-types-prop-writes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true }, "include": ["src"] }"#,
    )
    .unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    link(&installed("solid-js"), &root.join("node_modules/solid-js"));
    link(
        &installed("@solidjs/web"),
        &root.join("node_modules/@solidjs/web"),
    );
    link(
        &installed("@solidjs/signals"),
        &root.join("node_modules/@solidjs/signals"),
    );
    let files: Vec<(String, String)> = ROWS
        .iter()
        .map(|row| {
            let text = format!("{HEADER}{}{APP}\n", row.code);
            let path = root.join(format!("src/{}.tsx", row.name));
            std::fs::write(&path, &text).unwrap();
            (path.to_string_lossy().into_owned(), text)
        })
        .collect();
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/reactivity").expect("the rule");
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
    // Without answers the gate holds: nothing in a checked file.
    for (path, _) in &files {
        let file = project.graph().file(path).unwrap();
        assert!(project.diagnostics(file).is_empty(), "{path}");
    }
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    let mut wrong = Vec::new();
    for (row, (path, text)) in ROWS.iter().zip(&files) {
        let file = project.graph().file(path).unwrap();
        let shown: Vec<&str> = project
            .diagnostics(file)
            .iter()
            .filter(|diagnostic| {
                diagnostic
                    .message
                    .contains("Solid never sees a write to a prop")
            })
            .map(|diagnostic| &text[diagnostic.span.start as usize..diagnostic.span.end as usize])
            .collect();
        if shown != row.reported {
            wrong.push(format!(
                "{path}: tsc {}, the rule shows {shown:?}, expected {:?}",
                row.tsc, row.reported
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}
