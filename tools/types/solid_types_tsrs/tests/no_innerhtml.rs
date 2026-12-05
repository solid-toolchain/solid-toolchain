//! `solid/no-innerhtml` against the real checker: the one type question it asks is TypeScript's
//! verdict on the attribute (`Ask::Rejected` for TS2322 starting in it: the gate every report
//! needs in a checked file, the conflict's too). It asks no type of the value: a type says what
//! the program claims of a value, not where it comes from (sol-pr20-r2 1), so every way to give
//! outside text a literal type is a row here that TypeScript accepts and the rule reports. The
//! real rule runs through the project store with this type layer, on a scratch project with
//! Solid 2.0.4's own types (the repository's `node_modules`: `pnpm install` first), compiled for
//! the DOM.
//!
//! Each row's `tsc` column is what `tsc -p . --pretty false` (`strict`, `jsx: preserve`,
//! `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`, `allowJs`) reported on the row,
//! recorded once from these sources (TS2322 at the value for `() => string`, at the name
//! otherwise; TS2339 at the tag of an element `JSX.IntrinsicElements` does not declare);
//! `reported` is what the rule must then show. sol-pr20's and sol-pr20-r2's reproducers are
//! rows: the tuple (silent by the constants, with no type asked), the call returning a literal
//! type, `() => string` alone and beside a child, the cast, the annotation over `any`, the
//! declaration-backed call, the pragmas.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

struct Row {
    name: &'static str,
    /// The module's code after the shared imports.
    code: &'static str,
    tsc: &'static str,
    /// The kinds the rule shows.
    reported: &'static [&'static str],
}

const DANGEROUS: &str = "dangerous";
const CONFLICT: &str = "conflict";
const NOT_HTML: &str = "not-html";
const REACT: &str = "react";

const ROWS: &[Row] = &[
    Row {
        name: "prop",
        code: "export const v = (props: { html: string }) => <div innerHTML={props.html} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    // sol-pr20: TypeScript rejects a function there.
    Row {
        name: "function",
        code: "export const v = (html: () => string) => <div innerHTML={html} />;",
        tsc: "TS2322 (at the value)",
        reported: &[],
    },
    // sol-pr20-r2 5: beside a child too (the conflict goes through the same gate).
    Row {
        name: "function_child",
        code: "export const v = (html: () => string) => <div innerHTML={html}><b>kid</b></div>;",
        tsc: "TS2322 (at the value)",
        reported: &[],
    },
    // #73: no conflict where the value is not known (it may print what the children print).
    Row {
        name: "conflict",
        code: "export const v = (props: { html: string }) => <div innerHTML={props.html}><b>kid</b></div>;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "conflict_in_place",
        code: r#"export const v = () => <div innerHTML="<b>x</b>"><b>kid</b></div>;"#,
        tsc: "none",
        reported: &[CONFLICT],
    },
    Row {
        name: "nullable",
        code: "export const v = (props: { html: string | null }) => <div innerHTML={props.html} />;",
        tsc: "TS2322",
        reported: &[],
    },
    // sol-pr20: a constant the constants prove, whatever is written around it.
    Row {
        name: "tuple",
        code: r#"export const v = () => <div innerHTML={(["<b>x</b>", "<i>x</i>"] as const)[0]} />;"#,
        tsc: "none",
        reported: &[],
    },
    // sol-pr20-r2 1: the review's three reproducers.
    Row {
        name: "cast",
        code: r#"export const v = (html: string) => <div innerHTML={html as "<i>trusted</i>"} />;"#,
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "annotated_any",
        code: "declare const input: any;\nconst trusted: \"<i>trusted</i>\" = input;\nexport const v = () => <div innerHTML={trusted} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "declared_call",
        code: "export const v = () => <div innerHTML={read()} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    // Their siblings: every other source of a literal type the program does not prove.
    Row {
        name: "declared_const",
        code: "export const v = () => <div innerHTML={DECLARED} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "augmented",
        code: "export const v = () => <div innerHTML={AUGMENTED} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "double_cast",
        code: r#"export const v = (html: string) => <div innerHTML={html as unknown as "<i>x</i>"} />;"#,
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "const_on_non_literal",
        code: "export const v = (html: string) => <div innerHTML={([html as \"<i>x</i>\"] as const)[0]} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "satisfies",
        code: r#"export const v = (html: any) => <div innerHTML={(html as "<i>x</i>") satisfies "<i>x</i>"} />;"#,
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "generic",
        code: "const cast = <T,>(value: unknown) => value as T;\nexport const v = (html: string) => <div innerHTML={cast<\"<i>x</i>\">(html)} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "overload",
        code: "function pick(key: \"a\"): \"<i>a</i>\";\nfunction pick(key: string): string;\nfunction pick(key: string): string { return LET + key; }\nexport const v = () => <div innerHTML={pick(\"a\")} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "jsdoc",
        code: "export const v = () => <div innerHTML={documented} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    // sol-pr20's call returning a literal type: an annotation, which a caller's cast defeats.
    Row {
        name: "call",
        code: r#"export const v = () => <div innerHTML={((x: "<b>x</b>") => x)("<b>x</b>")} />;"#,
        tsc: "none",
        reported: &[DANGEROUS],
    },
    // An imported `const` string: the module summaries carry it (`./icons` exports
    // `ICON = "<svg></svg>"`), so it is a constant here as in its own module.
    Row {
        name: "imported",
        code: "export const v = () => <div innerHTML={ICON} />;",
        tsc: "none",
        reported: &[],
    },
    Row {
        name: "union",
        code: r#"export const v = (props: { v: "<b>a</b>" | "<i>b</i>" }) => <div innerHTML={props.v} />;"#,
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "enum",
        code: "export const v = () => <div innerHTML={E.A} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "let_export",
        code: "export const v = () => <div innerHTML={LET} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "any",
        code: "export const v = (props: any) => <div innerHTML={props.html} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "mixed",
        code: "declare const c: boolean;\nexport const v = (props: { html: string }) => <div innerHTML={c ? ICON : props.html} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "template_prop",
        code: "export const v = (props: { html: string }) => <div innerHTML={`<b>${props.html}</b>`} />;",
        tsc: "none",
        reported: &[DANGEROUS],
    },
    Row {
        name: "number",
        code: "export const v = () => <p innerHTML={5} />;",
        tsc: "TS2322",
        reported: &[],
    },
    Row {
        name: "text",
        code: r#"export const v = () => <p innerHTML="Hello" />;"#,
        tsc: "none",
        reported: &[NOT_HTML],
    },
    // sol-pr20-r2 5: TypeScript's finding is at the tag (and it checks no attribute of an
    // element it does not know): the rule's, on the attribute, stands beside it.
    Row {
        name: "unknown_tag",
        code: r#"export const v = () => <invalidtag innerHTML="hello" />;"#,
        tsc: "TS2339 (at the tag)",
        reported: &[NOT_HTML],
    },
    Row {
        name: "prop_namespace",
        code: "export const v = (props: { html: string }) => <i prop:innerHTML={props.html} />;",
        tsc: "TS2322",
        reported: &[],
    },
    Row {
        name: "react",
        code: r#"export const v = () => <div dangerouslySetInnerHTML={{ __html: "<b>x</b>" }} />;"#,
        tsc: "TS2322",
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

fn kind(message: &str) -> &'static str {
    if message.starts_with("The innerHTML attribute is dangerous") {
        DANGEROUS
    } else if message.starts_with("The innerHTML attribute should not be used") {
        CONFLICT
    } else if message.starts_with("The string passed to innerHTML") {
        NOT_HTML
    } else if message.starts_with("The dangerouslySetInnerHTML") {
        REACT
    } else {
        panic!("{message}")
    }
}

#[test]
fn typescript_gates_the_rule_and_proves_no_value() {
    let root = std::env::temp_dir().join(format!("solid-types-innerhtml-{}", std::process::id()));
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
    // The modules the rows import: a real constant, a `let`, an enum; a function whose
    // declaration file types it to return a literal while its implementation returns anything
    // (sol-pr20-r2 1); a `declare`d constant with no value in the program; a constant another
    // file's augmentation adds to a module; a JSDoc type over anything.
    let modules: &[(&str, &str)] = &[
        (
            "icons.ts",
            "export const ICON = \"<svg></svg>\";\nexport let LET = \"<b>l</b>\";\nexport enum E { A = \"<b>e</b>\" }\nexport declare const DECLARED: \"<i>trusted</i>\";\n",
        ),
        (
            "declared.d.ts",
            "export declare function read(): \"<i>trusted</i>\";\n",
        ),
        (
            "declared.js",
            "export function read() { return /** @type {any} */ (globalThis).input; }\n",
        ),
        (
            "augment.ts",
            "declare module \"./icons\" { export const AUGMENTED: \"<i>trusted</i>\"; }\nexport {};\n",
        ),
        (
            "documented.js",
            "/** @type {\"<i>trusted</i>\"} */\nexport const documented = /** @type {any} */ (globalThis).input;\n",
        ),
    ];
    let mut files: Vec<(String, String)> = Vec::new();
    for (name, text) in modules {
        let path = root.join("src").join(name);
        std::fs::write(&path, text).unwrap();
        files.push((path.to_string_lossy().into_owned(), (*text).to_owned()));
    }
    let mut expected: Vec<(String, &'static str, Vec<&'static str>)> = Vec::new();
    let mut add = |name: &str, text: String, tsc: &'static str, reported: Vec<&'static str>| {
        let path = root.join(format!("src/{name}.tsx"));
        std::fs::write(&path, &text).unwrap();
        let path = path.to_string_lossy().into_owned();
        files.push((path.clone(), text));
        expected.push((path, tsc, reported));
    };
    for row in ROWS {
        add(
            row.name,
            format!(
                "import {{ ICON, LET, E, DECLARED, AUGMENTED }} from \"./icons\";\nimport {{ read }} from \"./declared\";\nimport {{ documented }} from \"./documented\";\n{}\n",
                row.code
            ),
            row.tsc,
            row.reported.to_vec(),
        );
    }
    // sol-pr20 (pragmas): TypeScript reads the last leading pragma, in line comments only,
    // before the first token; only `// @ts-nocheck` alone leaves the file unchecked.
    let react =
        r#"export const v = () => <div dangerouslySetInnerHTML={{ __html: "<b>x</b>" }} />;"#;
    for (name, pragma, tsc, reported) in [
        ("nocheck", "// @ts-nocheck\n", "none", vec![REACT]),
        (
            "nocheck_check",
            "// @ts-nocheck\n// @ts-check\n",
            "TS2322",
            vec![],
        ),
        ("nocheck_block", "/* @ts-nocheck */\n", "TS2322", vec![]),
        (
            "nocheck_reason",
            "// @ts-nocheck-reason\n",
            "TS2322",
            vec![],
        ),
        (
            "nocheck_prologue",
            "\"use strict\";\n// @ts-nocheck\n",
            "TS2322",
            vec![],
        ),
    ] {
        add(name, format!("{pragma}{react}\n"), tsc, reported);
    }
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/no-innerhtml").expect("the rule");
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
    for (path, tsc, reported) in &expected {
        let file = project.graph().file(path).unwrap();
        let shown: Vec<&str> = project
            .diagnostics(file)
            .iter()
            .map(|diagnostic| kind(&diagnostic.message))
            .collect();
        if &shown != reported {
            wrong.push(format!(
                "{path}: tsc {tsc}, the rule shows {shown:?}, expected {reported:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // Every answer is TypeScript's verdict on an attribute: none unknown.
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    if std::env::var_os("SOLID_KEEP_SCRATCH").is_some() {
        eprintln!("kept: {}", root.display());
        return;
    }
    let _ = std::fs::remove_dir_all(&root);
}
