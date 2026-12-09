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
        .unwrap()["handle"]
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
        // Only in the probed file: the others lack a needle.
        let Some(edits) = self
            .edits
            .iter()
            .map(|(needle, replacement)| {
                let at = source.find(needle)? as u32;
                Some(Edit::new(
                    Span::new(at, at + needle.len() as u32),
                    *replacement,
                ))
            })
            .collect::<Option<Vec<Edit>>>()
        else {
            return;
        };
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
const SWAPPED: Probe = Probe {
    id: "probe/swapped",
    // One edit over the three lines, rewriting each from its start (`const` → `let`): `b`'s
    // error fixed and the same error made on `c`, `a`'s kept (opus-23 B2). As many errors of
    // one text inside the edit before and after, but within one edit nothing tells an error
    // kept from one moved, so any there is new.
    edits: &[(
        "const b: number = \"y\";\nconst a: number = \"x\";\nconst c: number = 1;",
        "let b: number = 1;\nlet a: number = \"x\";\nlet c: number = \"y\";",
    )],
};
const SYNTAX: Probe = Probe {
    id: "probe/syntax",
    // A syntax error (TS1109): not a semantic diagnostic (opus-23 B1).
    edits: &[("c: number = 1;", "c: number = ;")],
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
        // The edit keeps the error it holds: its core (`"y"` → `"yy"`, one `y` inserted) is
        // after the error's start, which is then anchored outside it: not new.
        (&REWRITTEN, true),
        (&SWAPPED, false),
        (&BROKEN, false),
        (&SAME_TEXT_MOVED, false),
        (&SYNTAX, false),
    ] {
        let (shown, stats) = probed(probe, Layout::Flat);
        assert_eq!(shown, offered, "{}: {stats:?}", probe.id);
        assert_eq!(stats.verified, 1, "{}: one overlay typed", probe.id);
        assert_eq!(stats.breaks, usize::from(!offered), "{}", probe.id);
    }
}

/// Runs `probe` on `files` (the first one probed) under the flat config; whether its fix is
/// offered, and the oracle's statistics.
fn probed_files(probe: &'static Probe, files: &[(&str, &str)]) -> (bool, solid_types::Stats) {
    probed_config(probe, TSCONFIG, files)
}

/// [`probed_files`] under `config`.
fn probed_config(
    probe: &'static Probe,
    config: &str,
    files: &[(&str, &str)],
) -> (bool, solid_types::Stats) {
    let root = scratch(probe.id.trim_start_matches("probe/"));
    write(&root, "tsconfig.json", config);
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| (write(&root, path, text), (*text).to_owned()))
        .collect();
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
    project.update_many_owned(files.clone());
    let file = project.graph().file(&files[0].0).unwrap();
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    let shown = project.diagnostics(file);
    assert_eq!(shown.len(), 1, "{}", probe.id);
    let _ = std::fs::remove_dir_all(&root);
    (!shown[0].suggestions.is_empty(), oracle.stats.clone())
}

const EXPORTED: Probe = Probe {
    id: "probe/exported",
    // `n`'s type changes: an importer breaks (TS2322 in `b.ts`).
    edits: &[("n = 1;", "n = \"bad\";")],
};
const GLOBAL: Probe = Probe {
    id: "probe/global",
    // A global clashing with another file's (TS2403 in `b.ts`).
    edits: &[(
        "export {};\n// a",
        "export {}; declare global { var g: string; }\n// a",
    )],
};
const PULLS_IN: Probe = Probe {
    id: "probe/pulls-in",
    // A side-effect import of a file no program held (outside `include`): its own errors
    // join the program.
    edits: &[("export {};\n// a", "import \"../c\";\nexport {};\n// a")],
};
const BODY: Probe = Probe {
    id: "probe/body",
    // A local's value: nothing another file reads.
    edits: &[("number = 2;", "number = 3;")],
};

/// opus-23 B1: a fix is judged by more than its own file's semantic diagnostics. Another file
/// reads its declarations: an edit that changes them (an export's type, a `declare global`)
/// is not proven (unknown, withheld), whatever the file's own diagnostics say; one that keeps
/// them is clean.
#[test]
fn a_fix_that_changes_what_other_files_read_is_withheld() {
    let exporter = "export const n = 1;\nconst local: number = 2;\nexport { local };\n";
    let importer = "import { n } from \"./a\";\nconst k: number = n;\nexport { k };\n";
    for (probe, files, offered) in [
        (
            &EXPORTED,
            [("src/a.ts", exporter), ("src/b.ts", importer)],
            false,
        ),
        (
            &GLOBAL,
            [
                ("src/a.ts", "export {};\n// a\n"),
                (
                    "src/b.ts",
                    "declare global { var g: number; }\nexport {};\n",
                ),
            ],
            false,
        ),
        (
            &PULLS_IN,
            [
                ("src/a.ts", "export {};\n// a\n"),
                ("c.ts", "const z: number = \"bad\";\nexport {};\n"),
            ],
            false,
        ),
        (
            &BODY,
            [("src/a.ts", exporter), ("src/b.ts", importer)],
            true,
        ),
    ] {
        let (shown, stats) = probed_files(probe, &files);
        assert_eq!(shown, offered, "{}: {stats:?}", probe.id);
        assert_eq!(stats.verified, 1, "{}: one overlay typed", probe.id);
        assert_eq!(
            stats.surface,
            usize::from(!offered),
            "{}: {stats:?}",
            probe.id
        );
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

/// opus-23 B5: a live project (the language server, `--watch`) drops every verified fix on an
/// edit of any file: a `declare global` in a module is neither an import nor a script, so the
/// staleness cutoff does not reach the file whose fix it breaks. The fix is withheld at once
/// (the file in the update's dirty set), asked again, and withheld for good once TypeScript
/// rejects it.
#[test]
fn an_ambient_edit_withdraws_a_verified_fix() {
    let root = scratch("ambient");
    write(
        &root,
        "tsconfig.json",
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true }, "include": ["src"] }"#,
    );
    let element = "export const element = <div style=\"position:fixed\" />;\n";
    let globals = |position: &str| {
        format!(
            "export {{}};\ndeclare global {{ namespace JSX {{ interface IntrinsicElements {{\n  div: {{ style?: string | {{ position: \"{position}\" }} }} }} }} }}\n"
        )
    };
    let a = write(&root, "src/a.tsx", element);
    let g = write(&root, "src/globals.ts", &globals("fixed"));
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
    project.update_many_owned(vec![
        (a.clone(), element.to_owned()),
        (g.clone(), globals("fixed")),
    ]);
    let file = project.graph().file(&a).unwrap();
    let offered = |project: &Project<NodeResolver>| {
        let shown = project.diagnostics(file);
        assert_eq!(shown.len(), 1, "{shown:#?}");
        !shown[0].suggestions.is_empty()
    };
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let mut round = |project: &mut Project<NodeResolver>| {
        let batch = project.type_plan();
        let reply = oracle.answer(&batch);
        assert!(reply.is_ok(), "{reply:?}");
        project.apply_types(&batch, reply);
    };
    round(&mut project);
    assert!(offered(&project), "clean under `fixed`");
    // The ambient type now takes `absolute` only: the object form is TS2322.
    write(&root, "src/globals.ts", &globals("absolute"));
    let update = project.update_many_owned(vec![(g.clone(), globals("absolute"))]);
    assert!(
        update.dirty.files.contains(&file),
        "the withdrawn fix is published"
    );
    assert!(!offered(&project), "withheld at once");
    assert!(project.wants_types(), "asked again");
    round(&mut project);
    assert!(!offered(&project), "TS2322 under `absolute`");
    // A reply planned and typed before an ambient edit, applied after it: its verdict was
    // read in the old programs, so it is dropped (and asked again), never shown.
    write(&root, "src/globals.ts", &globals("fixed"));
    project.update_many_owned(vec![(g.clone(), globals("fixed"))]);
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    write(&root, "src/globals.ts", &globals("absolute"));
    project.update_many_owned(vec![(g.clone(), globals("absolute"))]);
    project.apply_types(&batch, reply);
    assert!(!offered(&project), "a verdict from before the edit");
    assert!(project.wants_types(), "asked again");
    let _ = std::fs::remove_dir_all(&root);
}

/// A verdict taken from the disk cache is withdrawn by a later edit as an answered one is: a
/// warm project (every answer from the cache) then edited.
#[test]
fn a_cached_verdict_is_withdrawn_by_an_edit_too() {
    let root = scratch("ambient-cached");
    write(
        &root,
        "tsconfig.json",
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true }, "include": ["src"] }"#,
    );
    let element = "export const element = <div style=\"position:fixed\" />;\n";
    let globals = |position: &str| {
        format!(
            "export {{}};\ndeclare global {{ namespace JSX {{ interface IntrinsicElements {{\n  div: {{ style?: string | {{ position: \"{position}\" }} }} }} }} }}\n"
        )
    };
    let a = write(&root, "src/a.tsx", element);
    let g = write(&root, "src/globals.ts", &globals("fixed"));
    let store = std::sync::Arc::new(solid_project::cache::MemoryStore::new());
    let rule = solid_check::rule("solid/style-prop").expect("the rule");
    let open = || {
        // What the test wrote settles first (a file changed within a clock tick of the
        // session's start keeps nothing, #164).
        std::thread::sleep(std::time::Duration::from_millis(30));
        let resolver = NodeResolver::new(ResolveOptions::default());
        resolver.set_workspace(vec![root.clone()]);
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
        project.set_store(Some(store.clone()));
        project.update_many_owned(vec![
            (a.clone(), element.to_owned()),
            (g.clone(), globals("fixed")),
        ]);
        project.set_type_env(1);
        project
    };
    let offered = |project: &Project<NodeResolver>| {
        let file = project.graph().file(&a).unwrap();
        let shown = project.diagnostics(file);
        assert_eq!(shown.len(), 1, "{shown:#?}");
        !shown[0].suggestions.is_empty()
    };
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let mut cold = open();
    let batch = cold.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    cold.apply_types(&batch, reply);
    assert!(offered(&cold));
    let mut warm = open();
    let batch = warm.type_plan();
    assert!(
        batch.requests.is_empty() && batch.from_cache > 0,
        "{batch:?}"
    );
    warm.apply_types(&batch, Ok(solid_project::TypeReply::default()));
    assert!(offered(&warm), "from the cache");
    write(&root, "src/globals.ts", &globals("absolute"));
    warm.update_many_owned(vec![(g.clone(), globals("absolute"))]);
    assert!(!offered(&warm), "withdrawn by the edit");
    let _ = std::fs::remove_dir_all(&root);
}

/// The flat config with `extra` options added.
fn config_with(extra: &str) -> String {
    TSCONFIG.replacen(
        "\"strict\": true,",
        &format!("\"strict\": true, {extra},"),
        1,
    )
}

const IMPORTS_A: &str = "import { A } from \"./a\";\n";

const PRIVATE_FIELD: Probe = Probe {
    id: "probe/private-field",
    edits: &[("x = 1;", "x = \"s\";")],
};
const PRIVATE_METHOD: Probe = Probe {
    id: "probe/private-method",
    edits: &[("return 1;", "return \"s\";")],
};
const PRIVATE_PARAMETER: Probe = Probe {
    id: "probe/private-parameter",
    edits: &[("private x: number", "private x: string")],
};
const INTERNAL: Probe = Probe {
    id: "probe/internal",
    edits: &[("n = 1;", "n = \"bad\";")],
};
/// opus-23 round 3, N2: the edit completes `@internal` across its boundary (an `@` before an
/// existing `internal`), so neither the original text nor any replacement holds the tag. The
/// edited text does, and is checked; under `stripInternal` the completed tag also drops the
/// export from the emit, which changes the surface, so this row is withheld either way.
const INTERNAL_SPLIT: Probe = Probe {
    id: "probe/internal-split",
    edits: &[("/** ", "/** @"), ("n = 1;", "n = \"bad\";")],
};

/// opus-23 round 2, B1: the declaration emit hides types an importer still reads. A `private`
/// member is printed without its type (`private x;`), yet `new A()["x"]` is typed; an
/// `@internal` export under `stripInternal` is left out on both sides. Each fix makes TS2322 in
/// `b.ts` (`tsc` 6.0.3 and 7.0.2): withheld (unknown). The private field, the private method
/// and the `@internal` export rest on the emit being lossy; a private parameter property's type
/// is its constructor parameter's, which the emit prints, so that row changes the emit.
#[test]
fn a_fix_behind_what_the_emit_hides_is_withheld() {
    let importer = |use_: &str| format!("{IMPORTS_A}const k: number = {use_};\nexport {{ k }};\n");
    let strip = config_with("\"stripInternal\": true");
    let rows: [(&Probe, String, &str, String); 5] = [
        (
            &PRIVATE_FIELD,
            TSCONFIG.to_owned(),
            "export class A { private x = 1; }\n",
            importer("new A()[\"x\"]"),
        ),
        (
            &PRIVATE_METHOD,
            TSCONFIG.to_owned(),
            "export class A { private m() { return 1; } }\n",
            importer("new A()[\"m\"]()"),
        ),
        (
            &PRIVATE_PARAMETER,
            TSCONFIG.to_owned(),
            "export class A { constructor(private x: number) {} }\n",
            importer("new A(1 as never)[\"x\"]"),
        ),
        (
            &INTERNAL,
            strip,
            "/** @internal */\nexport const n = 1;\n",
            "import { n } from \"./a\";\nconst k: number = n;\nexport { k };\n".to_owned(),
        ),
        (
            &INTERNAL_SPLIT,
            config_with("\"stripInternal\": true"),
            "/** internal */\nexport const n = 1;\n",
            "import { n } from \"./a\";\nconst k: number = n;\nexport { k };\n".to_owned(),
        ),
    ];
    let mut wrong = Vec::new();
    for (probe, config, a, b) in &rows {
        let (shown, stats) = probed_config(probe, config, &[("src/a.ts", a), ("src/b.ts", b)]);
        if shown || stats.verified != 1 || (stats.breaks, stats.surface) != (0, 1) {
            wrong.push(format!("{}: offered {shown}: {stats:?}", probe.id));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The self-review of round 2: every way the declaration emit might hide or erase a type
/// another file observes, each with a fix that breaks an importer (`b.ts`: TS2322 under `tsc`
/// 6.0.3 and 7.0.2 after the fix) unless noted. Each is withheld (the emit changes, or is
/// lossy); the overload implementation, which no importer sees, is offered.
#[test]
fn every_way_the_emit_hides_a_type_is_withheld() {
    struct Row {
        probe: Probe,
        config: Option<&'static str>,
        a: &'static str,
        others: &'static [(&'static str, &'static str)],
        offered: bool,
    }
    let rows = [
        // `protected`: printed with its type.
        Row {
            probe: Probe {
                id: "probe/protected",
                edits: &[("x = 1;", "x = \"s\";")],
            },
            config: None,
            a: "export class A { protected x = 1; }\n",
            others: &[(
                "src/b.ts",
                "import { A } from \"./a\";\nconst k: number = new A()[\"x\"];\nexport { k };\n",
            )],
            offered: false,
        },
        // An overload's implementation signature: no importer sees it (nothing breaks).
        Row {
            probe: Probe {
                id: "probe/overload",
                edits: &[("return 1;", "return \"s\";")],
            },
            config: None,
            a: "export function f(x: number): number;\nexport function f(x: unknown): unknown { return 1; }\n",
            others: &[(
                "src/b.ts",
                "import { f } from \"./a\";\nconst k: number = f(1);\nexport { k };\n",
            )],
            offered: true,
        },
        // A `typeof` query of a local: the local is printed beside it.
        Row {
            probe: Probe {
                id: "probe/typeof",
                edits: &[("local = 1;", "local = \"s\";")],
            },
            config: None,
            a: "const local = 1;\nexport const v: typeof local = local;\n",
            others: &[(
                "src/b.ts",
                "import { v } from \"./a\";\nconst k: number = v;\nexport { k };\n",
            )],
            offered: false,
        },
        // An inferred type the emit cannot name (a type another module does not export).
        Row {
            probe: Probe {
                id: "probe/unnameable",
                edits: &[("v = make();", "v = make2();")],
            },
            config: None,
            a: "import { make, make2 } from \"./c\";\nexport const v = make();\n",
            others: &[
                (
                    "src/c.ts",
                    "interface Hidden { x: number }\ninterface Hidden2 { x: string }\nexport function make(): Hidden { return { x: 1 }; }\nexport function make2(): Hidden2 { return { x: \"s\" }; }\n",
                ),
                (
                    "src/b.ts",
                    "import { v } from \"./a\";\nconst k: number = v.x;\nexport { k };\n",
                ),
            ],
            offered: false,
        },
        // A body whose type the emit prints only under an error (`isolatedDeclarations`,
        // TS9007 on both sides): lossy.
        Row {
            probe: Probe {
                id: "probe/isolated",
                edits: &[("return 1;", "return \"s\";")],
            },
            config: Some("\"isolatedDeclarations\": true, \"declaration\": true"),
            a: "export function f() { return 1; }\n",
            others: &[(
                "src/b.ts",
                "import { f } from \"./a\";\nconst k: number = f();\nexport { k };\n",
            )],
            offered: false,
        },
        // A `declare module` augmentation in the edited file.
        Row {
            probe: Probe {
                id: "probe/augment",
                edits: &[("y: number", "y: string")],
            },
            config: None,
            a: "export {};\ndeclare module \"./c\" { interface I { y: number } }\n",
            others: &[
                ("src/c.ts", "export interface I { x: number }\n"),
                (
                    "src/b.ts",
                    "import type { I } from \"./c\";\ndeclare const i: I;\nconst k: number = i.y;\nexport { k };\n",
                ),
            ],
            offered: false,
        },
        // JSDoc `@private` in checked JavaScript: printed `private x;`, lossy.
        Row {
            probe: Probe {
                id: "probe/js-private",
                edits: &[("this.x = 1;", "this.x = \"s\";")],
            },
            config: None,
            a: "",
            others: &[(
                "src/b.ts",
                "import { A } from \"./a.js\";\nconst k: number = new A()[\"x\"];\nexport { k };\n",
            )],
            offered: false,
        },
        // `export *` switched to a module exporting the same name with another type.
        Row {
            probe: Probe {
                id: "probe/export-star",
                edits: &[("from \"./c\"", "from \"./d\"")],
            },
            config: None,
            a: "export * from \"./c\";\n",
            others: &[
                ("src/c.ts", "export const n = 1;\n"),
                ("src/d.ts", "export const n = \"s\";\n"),
                (
                    "src/b.ts",
                    "import { n } from \"./a\";\nconst k: number = n;\nexport { k };\n",
                ),
            ],
            offered: false,
        },
        // An enum member's value.
        Row {
            probe: Probe {
                id: "probe/enum",
                edits: &[("A = 1", "A = 2")],
            },
            config: None,
            a: "export enum E { A = 1 }\n",
            others: &[(
                "src/b.ts",
                "import { E } from \"./a\";\nconst k: E.A = E.A;\nconst one: 1 = k;\nexport { one };\n",
            )],
            offered: false,
        },
        // A `unique symbol` widened to `symbol` (a conditional type tells them apart).
        Row {
            probe: Probe {
                id: "probe/unique-symbol",
                edits: &[("Symbol();", "Symbol() as symbol;")],
            },
            config: None,
            a: "export const s = Symbol();\n",
            others: &[(
                "src/b.ts",
                "import { s } from \"./a\";\ntype T = symbol extends typeof s ? 1 : 2;\nconst k: T = 2;\nexport { k };\n",
            )],
            offered: false,
        },
        // An expando property on a function.
        Row {
            probe: Probe {
                id: "probe/expando",
                edits: &[("prop = 1;", "prop = \"s\";")],
            },
            config: None,
            a: "export function f() {}\nf.prop = 1;\n",
            others: &[(
                "src/b.ts",
                "import { f } from \"./a\";\nconst k: number = f.prop;\nexport { k };\n",
            )],
            offered: false,
        },
    ];
    let mut wrong = Vec::new();
    for row in &rows {
        let probe: &'static Probe = Box::leak(Box::new(Probe {
            id: row.probe.id,
            edits: row.probe.edits,
        }));
        let mut config = row.config.map_or_else(|| TSCONFIG.to_owned(), config_with);
        if probe.id == "probe/isolated" {
            // TS5053: `allowJs` cannot be set beside `isolatedDeclarations`.
            config = config.replace(", \"allowJs\": true", "");
        }
        let (path, a) = if probe.id == "probe/js-private" {
            (
                "src/a.js",
                "// @ts-check\nexport class A {\n  constructor() {\n    /** @private */\n    this.x = 1;\n  }\n}\n",
            )
        } else {
            ("src/a.ts", row.a)
        };
        let mut files = vec![(path, a)];
        files.extend(row.others.iter().copied());
        let (shown, stats) = probed_config(probe, &config, &files);
        eprintln!(
            "self-review {}: offered {shown}, breaks {}, surface {}, unknown {}",
            probe.id, stats.breaks, stats.surface, stats.unknown
        );
        if shown != row.offered {
            wrong.push(format!(
                "{}: offered {shown}, expected {}: {stats:?}",
                probe.id, row.offered
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
