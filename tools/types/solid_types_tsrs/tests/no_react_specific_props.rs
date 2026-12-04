//! `solid/no-react-specific-props`'s TypeScript gate against `typescript@7.0.2` (facts-gaps L4):
//! `className`, `htmlFor` and `key` are reported only where TypeScript does not report TS2322
//! at the attribute (`Ask::Rejected`, the gate form `report_where_accepted`). The real rule runs
//! through the project store with this type layer, on a scratch project with Solid 2.0.4's own
//! types (the repository's `node_modules`: `pnpm install` first), compiled for the DOM.
//!
//! Each row's `tsc` column is what `tsc -p . --pretty false` (7.0.2, `strict`, `jsx: preserve`,
//! `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`, `checkJs`) reported on the
//! row, recorded once from these sources: TypeScript reports the first attribute of an element
//! its JSX type does not declare, alone; `reported` is what the rule must then show.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

struct Row {
    name: &'static str,
    /// The module's text.
    text: &'static str,
    /// The file's extension.
    extension: &'static str,
    /// What `tsc` reported.
    tsc: &'static str,
    /// The attributes the rule reports, by their text.
    reported: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        name: "class",
        text: "export const a = <div className=\"x\" />;\n",
        extension: "tsx",
        tsc: "TS2322 at `className`",
        reported: &[],
    },
    Row {
        name: "html_for",
        text: "export const a = <label htmlFor=\"x\" />;\n",
        extension: "tsx",
        tsc: "TS2322 at `htmlFor`",
        reported: &[],
    },
    Row {
        name: "key",
        text: "export const a = <div key=\"k\" />;\n",
        extension: "tsx",
        tsc: "TS2322 at `key`",
        reported: &[],
    },
    // facts-gaps L4's reproducer: `key` after `className` gets no TS2322 of its own.
    Row {
        name: "all",
        text: "export const a = <div className=\"x\" key=\"k\"><label htmlFor=\"i\">l</label></div>;\n",
        extension: "tsx",
        tsc: "TS2322 at `className`, at `htmlFor`",
        reported: &["key=\"k\""],
    },
    Row {
        name: "key_first",
        text: "export const a = <div id=\"a\" key=\"k\" className=\"x\" />;\n",
        extension: "tsx",
        tsc: "TS2322 at `key`",
        reported: &["className=\"x\""],
    },
    // A spread typed `any`: TypeScript checks none of the element's attributes.
    Row {
        name: "any_spread",
        text: "export const f = (p: any) => <div {...p} className=\"x\" />;\n",
        extension: "tsx",
        tsc: "none",
        reported: &["className=\"x\""],
    },
    Row {
        name: "record_spread",
        text: "export const f = (p: Record<string, string>) => <div {...p} className=\"x\" />;\n",
        extension: "tsx",
        tsc: "TS2322 at `className`",
        reported: &[],
    },
    // JavaScript the `checkJs` program checks.
    Row {
        name: "checked_js",
        text: "export const a = <div className=\"x\" />;\n",
        extension: "jsx",
        tsc: "TS2322 at `className`",
        reported: &[],
    },
    // Files TypeScript does not check: reported unasked.
    Row {
        name: "nocheck",
        text: "// @ts-nocheck\nexport const a = <div className=\"x\" key=\"k\" />;\n",
        extension: "tsx",
        tsc: "none",
        reported: &["className=\"x\"", "key=\"k\""],
    },
    Row {
        name: "nocheck_js",
        text: "// @ts-nocheck\nexport const a = <label htmlFor=\"x\" />;\n",
        extension: "jsx",
        tsc: "none",
        reported: &["htmlFor=\"x\""],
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
fn reported_where_typescript_accepts_them() {
    let root = std::env::temp_dir().join(format!("solid-types-react-props-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true, "allowJs": true, "checkJs": true }, "include": ["src"] }"#,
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
    let rule = solid_check::rule("solid/no-react-specific-props").expect("the rule");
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
