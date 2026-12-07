//! `solid/components-return-once`'s `<Show>` fix of `a && b` granted by the type layer
//! (`CheckCx::never_blank_renders`, the T-gates of the adviser rulings of 2026-12-07 §4), against
//! tsrs (TypeScript 7) on a scratch project with Solid 2.0.4's own types (the repository's
//! `node_modules`: `pnpm install` first). The fix is offered where TypeScript proves `a` never
//! `0`, `""`, `0n` or `NaN` and every gate holds (`props.open: boolean`, a `createSignal<boolean>`
//! written only booleans, a type parameter constrained to `boolean`); never for `any`, `unknown`,
//! `number`, `{}`, `Object`, a numeric enum, a literal union holding `0` or `""`, an
//! unconstrained type parameter, a cast or a non-null assertion, a user-defined guard, a
//! suppressed error over a producer, a props type declared in a `.d.ts`, an unchecked or
//! `@ts-nocheck` file; nor with no type layer (the fast facts: the fragment alone).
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

struct Row {
    name: &'static str,
    extension: &'static str,
    text: &'static str,
    /// The suggestions with the type layer: `2` granted (the `<Show>` fix), `1` the fragment
    /// alone, `0` none (the rule withholds every fix).
    fixes: usize,
}

const ROWS: &[Row] = &[
    Row {
        name: "prop_boolean",
        extension: "tsx",
        text: "export function A(props: { open: boolean }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "prop_optional_boolean",
        extension: "tsx",
        text: "export function A(props: { open?: boolean | null }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "prop_literals",
        extension: "tsx",
        text: "export function A(props: { mode: \"a\" | \"b\" | 1 | 2n | true }) {\n  return props.mode && <dialog />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "prop_constrained",
        extension: "tsx",
        text: "export function A<T extends boolean>(props: { open: T }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "prop_interface",
        extension: "tsx",
        text: "interface Props { open: boolean }\nexport function A(props: Props) {\n  return props.open && <dialog />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "signal_boolean",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <input type=\"checkbox\" onKeyUp={(e) => setOpen(e.currentTarget.checked)} onClick={() => setOpen((v) => !v)} />;\n}\n",
        fixes: 2,
    },
    // The twins.
    Row {
        name: "prop_any",
        extension: "tsx",
        text: "export function A(props: { open: any }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_unknown",
        extension: "tsx",
        text: "export function A(props: { open: unknown }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_number",
        extension: "tsx",
        text: "export function A(props: { open: number }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_string",
        extension: "tsx",
        text: "export function A(props: { open: string }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_empty_object",
        extension: "tsx",
        text: "export function A(props: { open: {} }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_object",
        extension: "tsx",
        text: "export function A(props: { open: Object }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_structural",
        extension: "tsx",
        text: "export function A(props: { open: { toFixed(): string } }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_enum",
        extension: "tsx",
        text: "enum Mode { Off, On }\nexport function A(props: { open: Mode }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_zero_literal",
        extension: "tsx",
        text: "export function A(props: { open: 0 | 1 }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_empty_literal",
        extension: "tsx",
        text: "export function A(props: { open: \"\" | \"a\" }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_bigint_zero",
        extension: "tsx",
        text: "export function A(props: { open: 0n | 1n }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_unconstrained",
        extension: "tsx",
        text: "export function A<T>(props: { open: T }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_declared",
        extension: "tsx",
        text: "import type { Props } from \"./props\";\nexport function A(props: Props) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_cast",
        extension: "tsx",
        text: "export function A(props: { open: unknown }) {\n  return (props.open as boolean) && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_guarded",
        extension: "tsx",
        text: "function assertOn(v: unknown): asserts v is boolean {}\nexport function A(props: { open: number | boolean }) {\n  assertOn(props.open);\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_nocheck",
        extension: "tsx",
        text: "// @ts-nocheck\nexport function A(props: { open: boolean }) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "prop_unchecked_js",
        extension: "jsx",
        text: "/** @param {{ open: boolean }} props */\nexport function A(props) {\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "signal_any",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen(JSON.parse(\"0\"))} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "signal_cast",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen(0 as unknown as boolean)} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "signal_non_null",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A(props: { v?: boolean }) {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen(props.v!)} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "signal_guarded",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nfunction isOn(v: unknown): v is boolean { return v !== 1; }\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  const w: unknown = 0;\n  return open() && <dialog onDblClick={() => { if (isOn(w)) setOpen(w); }} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "signal_ignored",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  const zero = 0;\n  return open() && <dialog onDblClick={() => {\n    // @ts-ignore\n    setOpen(zero);\n  }} />;\n}\n",
        fixes: 1,
    },
    // The cast is in the `const`'s initializer: `flag` is typed `boolean`, and holds `0`.
    Row {
        name: "signal_const_cast",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  const flag = JSON.parse(\"0\") as boolean;\n  return open() && <dialog onDblClick={() => setOpen(flag)} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "signal_const",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  const flag = 2 > 1;\n  return open() && <dialog onDblClick={() => setOpen(flag)} />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "signal_number",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A(props: { n: number }) {\n  const [open, setOpen] = createSignal(1);\n  return open() && <dialog onDblClick={() => setOpen(props.n)} />;\n}\n",
        fixes: 1,
    },
    // Review B1: a parameter's default, or a later parameter, is the function's own value.
    Row {
        name: "atk_updater_default",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>();\n  return open() && <dialog onDblClick={() => setOpen((v = JSON.parse(\"0\")) => v)} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "atk_updater_second",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen((v, x: boolean = JSON.parse(\"0\")) => x)} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "atk_handler_extra",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={(e, extra: boolean = JSON.parse(\"0\")) => setOpen(extra)} />;\n}\n",
        fixes: 1,
    },
    // Review B2: an import's producer is another module's (a `let` reassigned, a suppression, covariance).
    Row {
        name: "atk_import_let",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nimport { flag } from \"./lib_let\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen(flag)} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "atk_import_ignore",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nimport { zero } from \"./lib_ignore\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen(zero)} />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "atk_import_covariant",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nimport { get } from \"./lib_covariant\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen(get())} />;\n}\n",
        fixes: 1,
    },
    // Review B3: an exported signal: an importer may write it, before the first render
    // settles too (#345: no fix at all).
    Row {
        name: "atk_exported_setter",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport const [open, setOpen] = createSignal(true);\nexport function A() {\n  return open() && <dialog />;\n}\n",
        fixes: 0,
    },
    // Review B4: narrowed where read, re-read on every change: the declared type decides.
    Row {
        name: "atk_narrow_typeof",
        extension: "tsx",
        text: "export function A(props: { open: boolean | number }) {\n  if (typeof props.open === \"number\") return null;\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "atk_narrow_eq",
        extension: "tsx",
        text: "export function A(props: { open: 0 | true }) {\n  if (props.open === 0) return null;\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    Row {
        name: "atk_narrow_discriminant",
        extension: "tsx",
        text: "export function A(props: { kind: \"a\"; open: true } | { kind: \"b\"; open: 0 }) {\n  if (props.kind === \"b\") return null;\n  return props.open && <dialog />;\n}\n",
        fixes: 1,
    },
    // Their twins: the declared type grants; a handler's or updater's first parameter, no default; a module's signal.
    Row {
        name: "grant_narrow_declared",
        extension: "tsx",
        text: "export function A(props: { open: boolean }) {\n  if (props.open === false) return null;\n  return props.open && <dialog />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "grant_handler_first",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <input onKeyUp={(e, _x?: number) => setOpen(e.currentTarget.checked)} />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "grant_updater_first",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen((v) => v)} />;\n}\n",
        fixes: 2,
    },
    Row {
        name: "grant_module_signal",
        extension: "tsx",
        text: "import { createSignal } from \"solid-js\";\nconst [open, setOpen] = createSignal<boolean>(false);\nexport function A() {\n  return open() && <input onKeyUp={(e) => setOpen(e.currentTarget.checked)} />;\n}\n",
        fixes: 2,
    },
];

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

#[test]
fn show_offered_only_where_the_type_grants() {
    let root = std::env::temp_dir().join(format!(
        "solid-types-components-return-once-{}",
        std::process::id()
    ));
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
    for (row, (path, text)) in ROWS.iter().zip(&files) {
        // No type layer: the fragment alone (T0).
        let fast = finals(shown(&project, path, text), text);
        let expected = vec![format!("{} ({})", report(text), row.fixes.min(1))];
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
    for (row, (path, text)) in ROWS.iter().zip(&files) {
        let typed = finals(shown(&project, path, text), text);
        let expected = vec![format!("{} ({})", report(text), row.fixes)];
        if typed != expected {
            wrong.push(format!(
                "{}: typed {typed:?}, expected {expected:?}",
                row.name
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let _ = std::fs::remove_dir_all(&root);
}
