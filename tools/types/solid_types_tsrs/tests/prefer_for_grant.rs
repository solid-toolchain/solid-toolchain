//! `solid/prefer-for`'s `<For>` fix over a typed props list (#232 (b), `CheckCx::primitive_items_grant`),
//! against tsrs (TypeScript 7) on a scratch project with Solid 2.0.4's own types (the
//! repository's `node_modules`: `pnpm install` first). A row that converts its item
//! (`{item}`, `title={item}`) gets the fix over `Array.from(props.items)` or `[...props.items]`
//! only where TypeScript proves the member declared an array of primitives
//! (`Ask::PrimitiveItemsMember`: `string`, `number`, `bigint`, `boolean`, their literals, `null`,
//! `undefined`, and unions of those) and every T-gate holds; never for `any`, `unknown`, a type
//! parameter (constrained or not), `object`, `{}`, `String`, a branded intersection, an enum,
//! `symbol`, a template literal, a tuple, a `Set`, an optional member, a cast, a props type
//! declared in a `.d.ts`, an unchecked or `@ts-nocheck` file, or a type error at the receiver;
//! nor with no type layer (the fast facts: the report alone).
//!
//! Each row shows the `.map` call's report and its number of suggestions: `(1)` with the fix,
//! `(0)` without. The host attests `hydratable: false` (#232 (c) keeps a prop's list unproven
//! under hydration).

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
    /// The suggestions with the type layer: `1` granted, `0` withheld.
    fixes: usize,
}

const ROWS: &[Row] = &[
    Row {
        name: "string",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "number",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: number[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    // A bigint is no JSX child Solid's types accept (TS2322 over the exporting statement):
    // withheld; converted by a pure built-in, granted.
    Row {
        name: "bigint",
        extension: "tsx",
        text: "export function List(props: { items: bigint[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "bigint_string",
        extension: "tsx",
        text: "export function List(props: { items: (bigint | 2n)[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{String(item)}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "boolean",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: Array<boolean> }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "readonly",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: readonly string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "literals",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: (\"a\" | \"b\" | 1 | true)[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "nullish",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: (string | number | null | undefined)[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "alias",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: Row[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    // `Array.from` of a union of arrays is TS2769 (no overload): withheld; a spread of it, granted.
    Row {
        name: "arrays",
        extension: "tsx",
        text: "export function List(props: { items: string[] | ReadonlyArray<number> }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "arrays_spread",
        extension: "tsx",
        text: "export function List(props: { items: string[] | ReadonlyArray<number> }) {\n  return <ul>{[...props.items].map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "any",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: any[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "unknown",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: unknown[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "any_list",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: any }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "unknown_list",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: unknown }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "object",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: object[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "empty_object",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: {}[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "wrapper",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: String[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "branded",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: (string & { __brand: \"id\" })[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "enum",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: Mode[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "symbol",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: symbol[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "template",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: `a${string}`[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "tuple",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: [string, number] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "optional",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items?: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "set",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: Set<string> }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "mixed",
        extension: "tsx",
        text: "type Row = string;\nenum Mode { Off, On }\nexport function List(props: { items: (string | { toString(): string })[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    // Other receivers and slots.
    Row {
        name: "spread",
        extension: "tsx",
        text: "export function List(props: { items: string[] }) {\n  return <ul>{[...props.items].map((item) => <li title={item}>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "indexed",
        extension: "tsx",
        text: "export function List(props: { items: number[] }) {\n  return <ul>{Array.from(props.items).map((item, i) => <li title={`${i}`}>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "interface",
        extension: "tsx",
        text: "interface Props { items: string[] }\nexport function List(props: Props) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    // Type parameters, whatever their constraint.
    Row {
        name: "generic",
        extension: "tsx",
        text: "export function List<T>(props: { items: T[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{String(item)}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "generic_string",
        extension: "tsx",
        text: "export function List<T extends string>(props: { items: T[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    // A cast (the facts refuse it), a type error at the receiver, a `.d.ts` props type, an
    // unchecked file.
    Row {
        name: "cast",
        extension: "tsx",
        text: "export function List(props: { items: unknown }) {\n  return <ul>{Array.from(props.items as string[]).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "error",
        extension: "tsx",
        text: "export function List(props: { items: number }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "declared",
        extension: "tsx",
        text: "import type { Props } from \"./props\";\nexport function List(props: Props) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "nocheck",
        extension: "tsx",
        text: "// @ts-nocheck\nexport function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "unchecked_js",
        extension: "jsx",
        text: "/** @param {{ items: string[] }} props */\nexport function List(props) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    // Review probes (opus-type-grant): the member as TypeScript declares it, however spelled.
    // An annotated binding: the parameter typed by it, exactly.
    Row {
        name: "component_type",
        extension: "tsx",
        text: "import type { Component } from \"solid-js\";\nexport const List: Component<{ items: string[] }> = (props) => <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n",
        fixes: 1,
    },
    // Declaration merging: TypeScript checks callers against the merged type.
    Row {
        name: "merged",
        extension: "tsx",
        text: "interface Props { items: string[] }\ninterface Props { other?: number }\nexport function List(props: Props) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    Row {
        name: "readonly_member",
        extension: "tsx",
        text: "interface Props { readonly items: string[] }\nexport function List(props: Props) {\n  return <ul>{[...props.items].map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    // A union of props types: the property's type is the union of its arrays.
    Row {
        name: "props_union",
        extension: "tsx",
        text: "export function List(props: { items: string[] } | { items: number[] }) {\n  return <ul>{[...props.items].map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 1,
    },
    // An index signature declares no property `items` (`getTypeOfPropertyOfType`: none).
    Row {
        name: "index_signature",
        extension: "tsx",
        text: "export function List(props: { [key: string]: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    // A string member is no array type (its characters would be primitives, but no is no).
    Row {
        name: "string_or_list",
        extension: "tsx",
        text: "export function List(props: { items: string | string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    // `mergeProps`, `splitProps`: the props handed to a call (T5), the receiver no parameter's member.
    Row {
        name: "merge_props",
        extension: "tsx",
        text: "import { mergeProps } from \"solid-js\";\nexport function List(props: { items: string[] }) {\n  const merged = mergeProps({ items: [] as string[] }, props);\n  return <ul>{Array.from(merged.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    Row {
        name: "split_props",
        extension: "tsx",
        text: "import { splitProps } from \"solid-js\";\nexport function List(props: { items: string[]; other: number }) {\n  const [local] = splitProps(props, [\"items\"]);\n  return <ul>{Array.from(local.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        fixes: 0,
    },
    // `any` from `JSON.parse`, rendered here: a caller the module shows (T6).
    Row {
        name: "caller_any",
        extension: "tsx",
        text: "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\nexport const App = () => <List items={JSON.parse(\"[{}]\")} />;\n",
        fixes: 0,
    },
];

/// The `.map` call's report text in `text`: from `Array.from(` or `[...` to the end of the call.
fn report(text: &str) -> String {
    let start = text
        .find("Array.from(")
        .or_else(|| text.find("[..."))
        .unwrap();
    let end = text[start..].find(")}</ul>").unwrap() + start + 1;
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
fn for_offered_only_where_the_type_proves_the_items_primitive() {
    let root = std::env::temp_dir().join(format!(
        "solid-types-prefer-for-grant-{}",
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
        "export interface Props { items: string[] }\n",
    )
    .unwrap();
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
                hydratable: Known::Known(false),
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
        // No type layer: the report alone (T0).
        let fast = shown(&project, path, text);
        let expected = vec![format!("{} (0)", report(text))];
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
        let typed = shown(&project, path, text);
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
