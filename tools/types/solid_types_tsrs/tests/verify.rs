//! A fix offered only where the edited file type-checks (research 2.3, T1; the fix gates of T4),
//! and TypeScript's report on a span whatever its code (T2), against tsrs (TypeScript 7):
//!
//! - what `getSemanticDiagnostics` lists for a file and for an overlay of it (its order, what
//!   it merges), the premise of the comparison (`Ask::Verify`);
//! - the comparison on fixes made by a probe rule: clean, breaking, shifting an error, and
//!   removing one error while adding another with the same text elsewhere (which a multiset of
//!   (code, message) alone would call clean);
//! - `solid/style-prop`'s string fix over a property whose type takes only keywords (#69 item
//!   2): offered where it type-checks (`position: fixed`), withheld where TypeScript rejects
//!   the value (`position: fixd`), withheld with no type layer, offered unasked in a file no
//!   program checks;
//! - `Ask::Reported` (the gate `report_where_unreported`) and `Ask::Checked` left unasked under
//!   a canonical `// @ts-check` (#188).
//!
//! The style rows use Solid 2.0.4's own types (the repository's `node_modules`: `pnpm install`
//! first).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use solid_check::{Check, CheckCx, Needs, RuleSetting};
use solid_kernel::{Edit, Severity, Span, Suggestion};
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};
use solid_types::ApiClient;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "solid-types-verify-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    dir
}

fn write(root: &Path, path: &str, text: &str) -> String {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

const TSCONFIG: &str = r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true, "allowJs": true }, "include": ["src"] }"#;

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

/// What tsrs lists for a file: its order, and what it merges. Two errors of one text at two
/// places are two entries (in position order), on the file and on an overlay of it; an
/// overlay's snapshot leaves the one it was layered on as it was.
#[test]
fn diagnostics_are_listed_by_position_and_kept_apart() {
    let root = scratch("listing");
    write(&root, "tsconfig.json", TSCONFIG);
    let text = "const b: number = \"y\";\nconst a: number = \"x\";\nconst c: number = 1;\n";
    let path = write(&root, "src/a.ts", text);
    let mut client = solid_types_tsrs::InProcess::new(&root.to_string_lossy());
    client.request("initialize", &Value::Null).unwrap();
    let base = client
        .request("createSnapshot", &json!({ "openFiles": [path] }))
        .unwrap()["snapshot"]
        .as_u64()
        .unwrap();
    let project = client
        .request(
            "getDefaultProjectForFile",
            &json!({ "snapshot": base, "file": path }),
        )
        .unwrap()["id"]
        .clone();
    let listed =
        |client: &mut solid_types_tsrs::InProcess, snapshot: u64| -> Vec<(u64, u64, String)> {
            let Value::Array(found) = client
                .request(
                    "getSemanticDiagnostics",
                    &json!({ "snapshot": snapshot, "project": project, "files": [path] }),
                )
                .unwrap()
            else {
                panic!("no list");
            };
            found
                .iter()
                .map(|diagnostic| {
                    (
                        diagnostic["code"].as_u64().unwrap(),
                        diagnostic["pos"].as_u64().unwrap(),
                        diagnostic["text"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        };
    let message = "Type 'string' is not assignable to type 'number'.".to_owned();
    // UTF-16 offsets: the texts are ASCII.
    let at = |text: &str, name: &str| text.find(name).unwrap() as u64;
    assert_eq!(
        listed(&mut client, base),
        [
            (2322, at(text, "b:"), message.clone()),
            (2322, at(text, "a:"), message.clone())
        ]
    );
    // The overlay: the first error fixed, a third made after the second, the same text.
    let edited = text
        .replace("= \"y\"", "= 1")
        .replace("c: number = 1", "c: number = \"z\"");
    let derived = client
        .request(
            "updateSnapshot",
            &json!({ "snapshot": base, "changes": {
                "openFiles": [path],
                "fileSystem": { "kind": "layer", "files": { path.clone(): edited } },
            } }),
        )
        .unwrap()["snapshot"]
        .as_u64()
        .unwrap();
    assert_ne!(derived, base);
    assert_eq!(
        listed(&mut client, derived),
        [
            (2322, at(&edited, "a:"), message.clone()),
            (2322, at(&edited, "c:"), message.clone())
        ]
    );
    client
        .request("release", &json!({ "snapshot": derived }))
        .unwrap();
    // The base is as it was: its file's text, not the overlay's.
    assert_eq!(
        listed(&mut client, base),
        [
            (2322, at(text, "b:"), message.clone()),
            (2322, at(text, "a:"), message)
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A probe rule: one report at the file's start, with one fix ([`Suggestion::verified`]) that
/// replaces each needle's first occurrence, in a file TypeScript checks.
struct Probe {
    id: &'static str,
    edits: &'static [(&'static str, &'static str)],
}

impl Check for Probe {
    fn rule(&self) -> &'static str {
        self.id
    }

    fn description(&self) -> &'static str {
        "a probe"
    }

    fn needs(&self) -> Needs {
        Needs::TYPES | Needs::COVERAGE
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let edits = self
            .edits
            .iter()
            .map(|(needle, replacement)| {
                let at = source.find(needle).expect("the needle") as u32;
                Edit::new(Span::new(at, at + needle.len() as u32), *replacement)
            })
            .collect();
        let fix = Suggestion::new("probe", edits).verified();
        cx.report(Span::new(0, 5), "probe", vec![fix]);
    }
}

const SAME_TEXT_MOVED: Probe = Probe {
    id: "probe/moved",
    // Fixes `b`'s error and makes `c`'s, with the same code and text.
    edits: &[("= \"y\"", "= 1"), ("c: number = 1", "c: number = \"z\"")],
};
const SHIFTED: Probe = Probe {
    id: "probe/shifted",
    // Text before the error: it moves, nothing new.
    edits: &[("const b", "/* shift */ const b")],
};
const FIXED: Probe = Probe {
    id: "probe/fixed",
    edits: &[("= \"y\"", "= 1")],
};
const BROKEN: Probe = Probe {
    id: "probe/broken",
    edits: &[("c: number = 1", "c: number = true")],
};
const REWRITTEN: Probe = Probe {
    id: "probe/rewritten",
    // The error's own text replaced with text that keeps it: the same error, in the edit.
    edits: &[("const b: number = \"y\"", "const b: number = \"yy\"")],
};

/// Where the probed file lies: `src/a.ts` under the one config, or `pkg/dev/a.ts`, held by the
/// root's config, under a nearer `pkg/tsconfig.json` that holds only `pkg/src` (a package's
/// development page in a monorepo).
#[derive(Clone, Copy)]
enum Layout {
    Flat,
    Nested,
}

fn probed(probe: &'static Probe, layout: Layout) -> (bool, solid_types::Stats) {
    let root = scratch(probe.id.trim_start_matches("probe/"));
    let text =
        "const b: number = \"y\";\nconst a: number = \"x\";\nconst c: number = 1;\nexport {};\n";
    let path = match layout {
        Layout::Flat => {
            write(&root, "tsconfig.json", TSCONFIG);
            write(&root, "src/a.ts", text)
        }
        Layout::Nested => {
            write(
                &root,
                "tsconfig.json",
                r#"{ "compilerOptions": { "strict": true, "noEmit": true, "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true } }"#,
            );
            write(
                &root,
                "pkg/tsconfig.json",
                r#"{ "extends": "../tsconfig.json", "include": ["src"] }"#,
            );
            write(&root, "pkg/src/index.ts", "export const x = 1;\n");
            write(&root, "pkg/dev/a.ts", text)
        }
    };
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let mut project = Project::with_checks(
        resolver,
        Checks {
            rules: vec![RuleSetting::new(probe, Severity::Warning)],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    project.update_many_owned(vec![(path.clone(), text.to_owned())]);
    let file = project.graph().file(&path).unwrap();
    // No type layer yet: reported, the fix withheld.
    let shown = project.diagnostics(file);
    assert_eq!(shown.len(), 1);
    assert!(
        shown[0].suggestions.is_empty(),
        "{probe:?}",
        probe = probe.id
    );
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    let shown = project.diagnostics(file);
    assert_eq!(shown.len(), 1);
    let _ = std::fs::remove_dir_all(&root);
    (!shown[0].suggestions.is_empty(), oracle.stats.clone())
}

/// The comparison (code, message and where): an error the edit moves is not new; one the edit
/// makes is, even with the text of one it removes elsewhere.
#[test]
fn a_fix_is_offered_only_where_the_edited_file_type_checks() {
    for (probe, offered) in [
        (&FIXED, true),
        (&SHIFTED, true),
        // The edit keeps the error it holds: not new.
        (&REWRITTEN, true),
        (&BROKEN, false),
        (&SAME_TEXT_MOVED, false),
    ] {
        let (shown, stats) = probed(probe, Layout::Flat);
        assert_eq!(shown, offered, "{}: {stats:?}", probe.id);
        assert_eq!(stats.verified, 1, "{}: one overlay typed", probe.id);
        assert_eq!(stats.breaks, usize::from(!offered), "{}", probe.id);
    }
}

/// A file the root's config holds under a nearer config that does not (the corpus's
/// `solid-primitives` `packages/scroll/dev/index.tsx`): tsrs rebuilds on an overlay only the
/// programs the opened file's search reaches, so the root's program is asked for explicitly
/// (`ensurePrograms`). Without it the overlay's diagnostics were the old text's: a fix that
/// shifts an error was called breaking, and one that adds an error after the last clean.
#[test]
fn a_program_reached_past_a_nearer_config_is_rebuilt_on_the_overlay() {
    for (probe, offered) in [(&SHIFTED, true), (&FIXED, true), (&BROKEN, false)] {
        let (shown, stats) = probed(probe, Layout::Nested);
        assert_eq!(shown, offered, "{}: {stats:?}", probe.id);
        assert_eq!(stats.verified, 1, "{}: one overlay typed", probe.id);
        assert_eq!(stats.breaks, usize::from(!offered), "{}", probe.id);
    }
}

/// `solid/style-prop`'s string fix over a property whose type takes only keywords (#69 item 2):
/// offered where the object form type-checks, withheld where TypeScript rejects the value or
/// without a type layer; in a JavaScript file no program checks, offered without asking.
#[test]
fn style_strings_over_keyword_properties_are_fixed_where_they_type_check() {
    let root = scratch("style");
    write(&root, "tsconfig.json", TSCONFIG);
    link(&installed("solid-js"), &root.join("node_modules/solid-js"));
    link(
        &installed("@solidjs/web"),
        &root.join("node_modules/@solidjs/web"),
    );
    // Each row: the file, its element, and the element its fix writes (`None`: no fix).
    let rows: [(&str, &str, Option<&str>); 4] = [
        (
            "src/fixed.tsx",
            r#"<p style="position: fixed; color: red" />"#,
            Some(r#"<p style={{"position":"fixed","color":"red"}} />"#),
        ),
        ("src/typo.tsx", r#"<p style="position: fixd" />"#, None),
        (
            "src/fill.tsx",
            r#"<svg style="fill-rule: evenodd" />"#,
            Some(r#"<svg style={{"fill-rule":"evenodd"}} />"#),
        ),
        // `allowJs` without `checkJs`: no program checks it, nothing to compare.
        (
            "src/plain.jsx",
            r#"<p style="position: fixd" />"#,
            Some(r#"<p style={{"position":"fixd"}} />"#),
        ),
    ];
    let module = |jsx: &str| format!("export const v = {jsx};\n");
    let files: Vec<(String, String)> = rows
        .iter()
        .map(|(path, jsx, _)| (write(&root, path, &module(jsx)), module(jsx)))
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
    let fixes = |project: &Project<NodeResolver>| -> Vec<Option<String>> {
        files
            .iter()
            .map(|(path, text)| {
                let file = project.graph().file(path).unwrap();
                let shown = project.diagnostics(file);
                assert_eq!(shown.len(), 1, "{path}: {shown:#?}");
                shown[0].suggestions.first().map(|fix| fix.apply(text))
            })
            .collect()
    };
    let expected = |typed: bool| -> Vec<Option<String>> {
        rows.iter()
            .map(|(path, _, fixed)| {
                fixed
                    .filter(|_| typed || path.ends_with(".jsx"))
                    .map(module)
            })
            .collect()
    };
    // No type layer (`--no-types`): withheld where TypeScript may check the file.
    assert_eq!(fixes(&project), expected(false));
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    assert_eq!(fixes(&project), expected(true), "{:?}", oracle.stats);
    // One overlay per verified fix: the `.tsx` rows; the `.jsx` one was never asked.
    assert_eq!(oracle.stats.verified, 3, "{:?}", oracle.stats);
    assert_eq!(oracle.stats.breaks, 1, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}

/// A probe of the gate `report_where_unreported` (T2): reported at the needle only where
/// TypeScript reports nothing starting there, whatever the code.
struct Unreported {
    id: &'static str,
    needle: &'static str,
}

impl Check for Unreported {
    fn rule(&self) -> &'static str {
        self.id
    }

    fn description(&self) -> &'static str {
        "a probe"
    }

    fn needs(&self) -> Needs {
        Needs::TYPES | Needs::COVERAGE
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let at = cx.source().find(self.needle).expect("the needle") as u32;
        let span = Span::new(at, at + self.needle.len() as u32);
        let diagnostic = cx.diagnostic(span, "probe", Vec::new());
        cx.report_where_unreported(span, diagnostic);
    }
}

static AT_ERROR: Unreported = Unreported {
    id: "probe/at-error",
    needle: "b: number",
};
static AT_CLEAN: Unreported = Unreported {
    id: "probe/at-clean",
    needle: "c: number",
};

#[test]
fn a_span_typescript_reports_anything_on_is_left_to_it() {
    let root = scratch("reported");
    write(&root, "tsconfig.json", TSCONFIG);
    let text = "const b: number = \"y\";\nconst c: number = 1;\nexport {};\n";
    let path = write(&root, "src/a.ts", text);
    let unchecked_text = format!("// @ts-nocheck\n{text}");
    let unchecked = write(&root, "src/b.ts", &unchecked_text);
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let mut project = Project::with_checks(
        resolver,
        Checks {
            rules: vec![
                RuleSetting::new(&AT_ERROR, Severity::Warning),
                RuleSetting::new(&AT_CLEAN, Severity::Warning),
            ],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    project.update_many_owned(vec![
        (path.clone(), text.to_owned()),
        (unchecked.clone(), unchecked_text),
    ]);
    let codes = |project: &Project<NodeResolver>, path: &str| -> Vec<&'static str> {
        let file = project.graph().file(path).unwrap();
        project
            .diagnostics(file)
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect()
    };
    // No type layer: nothing where TypeScript checks; both where it does not, unasked.
    assert!(codes(&project, &path).is_empty());
    assert_eq!(
        codes(&project, &unchecked),
        ["probe/at-error", "probe/at-clean"]
    );
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    // TS2322 starts at `b`: left to TypeScript. Nothing at `c`: reported.
    assert_eq!(codes(&project, &path), ["probe/at-clean"]);
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}
