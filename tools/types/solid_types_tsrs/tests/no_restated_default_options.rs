//! `solid/no-restated-default-options`' TypeScript question against `typescript@7.0.2`: every
//! value form the rule reports is one TypeScript accepts there, so the rule asks the non-gate
//! form (`report_unless_rejected`: TS2322, TS2353, TS2769 starting in the attribute or
//! property): with an answer, nothing is reported on a span TypeScript reports itself. The
//! real rule runs through the project store with this type layer, on a scratch project with
//! Solid 2.0.4's own types (the repository's `node_modules`: `pnpm install` first), compiled
//! for the DOM.
//!
//! Each row's `tsc` column is what `tsc -p . --pretty false` (7.0.2, `strict`, `jsx: preserve`,
//! `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`) reported on the row, recorded
//! once from these sources; `reported` is what the rule must then show.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

const HEADER: &str = "import { For, Show, createMemo, createEffect, createRenderEffect, createSignal, createOptimistic, mapArray } from \"solid-js\";\nimport { For as List } from \"@solidjs/web\";\ndeclare const xs: number[];\n";

struct Row {
    name: &'static str,
    /// The statements after [`HEADER`].
    code: &'static str,
    /// What `tsc` reported on the row (none: it accepts it).
    tsc: &'static str,
    /// The rule's messages there.
    reported: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        name: "for_bare",
        code: "export const v = <For each={xs} keyed>{(x) => <b>{x}</b>}</For>;",
        tsc: "none",
        reported: &["Passing `keyed` restates the default for `<For>`; omit it."],
    },
    Row {
        name: "for_true",
        code: "export const v = <For each={xs} keyed={true}>{(x) => <b>{x}</b>}</For>;",
        tsc: "none",
        reported: &["Passing `keyed={true}` restates the default for `<For>`; omit it."],
    },
    Row {
        name: "for_not0",
        code: "export const v = <For each={xs} keyed={!0}>{(x) => <b>{x}</b>}</For>;",
        tsc: "none",
        reported: &["Passing `keyed={!0}` restates the default for `<For>`; omit it."],
    },
    Row {
        name: "for_const",
        code: "export const v = <For each={xs} keyed={(true as const)}>{(x) => <b>{x}</b>}</For>;",
        tsc: "none",
        reported: &["Passing `keyed={(true as const)}` restates the default for `<For>`; omit it."],
    },
    Row {
        name: "list_alias",
        code: "export const v = <List each={xs} keyed>{(x) => <b>{x}</b>}</List>;",
        tsc: "none",
        reported: &["Passing `keyed` restates the default for `<List>`; omit it."],
    },
    Row {
        name: "show_false",
        code: "export const v = <div>{<Show when={xs.length} keyed={false}><b /></Show>}</div>;",
        tsc: "none",
        reported: &["Passing `keyed={false}` restates the default for `<Show>`; omit it."],
    },
    Row {
        name: "show_not1",
        code: "export const v = <div>{<Show when={xs.length} keyed={!1}><b /></Show>}</div>;",
        tsc: "none",
        reported: &["Passing `keyed={!1}` restates the default for `<Show>`; omit it."],
    },
    Row {
        name: "show_const",
        code: "export const v = <div>{<Show when={xs.length} keyed={false as const}><b /></Show>}</div>;",
        tsc: "none",
        reported: &["Passing `keyed={false as const}` restates the default for `<Show>`; omit it."],
    },
    // TypeScript elaborates an overload failure elsewhere on the element onto `keyed`: TS2769
    // at the attribute, so the rule leaves it to TypeScript.
    Row {
        name: "for_bad_each",
        code: "export const v = <For each={5} keyed>{(x) => <b>{x}</b>}</For>;",
        tsc: "TS2769 at `each` and at `keyed`, TS2322 at the child",
        reported: &[],
    },
    Row {
        name: "for_bad_child",
        code: "export const v = <For each={xs} keyed>{(x: string) => <b>{x}</b>}</For>;",
        tsc: "TS2769 at `keyed` and at the child",
        reported: &[],
    },
    Row {
        name: "memo_lazy",
        code: "export const v = createMemo(() => 1, { lazy: false });",
        tsc: "none",
        reported: &["Passing `lazy: false` restates the default for `createMemo`; omit it."],
    },
    Row {
        name: "memo_sync_named",
        code: "export const v = createMemo(() => 1, { sync: !1, name: \"m\" });",
        tsc: "none",
        reported: &["Passing `sync: !1` restates the default for `createMemo`; omit it."],
    },
    Row {
        name: "memo_transparent",
        code: "export const v = createMemo(() => 1, { transparent: false as const });",
        tsc: "none",
        reported: &[
            "Passing `transparent: false as const` restates the default for `createMemo`; omit it.",
        ],
    },
    // TypeScript's error is on another property: the restated one is still the rule's.
    Row {
        name: "memo_other_property_rejected",
        code: "export const v = createMemo(() => 1, { lazy: false, bogus: 1 });",
        tsc: "TS2769 at `bogus`",
        reported: &["Passing `lazy: false` restates the default for `createMemo`; omit it."],
    },
    Row {
        name: "effects",
        code: "createEffect(() => 1, (v) => { void v; }, { defer: false, schedule: false });\ncreateRenderEffect(() => 1, (v) => { void v; }, { sync: false, transparent: false });",
        tsc: "none",
        reported: &[
            "Passing `defer: false` restates the default for `createEffect`; omit it.",
            "Passing `schedule: false` restates the default for `createEffect`; omit it.",
            "Passing `sync: false` restates the default for `createRenderEffect`; omit it.",
            "Passing `transparent: false` restates the default for `createRenderEffect`; omit it.",
        ],
    },
    Row {
        name: "signals",
        code: "export const a = createSignal(0, { ownedWrite: false });\nexport const b = createSignal(() => 1, { ownedWrite: false });\nexport const c = createOptimistic(0, { ownedWrite: false });",
        tsc: "none",
        reported: &[
            "Passing `ownedWrite: false` restates the default for `createSignal`; omit it.",
            "Passing `ownedWrite: false` restates the default for `createSignal`; omit it.",
            "Passing `ownedWrite: false` restates the default for `createOptimistic`; omit it.",
        ],
    },
    Row {
        name: "map_array",
        code: "export const v = mapArray(() => xs, (x) => x, { keyed: true });",
        tsc: "none",
        reported: &["Passing `keyed: true` restates the default for `mapArray`; omit it."],
    },
    Row {
        name: "map_array_bad_callback",
        code: "export const v = mapArray(() => xs, (x: string) => x, { keyed: true });",
        tsc: "TS2769 at the callback",
        reported: &["Passing `keyed: true` restates the default for `mapArray`; omit it."],
    },
    // Not an option of the value form: TypeScript's (TS2769), and not in the table.
    Row {
        name: "signal_lazy",
        code: "export const v = createSignal(0, { lazy: false });",
        tsc: "TS2769 at `0`",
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
fn reported_forms_are_ones_typescript_accepts() {
    let root = std::env::temp_dir().join(format!("solid-types-restated-{}", std::process::id()));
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
            let text = format!("{HEADER}{}\n", row.code);
            let path = root.join(format!("src/{}.tsx", row.name));
            std::fs::write(&path, &text).unwrap();
            (path.to_string_lossy().into_owned(), text)
        })
        .collect();
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/no-restated-default-options").expect("the rule");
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
    for (row, (path, _)) in ROWS.iter().zip(&files) {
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
