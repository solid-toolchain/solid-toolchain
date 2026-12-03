//! `solid/style-prop`'s TypeScript gate against `typescript@7.0.2`: a camelCase style key is
//! reported only where TypeScript does not report TS2353 or TS2561 on it (`Ask::Rejected`, the
//! gate form `report_where_accepted`, asked at the property: a computed key's `[` included).
//! The real rule runs through the project store with this type layer, on a scratch project with
//! Solid 2.0.4's own types (the repository's `node_modules`: `pnpm install` first), compiled
//! for the DOM.
//!
//! Each row's `tsc` column is what `tsc -p . --pretty false` (7.0.2, `strict`, `jsx: preserve`,
//! `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`, `checkJs`) reported on the
//! row's key, recorded once from these sources; `reported` is what the rule must then show.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

struct Row {
    name: &'static str,
    /// The element, in `export const v = …;`.
    jsx: &'static str,
    /// What `tsc` reported on the key (none: it accepts it).
    tsc: &'static str,
    /// The rule's messages there.
    reported: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        name: "camel",
        jsx: r#"<div style={{ fontSize: "10px" }} />"#,
        tsc: "TS2561",
        reported: &[],
    },
    Row {
        name: "vendor",
        jsx: r#"<div style={{ WebkitTransform: "none", color: "red" }} />"#,
        tsc: "TS2561",
        reported: &[],
    },
    Row {
        name: "computed",
        jsx: r#"<div style={{ [K]: "1px" }} />"#,
        tsc: "TS2353 (at `[`)",
        reported: &[],
    },
    Row {
        name: "svg",
        jsx: r#"<svg style={{ strokeWidth: 1 }} />"#,
        tsc: "TS2561",
        reported: &[],
    },
    Row {
        name: "unknown",
        jsx: r#"<div style={{ unknownStyleProp: "1px" }} />"#,
        tsc: "TS2353",
        reported: &[],
    },
    Row {
        name: "spaced",
        jsx: r#"<div style={{ "fontSize ": "1px" }} />"#,
        tsc: "TS2353",
        reported: &[],
    },
    // The `-${string}` index signature takes these: TypeScript reports nothing, the rule does.
    Row {
        name: "index_signature",
        jsx: r#"<div style={{ "-webkitX": "1" }} />"#,
        tsc: "none",
        reported: &["-webkitX is not a valid CSS property."],
    },
    Row {
        name: "index_signature_rename",
        jsx: r#"<div style={{ "-webkitTransform": "none" }} />"#,
        tsc: "none",
        reported: &["Use -webkit-transform instead of -webkitTransform."],
    },
    // A value TypeScript rejects (TS2322 at the key) is not a duplicate of the key report.
    Row {
        name: "value_rejected",
        jsx: r#"<div style={{ "-webkitX": true }} />"#,
        tsc: "TS2322",
        reported: &["-webkitX is not a valid CSS property."],
    },
    // An element TypeScript does not know (TS2339 at the tag): it checks no attribute.
    Row {
        name: "custom_element",
        jsx: r#"<my-el style={{ fontSize: "1px" }} />"#,
        tsc: "TS2339 (at the tag)",
        reported: &["Use font-size instead of fontSize."],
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
fn keys_are_reported_where_typescript_accepts_them() {
    let root = std::env::temp_dir().join(format!("solid-types-style-{}", std::process::id()));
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
    // Each row as a `.tsx` and as a `.jsx` its `checkJs` program checks (named apart: of two
    // files with one base name, TypeScript keeps the `.tsx` and leaves the `.jsx` out).
    let files: Vec<(String, String)> = ROWS
        .iter()
        .flat_map(|row| {
            let text = format!("const K = \"fontSize\";\nexport const v = {};\n", row.jsx);
            [("", "tsx"), ("_js", "jsx")].map(|(suffix, extension)| {
                let path = root.join(format!("src/{}{suffix}.{extension}", row.name));
                std::fs::write(&path, &text).unwrap();
                (path.to_string_lossy().into_owned(), text.clone())
            })
        })
        .collect();
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/style-prop").expect("the rule");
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
    for (index, (path, _)) in files.iter().enumerate() {
        let row = &ROWS[index / 2];
        let file = project.graph().file(path).unwrap();
        let shown: Vec<String> = project
            .diagnostics(file)
            .iter()
            .map(|diagnostic| diagnostic.message.clone())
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
