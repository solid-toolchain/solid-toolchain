//! `solid/removed-api`'s JSX part against the real checker: its one type question is
//! TypeScript's verdict on the attribute (`Ask::Rejected` for TS2322 starting in it), so a
//! removed form is reported in a checked file only where TypeScript does not report it there.
//! The real rule runs through the project store with this type layer, on a scratch project with
//! Solid 2.0.4's own types (the repository's `node_modules`: `pnpm install` first), compiled for
//! the DOM. gate-pr32 2's six forms are rows: TypeScript rejects each on a known element.
//!
//! Each row's `tsc` column is what `tsc -p . --pretty false` (`strict`, `jsx: preserve`,
//! `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`, `allowJs`, `checkJs`)
//! reported on the row, recorded once from these sources; `reported` is the attributes the rule
//! must then show.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

struct Row {
    name: &'static str,
    /// `tsx` or `jsx`.
    extension: &'static str,
    code: &'static str,
    tsc: &'static str,
    /// The attribute names the rule reports.
    reported: &'static [&'static str],
}

const ROWS: &[Row] = &[
    // gate-pr32 2: every form, alone on a known element.
    Row {
        name: "class_list",
        extension: "tsx",
        code: "export const v = () => <div classList={{ a: true }} />;",
        tsc: "TS2322 at classList",
        reported: &[],
    },
    Row {
        name: "on",
        extension: "tsx",
        code: "export const v = () => <button on:click={() => {}} />;",
        tsc: "TS2322 at on:click",
        reported: &[],
    },
    Row {
        name: "oncapture",
        extension: "tsx",
        code: "export const v = () => <button oncapture:click={() => {}} />;",
        tsc: "TS2322 at oncapture:click",
        reported: &[],
    },
    Row {
        name: "attr",
        extension: "tsx",
        code: "export const v = () => <div attr:id=\"test\" />;",
        tsc: "TS2322 at attr:id",
        reported: &[],
    },
    Row {
        name: "bool",
        extension: "tsx",
        code: "export const v = () => <button bool:disabled={true} />;",
        tsc: "TS2322 at bool:disabled",
        reported: &[],
    },
    Row {
        name: "use",
        extension: "tsx",
        code: "export const v = () => <input use:activate />;",
        tsc: "TS2322 at use:activate",
        reported: &[],
    },
    // Two on one element: TypeScript's excess-property check names the first only; the second
    // is not reported by it, so the rule reports it.
    Row {
        name: "two",
        extension: "tsx",
        code: "export const v = () => <div classList={{ a: true }} attr:id=\"x\" />;",
        tsc: "TS2322 at classList",
        reported: &["attr:id"],
    },
    // Checked JSX (`checkJs`): the same.
    Row {
        name: "checked_jsx",
        extension: "jsx",
        code: "export const v = () => <div classList={{ a: true }} />;",
        tsc: "TS2322 at classList",
        reported: &[],
    },
    // A hyphenated name: TypeScript admits any (docs/rules/no-unknown-namespaces.md); the
    // build refuses it.
    Row {
        name: "hyphenated",
        extension: "tsx",
        code: "export const v = (f: () => void) => <div on:unit-event={f} />;",
        tsc: "none",
        reported: &["on:unit-event"],
    },
    // An `any` spread: TypeScript checks none of the element's attributes.
    Row {
        name: "any_spread",
        extension: "tsx",
        code: "export const v = (p: any) => <div {...p} classList={{ a: true }} />;",
        tsc: "none",
        reported: &["classList"],
    },
    // `// @ts-nocheck`: unasked.
    Row {
        name: "nocheck",
        extension: "tsx",
        code: "// @ts-nocheck\nexport const v = () => <div classList={{ a: true }} />;",
        tsc: "none",
        reported: &["classList"],
    },
];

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
fn typescript_rejects_the_removed_forms_it_checks() {
    let root = std::env::temp_dir().join(format!("solid-types-removed-{}", std::process::id()));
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
    let mut files: Vec<(String, String)> = Vec::new();
    let mut expected = Vec::new();
    for row in ROWS {
        let path = root.join(format!("src/{}.{}", row.name, row.extension));
        std::fs::write(&path, row.code).unwrap();
        let path = path.to_string_lossy().into_owned();
        files.push((path.clone(), row.code.to_owned()));
        expected.push((path, row));
    }
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/removed-api").expect("the rule");
    let mut project = Project::with_checks(
        resolver,
        Checks {
            render: RenderConfig {
                generate: Known::Known(OutputMode::Dom),
                ..Checks::default_render()
            },
            rules: vec![RuleSetting::new(rule, Severity::Error)],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    project.update_many_owned(files);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    let mut wrong = Vec::new();
    for (path, row) in &expected {
        let file = project.graph().file(path).unwrap();
        let text = project.text(file).unwrap();
        let shown: Vec<&str> = project
            .diagnostics(file)
            .iter()
            .map(|diagnostic| {
                let attribute = &text[diagnostic.span.start as usize..diagnostic.span.end as usize];
                attribute.split(['=', ' ']).next().unwrap_or(attribute)
            })
            .collect();
        if shown != row.reported {
            wrong.push(format!(
                "{}: tsc {}, the rule shows {shown:?}, expected {:?}",
                row.name, row.tsc, row.reported
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    if std::env::var_os("SOLID_KEEP_SCRATCH").is_some() {
        eprintln!("kept: {}", root.display());
        return;
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// sol-pr32 3: a JavaScript file no config holds, in an editor. The type layer's own inferred
/// project does not check JavaScript, whatever the editor's does (`js/ts.implicitProjectConfig
/// .checkJs`, an editor setting): what it leaves unreported proves nothing of the editor's.
/// Recorded from `typescript@6.0.3`'s `tsserver` with `compilerOptionsForInferredProjects`:
/// `checkJs: true` reports TS2305 at `equalFn` and TS2322 at `classList`; `false`, nothing.
/// So the rule reports both only where no inferred project can (`solid-check`: absent) or the
/// editor said its own does not check JavaScript; told nothing, or that it checks, silent.
#[test]
fn an_editors_inferred_project_decides_a_loose_javascript_file() {
    use solid_project::InferredProject::{Absent, CheckJs, Unattested};
    const ENTRY: &str = "import { equalFn } from \"solid-js\";\nexport const eq = equalFn;\nexport const v = <div classList={{ a: true }} />;\n";
    for (inferred, reports) in [
        (Absent, 2),
        (CheckJs(false), 2),
        (Unattested, 0),
        (CheckJs(true), 0),
    ] {
        let root = std::env::temp_dir().join(format!(
            "solid-types-inferred-{}-{}",
            inferred.as_str(),
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(root.join("package.json"), r#"{ "type": "module" }"#).unwrap();
        link(&installed("solid-js"), &root.join("node_modules/solid-js"));
        link(
            &installed("@solidjs/web"),
            &root.join("node_modules/@solidjs/web"),
        );
        link(
            &installed("@solidjs/signals"),
            &root.join("node_modules/@solidjs/signals"),
        );
        let path = root.join("entry.jsx");
        std::fs::write(&path, ENTRY).unwrap();
        let path = path.to_string_lossy().into_owned();
        let resolver = NodeResolver::new(ResolveOptions {
            packages: true,
            ..ResolveOptions::default()
        })
        .with_inferred_project(inferred);
        resolver.set_workspace(vec![root.clone()]);
        let rule = solid_check::rule("solid/removed-api").expect("the rule");
        let mut project = Project::with_checks(
            resolver,
            Checks {
                render: RenderConfig {
                    generate: Known::Known(OutputMode::Dom),
                    ..Checks::default_render()
                },
                rules: vec![RuleSetting::new(rule, Severity::Error)],
                project_rules: Vec::new(),
                ..Checks::default()
            },
        );
        project.update_many_owned(vec![(path.clone(), ENTRY.to_owned())]);
        let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
        let batch = project.type_plan();
        let reply = oracle.answer(&batch);
        assert!(reply.is_ok(), "{reply:?}");
        project.apply_types(&batch, reply);
        let file = project.graph().file(&path).unwrap();
        assert_eq!(
            project.diagnostics(file).len(),
            reports,
            "{}: {:#?}",
            inferred.as_str(),
            project.diagnostics(file)
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
