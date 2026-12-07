//! The second review round of `solid/components-return-once`'s type-granted `<Show>` fix
//! (`CheckCx::never_blank_renders`), against tsrs (TypeScript 7) with Solid 2.0.4's own types,
//! under `strict: true` and `strict: false` (so `strictFunctionTypes` off: parameters compared
//! bivariantly). A prop grants only where what importers see is the props parameter's own
//! declared type: the function itself exported, no cast, alias, wrapper, annotation around it
//! (unless the parameter is unannotated: then the annotation types it exactly), no overload
//! (B5, B6). A handler's, `ref`'s or updater's first parameter grants only typed by its
//! context, never annotated (B7). Each refused row beside a granting twin.
//!
//! Each row shows the report's text and its number of suggestions: `(2)` with the `<Show>`
//! fix, `(1)` with the fragment alone, `(0)` where the rule withholds every fix. A write is in
//! a handler of an event only a user fires (#345: any other may run as the render settles).

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

#[allow(dead_code)]
struct Row {
    name: &'static str,
    extension: &'static str,
    text: &'static str,
    /// Granted: the `<Show>` fix with the type layer.
    granted: bool,
    /// The rule reports the final `return` at all (without it, nothing to grant).
    reported: bool,
    /// The rule withholds every fix (#343: a write as the component renders, a `ref`'s; #345:
    /// an exported or escaping setter), typed or not.
    withheld: bool,
}

macro_rules! row {
    ($n:expr, $t:expr, $g:expr) => {
        Row {
            name: $n,
            extension: "tsx",
            text: $t,
            granted: $g,
            reported: true,
            withheld: false,
        }
    };
}
/// A row the rule does not report: no fix of any kind, typed or not.
macro_rules! quiet {
    ($n:expr, $t:expr) => {
        Row {
            name: $n,
            extension: "tsx",
            text: $t,
            granted: false,
            reported: false,
            withheld: false,
        }
    };
}
/// A row the rule reports with no fix at all, typed or not.
macro_rules! withheld {
    ($n:expr, $t:expr) => {
        Row {
            name: $n,
            extension: "tsx",
            text: $t,
            granted: false,
            reported: true,
            withheld: true,
        }
    };
}
const STRICT_ROWS: &[Row] = &[
    row!(
        "a_cast_export",
        "function A(props: { open: true }) {\n  return props.open && <dialog />;\n}\nexport const B = A as (props: { open: number }) => any;\n",
        false
    ),
    row!(
        "a_default_cast",
        "function A(props: { open: true }) {\n  return props.open && <dialog />;\n}\nexport default A as unknown as (props: { open: number }) => any;\n",
        false
    ),
    row!(
        "a_annotated_wider",
        "export const A: (props: { open: number }) => any = (props: { open: 1 }) => {\n  return props.open && <dialog />;\n};\n",
        false
    ),
    row!(
        "a_overload",
        "export function A(props: { open: number }): any;\nexport function A(props: { open: 1 }) {\n  return props.open && <dialog />;\n}\n",
        false
    ),
    row!(
        "a_overload_compat",
        "export function A(props: { open: number | true }): any;\nexport function A(props: { open: true }) {\n  return props.open && <dialog />;\n}\n",
        false
    ),
    row!(
        "a_handler_annot",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean | 1>(true);\n  return open() && <button onClick={(e: MouseEvent & { detail: 1 }) => setOpen(e.detail)} />;\n}\n",
        false
    ),
    withheld!(
        "a_ref_annot",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean | \"x\">(true);\n  return open() && <input ref={(el: HTMLInputElement & { value: \"x\" }) => setOpen(el.value)} />;\n}\n"
    ),
    withheld!(
        "a_export_spec_setter",
        "import { createSignal } from \"solid-js\";\nconst [open, setOpen] = createSignal(true);\nexport { setOpen as s };\nexport function A() {\n  return open() && <dialog />;\n}\n"
    ),
    withheld!(
        "a_export_default_setter",
        "import { createSignal } from \"solid-js\";\nconst [open, setOpen] = createSignal(true);\nexport default setOpen;\nexport function A() {\n  return open() && <dialog />;\n}\n"
    ),
    withheld!(
        "a_export_tuple",
        "import { createSignal } from \"solid-js\";\nconst [open, setOpen] = createSignal(true);\nexport const pair = [open, setOpen] as const;\nexport function A() {\n  return open() && <dialog />;\n}\n"
    ),
    withheld!(
        "a_returned_pair",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal(true);\n  (globalThis as any).s = [open, setOpen];\n  return open() && <dialog />;\n}\n"
    ),
    row!(
        "a_index_sig",
        "export function A(props: { [k: string]: boolean }) {\n  return props.open && <dialog />;\n}\n",
        false
    ),
    row!(
        "a_intersection_num",
        "export function A(props: { open: boolean } & { open: number }) {\n  return props.open && <dialog />;\n}\n",
        false
    ),
    row!(
        "a_mapped_num",
        "type M<T> = { [K in keyof T]: T[K] extends boolean ? number : boolean };\nexport function A(props: M<{ open: boolean }>) {\n  return props.open && <dialog />;\n}\n",
        false
    ),
    // `props!.open` is not read as a prop: the rule does not report it.
    quiet!(
        "a_optional_param",
        "export function A(props?: { open: boolean }) {\n  return props!.open && <dialog />;\n}\n"
    ),
    row!(
        "a_satisfies_export",
        "function A(props: { open: true }) {\n  return props.open && <dialog />;\n}\nconst B: (props: { open: boolean }) => any = A;\nexport { B };\n",
        false
    ),
    row!(
        "a_hoc_export",
        "function A(props: { open: true }) {\n  return props.open && <dialog />;\n}\nconst wrap = <T,>(f: T): any => f;\nexport const B = wrap(A);\n",
        false
    ),
    row!(
        "i_generic",
        "export function A<P extends { open: boolean }>(props: P) {\n  return props.open && <dialog />;\n}\n",
        true
    ),
    row!(
        "i_component_ctx",
        "import type { Component } from \"solid-js\";\nexport const A: Component<{ open: boolean }> = (props) => {\n  return props.open && <dialog />;\n};\n",
        true
    ),
    row!(
        "i_component_ctx_num",
        "import type { Component } from \"solid-js\";\nexport const A: Component<{ open: boolean | number }> = (props) => {\n  return props.open && <dialog />;\n};\n",
        false
    ),
    // TS2774 at the read (a function is always truthy): T2 refuses, a conservative miss.
    row!(
        "i_method_prop",
        "export function A(props: { open(): boolean }) {\n  return props.open && <dialog />;\n}\n",
        false
    ),
    row!(
        "i_class_getter",
        "class P { get open(): boolean { return true; } }\nexport function A(props: P) {\n  return props.open && <dialog />;\n}\n",
        true
    ),
    // Exported as itself and again through a cast: importers of `B` see `open: number`.
    row!(
        "a_exported_and_cast",
        "export function A(props: { open: true }) {\n  return props.open && <dialog />;\n}\nexport const B = A as unknown as (props: { open: number }) => any;\n",
        false
    ),
    // The twins: exported as itself, every form.
    row!(
        "s_prop_boolean",
        "export function A(props: { open: boolean }) {\n  return props.open && <dialog />;\n}\n",
        true
    ),
    row!(
        "s_default_function",
        "export default function A(props: { open: boolean }) {\n  return props.open && <dialog />;\n}\n",
        true
    ),
    row!(
        "s_const_arrow",
        "export const A = (props: { open: true }) => {\n  return props.open && <dialog />;\n};\n",
        true
    ),
    row!(
        "s_handler_plain",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(true);\n  return open() && <input onKeyUp={(e) => setOpen(e.currentTarget.checked)} />;\n}\n",
        true
    ),
];
const LOOSE_ROWS: &[Row] = &[
    row!(
        "l_handler_annot",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean | 1>(true);\n  return open() && <button onClick={(e: MouseEvent & { detail: 1 }) => setOpen(e.detail)} />;\n}\n",
        false
    ),
    withheld!(
        "l_ref_annot",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean | \"x\">(true);\n  return open() && <input ref={(el: HTMLInputElement & { value: \"x\" }) => setOpen(el.value)} />;\n}\n"
    ),
    row!(
        "l_annotated_wider",
        "export const A: (props: { open: number }) => any = (props: { open: 1 }) => {\n  return props.open && <dialog />;\n};\n",
        false
    ),
    row!(
        "l_overload_compat",
        "export function A(props: { open: number | true }): any;\nexport function A(props: { open: true }) {\n  return props.open && <dialog />;\n}\n",
        false
    ),
    row!(
        "l_handler_annot2",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean | 1>(true);\n  return open() && <button onClick={(e: MouseEvent & { currentTarget: HTMLButtonElement; target: Element; detail: 1 }) => setOpen(e.detail)} />;\n}\n",
        false
    ),
    row!(
        "l_ctx_component",
        "import type { Component } from \"solid-js\";\nexport const A: Component<{ open: number }> = (props: { open: 1 }) => {\n  return props.open && <dialog />;\n};\n",
        false
    ),
    row!(
        "l_ctx_component_plain",
        "import type { Component } from \"solid-js\";\nexport const A: Component<{ open: boolean }> = (props) => {\n  return props.open && <dialog />;\n};\n",
        true
    ),
    row!(
        "l_handler_plain",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(true);\n  return open() && <input onKeyUp={(e) => setOpen(e.currentTarget.checked)} />;\n}\n",
        true
    ),
    row!(
        "l_updater_plain",
        "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(true);\n  return open() && <dialog onDblClick={() => setOpen((v) => v)} />;\n}\n",
        true
    ),
    row!(
        "l_prop_boolean",
        "export function A(props: { open: boolean }) {\n  return props.open && <dialog />;\n}\n",
        true
    ),
];
const BASE: &str = r#"{ "compilerOptions": { "strict": STRICT, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true, "allowJs": true }, "include": ["src"] }"#;
#[test]
fn attacks_round2() {
    let mut wrong = run("strict", &BASE.replace("STRICT", "true"), STRICT_ROWS);
    wrong.extend(run("loose", &BASE.replace("STRICT", "false"), LOOSE_ROWS));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
/// The report of the component's final `return`, the last statement of the file's last
/// function: its expression.
fn report(text: &str) -> String {
    let start = text.rfind("\n  return ").unwrap() + "\n  return ".len();
    let end = text.rfind(";\n}").unwrap();
    text[start..end].to_owned()
}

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
            format!(
                "{} ({})",
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize],
                diagnostic.suggestions.len()
            )
        })
        .collect()
}

fn run(tag: &str, config: &str, rows: &[Row]) -> Vec<String> {
    let root =
        std::env::temp_dir().join(format!("solid-types-atk2-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::write(root.join("tsconfig.json"), config).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    link(&installed("solid-js"), &root.join("node_modules/solid-js"));
    link(
        &installed("@solidjs/web"),
        &root.join("node_modules/@solidjs/web"),
    );
    // A props type declared in a declaration file: nothing checks it against what runs.
    std::fs::write(
        root.join("src/props.d.ts"),
        "export interface Props { open: boolean }\n",
    )
    .unwrap();
    // The modules the attack rows import (review B2).
    for (name, text) in [
        (
            "lib_let.ts",
            "export let flag = true;\nflag = JSON.parse(\"0\");\n",
        ),
        (
            "lib_ignore.ts",
            "// @ts-ignore\nexport const zero: boolean = 0;\n",
        ),
        (
            "lib_covariant.ts",
            "const a: boolean[] = [true];\nconst w: (boolean | number)[] = a;\nw[0] = 0;\nexport function get(): boolean {\n  return a[0];\n}\n",
        ),
    ] {
        std::fs::write(root.join("src").join(name), text).unwrap();
    }
    let files: Vec<(String, String)> = rows
        .iter()
        .map(|row| {
            let path = root.join(format!("src/{}.{}", row.name, row.extension));
            std::fs::write(&path, row.text).unwrap();
            (path.to_string_lossy().into_owned(), row.text.to_owned())
        })
        .collect();
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/components-return-once").expect("the rule");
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
    // The reports of the final `return` (an early `return null;` has its own).
    let finals = |shown: Vec<String>, text: &str| -> Vec<String> {
        shown
            .into_iter()
            .filter(|line| line.starts_with(&report(text)))
            .collect()
    };
    for (row, (path, text)) in rows.iter().zip(&files) {
        // No type layer: the fragment alone (T0).
        let fast = finals(shown(&project, path, text), text);
        let expected = if row.reported {
            vec![format!("{} ({})", report(text), usize::from(!row.withheld))]
        } else {
            Vec::new()
        };
        if fast != expected {
            wrong.push(format!(
                "{}: fast facts {fast:?}, expected {expected:?}",
                row.name
            ));
        }
    }
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    for (row, (path, text)) in rows.iter().zip(&files) {
        let typed = finals(shown(&project, path, text), text);
        let expected = if row.reported {
            vec![format!(
                "{} ({})",
                report(text),
                if row.withheld {
                    0
                } else if row.granted {
                    2
                } else {
                    1
                }
            )]
        } else {
            Vec::new()
        };
        if typed != expected {
            wrong.push(format!(
                "{}: typed {typed:?}, expected {expected:?}",
                row.name
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    wrong
}
