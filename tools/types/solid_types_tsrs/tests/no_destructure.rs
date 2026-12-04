//! `solid/no-destructure`'s array-pattern fix against the real checker (#154): `const [first]
//! = props.tags` iterates the value, and `props.tags[0]` is the same read only over an array, so
//! the fix (each element read at its index) is offered only where the type layer proves it:
//! `Ask::ArrayOrTuple` at the member's name (the read's declared type is an `Array`, a
//! `ReadonlyArray` or a tuple holding every index read, not narrowed) and `Ask::Unnarrowed` at
//! each link before it. The pattern is reported either way; without the type layer (the
//! fallback) it never has the fix. The real rule runs through the project store with this type
//! layer, on a scratch project with Solid 2.0.4's own types (the repository's `node_modules`:
//! `pnpm install` first), and every fix it offers goes through the fix gate's type half
//! (`crates/solid_fuzz/typecheck.cjs`: TypeScript accepts the original, so it must accept the
//! fixed source; Node, after `pnpm install`).
//!
//! The rows `set`, `string`, `union` and `tuple` are the fix gate's reproductions
//! (`crates/solid_fuzz/fixes/no-destructure-member-*.tsx`), read from there.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

struct Row {
    name: &'static str,
    /// The module's text; `None`: the reproduction `no-destructure-member-<name>.tsx`.
    text: Option<&'static str>,
    /// Whether the type layer's answers offer the fix.
    fixed: bool,
}

const fn row(name: &'static str, text: &'static str, fixed: bool) -> Row {
    Row {
        name,
        text: Some(text),
        fixed,
    }
}

const fn reproduction(name: &'static str, fixed: bool) -> Row {
    Row {
        name,
        text: None,
        fixed,
    }
}

const ROWS: &[Row] = &[
    // #146's FP-ND1: a `Set` has no `0`.
    reproduction("set", false),
    // A string iterates by code point; `[0]` is a UTF-16 unit.
    reproduction("string", false),
    // A union with a member that is no array.
    reproduction("union", false),
    // A tuple holding every index the pattern reads, a hole among them.
    reproduction("tuple", true),
    reproduction("array", true),
    row(
        "readonly",
        "export function Tags(props: { tags: readonly string[] }) {\n  const [first, second] = props.tags;\n  return <b>{first}{second}</b>;\n}\n",
        true,
    ),
    row(
        "generic_array",
        "export function Tags(props: { tags: Array<string> }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        true,
    ),
    row(
        "arrays",
        "export function Tags(props: { tags: string[] | number[] }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        true,
    ),
    row(
        "readonly_tuple",
        "export function Pair(props: { pair: readonly [string, string?] }) {\n  const [a, b] = props.pair;\n  return <b>{a}{b}</b>;\n}\n",
        true,
    ),
    row(
        "nested",
        "type Inbox = { tags: string[] };\nexport function Tags(props: { inbox: Inbox }) {\n  const [first] = props.inbox.tags;\n  return <b>{first}</b>;\n}\n",
        true,
    ),
    // A rest element at an index the pattern reads: `fixedLength` 1.
    row(
        "variadic_tuple",
        "export function Pair(props: { pair: [string, ...string[]] }) {\n  const [a, b] = props.pair;\n  return <b>{a}{b}</b>;\n}\n",
        false,
    ),
    row(
        "leading_rest",
        "export function Pair(props: { pair: [...string[], number] }) {\n  const [a] = props.pair;\n  return <b>{a}</b>;\n}\n",
        false,
    ),
    // `undefined` is a member (TypeScript rejects the original).
    row(
        "optional",
        "export function Tags(props: { tags?: string[] }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    row(
        "non_null",
        "export function Tags(props: { tags?: string[] }) {\n  const [first] = props.tags!;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    row(
        "iterable",
        "export function Tags(props: { tags: Iterable<string> }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    // Not iterable: TypeScript rejects the original.
    row(
        "array_like",
        "export function Tags(props: { tags: ArrayLike<string> }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    // A subclass may iterate as it likes.
    row(
        "subclass",
        "class List extends Array<string> {}\nexport function Tags(props: { tags: List }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    row(
        "any",
        "export function Tags(props: { tags: any }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    row(
        "unknown_props",
        "export function Tags(props: any) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    row(
        "type_parameter",
        "export function Tags<T extends string[]>(props: { tags: T }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    row(
        "intersection",
        "export function Tags(props: { tags: string[] & { brand: 1 } }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    // Narrowed where the pattern reads it: the JSX reads it later, when nothing narrows.
    row(
        "narrowed_member",
        "export function Tags(props: { tags: string[] | Set<string> }) {\n  if (!Array.isArray(props.tags)) return null;\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    row(
        "narrowed_props",
        "type Props = { kind: \"list\"; tags: string[] } | { kind: \"set\"; tags: Set<string> };\nexport function Tags(props: Props) {\n  if (props.kind !== \"list\") return null;\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    // The same union, not narrowed: a member that is no array.
    row(
        "union_props",
        "type Props = { kind: \"list\"; tags: string[] } | { kind: \"set\"; tags: Set<string> };\nexport function Tags(props: Props) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n",
        false,
    ),
    // What a type assertion or annotation says of the elements would be dropped.
    row(
        "asserted",
        "export function Tags(props: { tags: unknown[] }) {\n  const [first] = props.tags as string[];\n  return <b>{first.length}</b>;\n}\n",
        false,
    ),
    row(
        "annotated",
        "export function Tags(props: { tags: unknown[] }) {\n  const [first]: string[] = props.tags as string[];\n  return <b>{first.length}</b>;\n}\n",
        false,
    ),
    // A rest makes a new array.
    row(
        "rest",
        "export function Tags(props: { tags: string[] }) {\n  const [first, ...others] = props.tags;\n  return <b>{first}{others.length}</b>;\n}\n",
        false,
    ),
];

/// The repository's directory `relative` (from this crate), resolved.
fn repository(relative: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(relative);
    std::fs::canonicalize(&path).unwrap_or_else(|_| panic!("{} is missing", path.display()))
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

/// Each report's pattern, and its fix applied to `text` (`None`: no fix).
fn shown(project: &Project<NodeResolver>, path: &str, text: &str) -> Vec<(String, Option<String>)> {
    let file = project.graph().file(path).unwrap();
    project
        .diagnostics(file)
        .iter()
        .map(|diagnostic| {
            (
                text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned(),
                diagnostic
                    .suggestions
                    .first()
                    .map(|suggestion| suggestion.apply(text)),
            )
        })
        .collect()
}

/// The fix gate's type half on `cases` (name, original, fixed sources): per case, `false`
/// (the original has a diagnostic), `null` (accepted) or the fixed source's first diagnostic.
fn typecheck(cases: &[(String, String, Vec<String>)]) -> Vec<Vec<serde_json::Value>> {
    use std::io::Write;
    let input = serde_json::json!({
        "cases": cases.iter().map(|(name, source, fixed)| serde_json::json!({
            "filename": format!("{name}.tsx"),
            "source": source,
            "fixed": fixed,
        })).collect::<Vec<_>>(),
    });
    let mut child = std::process::Command::new("node")
        .arg(repository("crates/solid_fuzz/typecheck.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("node runs the fix gate's type half");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "typecheck.cjs failed");
    serde_json::from_slice(&output.stdout).expect("the type half's answers")
}

#[test]
fn the_array_fix_only_where_the_types_prove_an_array() {
    let root =
        std::env::temp_dir().join(format!("solid-types-no-destructure-{}", std::process::id()));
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
    let reproductions = repository("crates/solid_fuzz/fixes");
    let files: Vec<(String, String)> = ROWS
        .iter()
        .map(|row| {
            let text = row.text.map_or_else(
                || {
                    std::fs::read_to_string(
                        reproductions.join(format!("no-destructure-member-{}.tsx", row.name)),
                    )
                    .expect("the reproduction")
                },
                str::to_owned,
            );
            let path = root.join(format!("src/{}.tsx", row.name));
            std::fs::write(&path, &text).unwrap();
            (path.to_string_lossy().into_owned(), text)
        })
        .collect();
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/no-destructure").expect("the rule");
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
    // The fallback: every pattern reported, none fixed.
    let mut reported = Vec::new();
    for (row, (path, text)) in ROWS.iter().zip(&files) {
        let fast = shown(&project, path, text);
        if fast.is_empty() || fast.iter().any(|(_, fix)| fix.is_some()) {
            wrong.push(format!("{}: fast facts {fast:?}", row.name));
        }
        reported.push(fast.len());
    }
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    let mut offered = Vec::new();
    for ((row, (path, text)), reported) in ROWS.iter().zip(&files).zip(reported) {
        let typed = shown(&project, path, text);
        let fixes: Vec<String> = typed.iter().filter_map(|(_, fix)| fix.clone()).collect();
        // The same reports, the array pattern's fix only where proven.
        if typed.len() != reported || (row.fixed != !fixes.is_empty()) {
            wrong.push(format!(
                "{}: typed {typed:?}, expected the fix: {}",
                row.name, row.fixed
            ));
        }
        if !fixes.is_empty() {
            offered.push((row.name.to_owned(), text.clone(), fixes));
        }
    }
    // Every fix offered keeps the file type-checking (the fix gate's type half), on an
    // original TypeScript accepts.
    for ((name, _, fixed), verdicts) in offered.iter().zip(typecheck(&offered)) {
        for (fixed, verdict) in fixed.iter().zip(verdicts) {
            if !verdict.is_null() {
                wrong.push(format!("{name}: the fix's types: {verdict}\n{fixed}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(offered.len() >= 7, "{}", offered.len());
    let _ = std::fs::remove_dir_all(&root);
}
