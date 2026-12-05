//! `solid/jsx-no-script-url` against the real checker (the typed probe, #80): every report must
//! stand where TypeScript accepts the attribute, so a new diagnostic is never a duplicate of
//! TypeScript's own error. The one type question the rule asks is TypeScript's verdict on the
//! attribute (`Ask::Rejected` for TS2322 starting in it): a value TypeScript types `string` by
//! construction is reported unless it is known to reject it, any other value only where it is
//! known to accept it. The real rule runs through the project store with this type layer, on a
//! scratch project with Solid 2.0.4's own types (the repository's `node_modules`: `pnpm
//! install` first), compiled for the DOM, the server's build not ruled out.
//!
//! Each row's `tsc` column is what `tsc -p . --pretty false` (`typescript@6.0.3`; `strict`, `jsx:
//! preserve`, `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`, `allowJs`,
//! `checkJs`) reported on the row, recorded once from these sources; `reported` is what the
//! rule must then show, by message (`RUNS`, `SUBMITS`, `HELD`). The rows are the shapes #80
//! changed (a known start beside `&&`/`||`, a test of known start, a mode that keeps `href`
//! beside `prop:href`, `xlink:href`, the inert sinks' messages) and the spellings TypeScript
//! rejects, beside the plain reports they must agree with.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

struct Row {
    name: &'static str,
    /// The component's JSX: `(code: string, c: boolean) => …`.
    jsx: &'static str,
    tsc: &'static str,
    /// The messages the rule shows.
    reported: &'static [&'static str],
}

/// Following the URL runs it.
const RUNS: &str = "runs";
/// It runs when the element submits a form.
const SUBMITS: &str = "submits";
/// The attribute holds it.
const HELD: &str = "held";

const ROWS: &[Row] = &[
    Row {
        name: "literal",
        jsx: r#"<a href="javascript:void(0)">x</a>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    Row {
        name: "template",
        jsx: r#"<a href={`javascript:${code}`}>x</a>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    // A known start is truthy: `&&` gives its right operand, `||` keeps it (opus-pr19-r2 3).
    Row {
        name: "and_safe",
        jsx: r#"<a href={`javascript:${code}` && "/safe"}>x</a>"#,
        tsc: "none",
        reported: &[],
    },
    Row {
        name: "or_safe",
        jsx: r#"<a href={`javascript:${code}` || "/safe"}>x</a>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    Row {
        name: "test_known",
        jsx: r#"<a href={`javascript:${code}` ? "/safe" : "/other"}>x</a>"#,
        tsc: "none",
        reported: &[],
    },
    Row {
        name: "conditional",
        jsx: r#"<a href={c ? "javascript:a()" : "/"}>x</a>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    // An imported constant (#115/#125): `./urls` exports `L = "javascript:void(0)"`.
    Row {
        name: "imported",
        jsx: "<a href={L}>x</a>",
        tsc: "none",
        reported: &[RUNS],
    },
    Row {
        name: "upper",
        jsx: r#"<a HREF="javascript:void(0)">x</a>"#,
        tsc: "TS2322",
        reported: &[],
    },
    Row {
        name: "xlink",
        jsx: r#"<svg><a xlink:href="javascript:void(0)" /></svg>"#,
        tsc: "TS2322",
        reported: &[],
    },
    Row {
        name: "svg_href",
        jsx: r#"<svg><a href="javascript:void(0)" /></svg>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    // The server's markup omits `prop:` and keeps `href`; two names, no TS17001. The probe's
    // host leaves the server render unknown (a client-only project would never hold the URL:
    // the DOM sets the property before inserting the link), so the rule is silent here; a
    // known server render reports it (`writers` in solid_check's tests).
    Row {
        name: "prop_beside",
        jsx: r#"<div><a href="javascript:void(0)" prop:href="/">x</a></div>"#,
        tsc: "none",
        reported: &[],
    },
    Row {
        name: "duplicate",
        jsx: r#"<a href="/" href="javascript:void(0)">x</a>"#,
        tsc: "TS17001",
        reported: &[],
    },
    Row {
        name: "cast_number",
        jsx: r#"<a href={"javascript:x" as unknown as number}>x</a>"#,
        tsc: "TS2322 (at the value)",
        reported: &[],
    },
    Row {
        name: "iframe",
        jsx: r#"<div><iframe src="javascript:void(0)" /></div>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    // The element's own attributes leave it inert (opus-pr19-r2 7).
    Row {
        name: "srcdoc",
        jsx: r#"<div><iframe src="javascript:void(0)" srcdoc="<p>x</p>" /></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
    Row {
        name: "sandbox",
        jsx: r#"<div><iframe src="javascript:void(0)" sandbox="" /></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
    Row {
        name: "formaction",
        jsx: r#"<div><button formaction="javascript:void(0)">b</button></div>"#,
        tsc: "none",
        reported: &[SUBMITS],
    },
    Row {
        name: "button_type",
        jsx: r#"<div><button type="button" formaction="javascript:void(0)">b</button></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
    Row {
        name: "input_plain",
        jsx: r#"<div><input formaction="javascript:void(0)" /></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
    Row {
        name: "input_submit",
        jsx: r#"<div><input type="submit" formaction="javascript:void(0)" /></div>"#,
        tsc: "none",
        reported: &[SUBMITS],
    },
    Row {
        name: "cite",
        jsx: r#"<div><q cite="javascript:void(0)">q</q></div>"#,
        tsc: "none",
        reported: &[HELD],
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
    if message.ends_with("the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead.") {
        RUNS
    } else if message.ends_with("the browser runs it as script when this element submits a form to it. For security, don't use `javascript:` URLs: use an event handler instead.") {
        SUBMITS
    } else if message.ends_with("the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL.") {
        HELD
    } else {
        panic!("{message}")
    }
}

#[test]
fn reports_stand_where_typescript_accepts_the_attribute() {
    let root = std::env::temp_dir().join(format!("solid-types-script-url-{}", std::process::id()));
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
    let urls = "export const L = \"javascript:void(0)\";\n";
    let path = root.join("src/urls.ts");
    std::fs::write(&path, urls).unwrap();
    files.push((path.to_string_lossy().into_owned(), urls.to_owned()));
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
                "import {{ L }} from \"./urls\";\nexport const v = (code: string, c: boolean) => {};\nvoid L;\n",
                row.jsx
            ),
            row.tsc,
            row.reported.to_vec(),
        );
    }
    // A file TypeScript does not check: every spelling that lands in the sink is the rule's.
    for (name, jsx, reported) in [
        (
            "nocheck_upper",
            r#"<a HREF="javascript:void(0)">x</a>"#,
            vec![RUNS],
        ),
        (
            "nocheck_xlink",
            r#"<div><svg><a xlink:href="javascript:void(0)" /></svg></div>"#,
            vec![RUNS],
        ),
        (
            "nocheck_and_safe",
            r#"<a href={`javascript:${code}` && "/safe"}>x</a>"#,
            vec![],
        ),
    ] {
        add(
            name,
            format!("// @ts-nocheck\nexport const v = (code: string) => {jsx};\n"),
            "none (unchecked)",
            reported,
        );
    }
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/jsx-no-script-url").expect("the rule");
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
