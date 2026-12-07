//! R4b against `typescript@7.0.2`'s types: a computed key F4 cannot tell is told by its type
//! (`Ask::KeyNames`, `Ask::KeyNamesMember`, `Ask::KeyNamesCalled`) only where every value the
//! type admits names nothing F4 reads (`solid_semantic::intrinsics::inert_key_name`), the file
//! is checked and TypeScript reports nothing in it. `solid/no-restated-default-options` reads
//! `Object.prototype` (F4's `ObjectProto`): its restated `ownedWrite: false` is shown only
//! where the module's one opaque key is told. The real rule runs through the project store
//! with this type layer, on a scratch project with Solid 2.0.4's own types (the repository's
//! `node_modules`: `pnpm install` first).
//!
//! The residual, as for every type fact: a JavaScript or `as any` caller, a declaration file
//! that lies, a property written through a cast or a wider alias of its object elsewhere
//! (TypeScript's property covariance: the premise every type answer rests on), a method's
//! parameter narrower than the method type it implements (method bivariance), a cast in
//! another function, a discriminant narrowed before a callback changes it. The rows marked
//! `residual_` pin them as told.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

const SIGNAL: &str = "import { createSignal } from \"solid-js\";\nexport const [a, b] = createSignal(0, { ownedWrite: false });\n";

const SHOWN: &str = "ownedWrite: false";

/// A row's file (`tsx` unless it names its extension), after [`SIGNAL`], and whether the
/// restated option is shown with the type layer's answers (never without).
const ROWS: &[(&str, &str, bool)] = &[
    // Told: numbers, literals whose names are inert, unions of them, null and undefined.
    (
        "number",
        "export const f = (i: number, xs: any) => xs[i];",
        true,
    ),
    (
        "union",
        "export const f = (k: \"a\" | \"b\" | 0 | null | undefined, m: any) => m[k as any];",
        true,
    ),
    (
        "literal",
        "export function f(k: \"label\", m: any) { return m[k]; }",
        true,
    ),
    (
        "bigint",
        "export const f = (k: 1n | boolean, m: any) => m[k as any];",
        true,
    ),
    (
        "enum",
        "enum E { A, B }\nexport const f = (k: E, m: any) => m[k];",
        true,
    ),
    (
        "enum_string",
        "enum S { A = \"a\", B = \"b\" }\nexport const f = (k: S, m: any) => m[k];",
        true,
    ),
    (
        "member",
        "export function f(seg: { type: \"a\" | \"b\" }, m: any) { return m[seg.type]; }",
        true,
    ),
    (
        "called",
        "export function f(t: { index(): number }, xs: any) { return xs[t.index()].x; }",
        true,
    ),
    (
        "const",
        "export function f(s: { focused(): number }, xs: any) { const i = s.focused(); return xs[i]; }",
        true,
    ),
    // Refused: open or unknown types.
    (
        "string",
        "export const f = (k: string, m: any) => m[k];",
        false,
    ),
    ("any", "export const f = (k: any, m: any) => m[k];", false),
    (
        "template",
        "export const f = (k: `on${string}`, m: any) => m[k];",
        false,
    ),
    (
        "generic",
        "export const f = <K extends \"a\">(k: K, m: any) => m[k];",
        false,
    ),
    (
        "keyof",
        "export const f = (k: keyof any, m: any) => m[k];",
        false,
    ),
    (
        "brand",
        "type Id = string & { __id: true };\nexport const f = (k: Id, m: any) => m[k];",
        false,
    ),
    (
        "symbol",
        "export const f = (k: symbol, m: any) => m[k];",
        false,
    ),
    (
        "computed_enum",
        "enum C { A = \"ab\".length }\nexport const f = (k: C, m: any) => m[k];",
        false,
    ),
    // Refused: a literal naming what F4 reads.
    (
        "constructor",
        "export const f = (k: \"constructor\", m: any) => m[k];",
        false,
    ),
    (
        "proto",
        "export const f = (k: \"a\" | \"__proto__\", m: any) => m[k];",
        false,
    ),
    (
        "handler",
        "export const f = (k: \"onclick\", m: any) => m[k];",
        false,
    ),
    (
        "timer",
        "export const f = (k: \"setTimeout\", m: any) => m[k];",
        false,
    ),
    // Refused: a member declared in JavaScript no program checks (its JSDoc type is not
    // enforced on what is written to it); told where a checked file declares it.
    (
        "declared_js",
        "import { seg } from \"./plain.js\";\nexport const f = (m: any) => m[seg.type];",
        false,
    ),
    (
        "declared_ts",
        "import { seg } from \"./typed\";\nexport const f = (m: any) => m[seg.type];",
        true,
    ),
    // An ambient declaration (`declare const`): no checked code writes the value.
    (
        "declared_ambient",
        "import { seg } from \"./ambient\";\nexport const f = (m: any) => m[seg.type];",
        false,
    ),
    (
        "member_open",
        "export function f(seg: { type: string }, m: any) { return m[seg.type]; }",
        false,
    ),
    (
        "called_open",
        "export function f(t: { index(): string }, xs: any) { return xs[t.index()]; }",
        false,
    ),
    // Refused (review): a member read where an `===` narrows it is asked at its declared
    // type, not the narrowed one (a callback or a getter may change it before the read).
    (
        "member_narrowed",
        "export function f(seg: { type: string }, m: any) { if (seg.type === \"a\") return m[seg.type]; }",
        false,
    ),
    (
        "member_narrowed_call",
        "export function f(seg: { type: string }, m: any, g: () => void) { if (seg.type === \"a\") { g(); return m[seg.type]; } }",
        false,
    ),
    // Refused (review): a JSDoc cast in checked JavaScript; a callback over an assertion.
    (
        "jsdoc_cast.jsx",
        "/** @param {string} s @param {any} m */\nexport function f(s, m) { const k = /** @type {\"a\" | \"b\"} */ (s); return m[k]; }",
        false,
    ),
    (
        "jsdoc_number.jsx",
        "/** @param {number} i @param {any} m */\nexport function f(i, m) { return m[i]; }",
        true,
    ),
    (
        "callback_asserted",
        "export function f(o: object, m: any) { (Object.keys(o) as (\"a\" | \"b\")[]).forEach((k) => m[k]); }",
        false,
    ),
    (
        "callback_const",
        "export function f(m: any) { ([\"a\", \"b\"] as const).forEach((k) => m[k]); }",
        true,
    ),
    // The residual, told (documented, the owner's type-grant policy): a cast in another
    // function, a wider alias of the object (property covariance), a discriminant's narrowing.
    (
        "residual_helper_cast",
        "const pick = (s: string) => s as \"a\" | \"b\";\nexport function f(s: string, m: any) { return m[pick(s)]; }",
        true,
    ),
    (
        "residual_covariance",
        "export function f(a: { i: number }, m: any) { const b: { i: number | string } = a; b.i = \"constructor\"; return m[a.i]; }",
        true,
    ),
    (
        "residual_discriminant",
        "type S = { kind: \"a\"; type: \"x\" } | { kind: \"b\"; type: string };\nexport function f(seg: S, m: any) { if (seg.kind === \"a\") return m[seg.type]; }",
        true,
    ),
    (
        "residual_method_bivariance",
        "interface H { run(k: string): void }\nexport const h: H = { run(k: \"a\") { return (globalThis as any).m[k]; } };",
        true,
    ),
    // Refused: an overload's implementation (its parameter's type is no caller's).
    (
        "overload",
        "export function g(k: string, m: any): any;\nexport function g(k: \"a\" | number, m: any): any { return m[k]; }",
        false,
    ),
    // Refused: TypeScript reports something in the file (its types may not hold).
    (
        "reported",
        "export const f = (i: number, xs: any) => xs[i];\nexport const n: number = \"\";",
        false,
    ),
    // Refused: a program that checks nothing (`noCheck`): its types are not enforced.
    (
        "../unchecked/number",
        "export const f = (i: number, xs: any) => xs[i];",
        false,
    ),
    // Refused: JavaScript no program checks (no `checkJs`), whatever its JSDoc.
    (
        "script.jsx",
        "/** @param {number} i */\nexport const f = (i, xs) => xs[i];",
        false,
    ),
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

fn shown(project: &Project<NodeResolver>, path: &str, text: &str) -> bool {
    let file = project.graph().file(path).unwrap();
    let diagnostics = project.diagnostics(file);
    assert!(diagnostics.len() <= 1, "{path}: {diagnostics:?}");
    diagnostics.iter().any(|diagnostic| {
        &text[diagnostic.span.start as usize..diagnostic.span.end as usize] == SHOWN
    })
}

#[test]
fn a_key_is_told_only_by_a_type_that_names_nothing() {
    let root = std::env::temp_dir().join(format!("solid-types-key-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true, "allowJs": true }, "include": ["src"] }"#,
    )
    .unwrap();
    std::fs::create_dir_all(root.join("unchecked")).unwrap();
    std::fs::write(
        root.join("unchecked/tsconfig.json"),
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "noCheck": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true }, "include": ["."] }"#,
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
        .map(|(name, key, _)| {
            let file = if name.contains('.') && !name.starts_with('.') {
                (*name).to_owned()
            } else {
                format!("{name}.tsx")
            };
            let path = root.join("src").join(file);
            // A checked JavaScript row (`jsdoc_*.jsx`) opens with its pragma.
            let text = if name.starts_with("jsdoc_") {
                format!("// @ts-check\n{SIGNAL}{key}\n")
            } else {
                format!("{SIGNAL}{key}\n")
            };
            std::fs::write(&path, &text).unwrap();
            (path.to_string_lossy().into_owned(), text)
        })
        .collect();
    for (name, text) in [
        (
            "plain.js",
            "/** @type {{ type: \"a\" }} */\nexport const seg = globalThis.seg;\n",
        ),
        ("ambient.ts", "export declare const seg: { type: \"a\" };\n"),
        (
            "typed.ts",
            "export const seg: { type: \"a\" } = { type: \"a\" };\n",
        ),
    ] {
        std::fs::write(root.join("src").join(name), text).unwrap();
    }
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
            answers_types: true,
            ..Checks::default()
        },
    );
    project.update_many_owned(files.clone());
    let mut wrong = Vec::new();
    for ((name, _, _), (path, text)) in ROWS.iter().zip(&files) {
        if shown(&project, path, text) {
            wrong.push(format!("{name}: shown without the type layer"));
        }
    }
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    for ((name, _, expected), (path, text)) in ROWS.iter().zip(&files) {
        let typed = shown(&project, path, text);
        if typed != *expected {
            wrong.push(format!("{name}: typed {typed}, expected {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let _ = std::fs::remove_dir_all(&root);
}
