//! TypeScript coverage answered by the real tsrs, in process (ARCHITECTURE.md D12, facts T steps
//! 2 and 3): `Ask::Checked` from the programs themselves (every config of the workspace whose
//! chain may set `checkJs` opened as a project, membership by `getSourceFileMetadata`) and
//! `Ask::Rejected` from the file's semantic diagnostics, asked by a probe rule through
//! `CheckCx::report_unless_checked` and `CheckCx::report_unless_rejected`.
//!
//! Every layout's verdict was recorded with `typescript@7.0.2`: `tsc -p <config> --noEmit` for
//! each config (and `tsc -b` for the solutions), a JavaScript file holding `const n = 1; n.foo;`
//! counted checked when TS2339 is reported in it. `noCheck` (tsc: unchecked) is answered
//! unknown: an editor may still check it.

use std::path::{Path, PathBuf};

use solid_check::{Check, CheckCx, Needs, RuleSetting};
use solid_kernel::{Severity, Span};
use solid_project::{Checks, Project, RelativeResolver, Resolver, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_types::TsrsOracle;

/// `report_unless_checked` at every file's start (`unchecked`); `report_unless_rejected` at the
/// identifier after each `/*R:<codes>*/` marker, or up to the next `;` after `/*R+:<codes>*/`;
/// the gate form, `report_where_accepted` (`accepted`), after each `/*G:<codes>*/`.
struct Probe;

static PROBE: Probe = Probe;

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "probe/coverage"
    }

    fn description(&self) -> &'static str {
        "asks the coverage questions"
    }

    fn needs(&self) -> Needs {
        Needs::JSX.union(Needs::TYPES).union(Needs::COVERAGE)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let unchecked = cx.diagnostic(Span::new(0, 0), "unchecked", Vec::new());
        cx.report_unless_checked(unchecked);
        let source = cx.source();
        let mut at = 0;
        while let Some(found) = source[at..].find("/*G:") {
            let start = at + found + 4;
            let close = start + source[start..].find("*/").unwrap();
            let codes: Vec<u32> = source[start..close]
                .split(',')
                .map(|code| code.parse().unwrap())
                .collect();
            let token = close + 2;
            let end = token
                + source[token..]
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .unwrap();
            let span = Span::new(token as u32, end as u32);
            let diagnostic = cx.diagnostic(span, "accepted", Vec::new());
            cx.report_where_accepted(&codes, span, diagnostic);
            at = close;
        }
        let mut at = 0;
        while let Some(found) = source[at..].find("/*R") {
            let mut start = at + found + 3;
            let wide = source[start..].starts_with('+');
            start += if wide { 2 } else { 1 };
            let close = start + source[start..].find("*/").unwrap();
            let codes: Vec<u32> = source[start..close]
                .split(',')
                .map(|code| code.parse().unwrap())
                .collect();
            let token = close + 2;
            let end = if wide {
                token + source[token..].find(';').unwrap()
            } else {
                token
                    + source[token..]
                        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .unwrap()
            };
            let span = Span::new(token as u32, end as u32);
            let diagnostic = cx.diagnostic(span, "not rejected", Vec::new());
            cx.report_unless_rejected(&codes, span, diagnostic);
            at = close;
        }
    }
}

fn checks() -> Checks {
    Checks {
        rules: vec![RuleSetting::new(&PROBE, Severity::Warning)],
        project_rules: Vec::new(),
        ..Checks::default()
    }
}

const BAD: &str = "const n = 1; n.foo;\n";

/// A layout: its name, its files, the files asked, and those tsc leaves unchecked.
type Case = (
    &'static str,
    Vec<(&'static str, String)>,
    Vec<&'static str>,
    Vec<&'static str>,
);
const GIT: (&str, &str) = (".git/HEAD", "ref: refs/heads/main\n");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "solid-types-coverage-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn full(root: &Path, path: &str) -> String {
    root.join(path).to_string_lossy().into_owned()
}

/// `path` as `Stats::unseen` prints it: the real path, normalized, never case-folded.
fn spelled(root: &Path, path: &str) -> String {
    solid_project::normalize_path(&full(root, path))
}

/// A project of `files` (a repository unless `git` is false) over a resolver of the workspace,
/// its sources loaded.
fn open(name: &str, files: &[(&str, &str)], git: bool) -> (PathBuf, Project<NodeResolver>) {
    let root = scratch(name);
    for (path, text) in files {
        write(&root, path, text);
    }
    if git {
        write(&root, GIT.0, GIT.1);
    }
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let mut project = Project::with_checks(resolver, checks());
    project.update_many_owned(sources(&root, files));
    (root, project)
}

fn sources(root: &Path, files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .filter(|(path, _)| [".js", ".ts"].iter().any(|ext| path.ends_with(ext)))
        .map(|(path, text)| (full(root, path), (*text).to_owned()))
        .collect()
}

fn pass<R: Resolver>(project: &mut Project<R>, oracle: &mut TsrsOracle) {
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
}

fn shown<R: Resolver>(project: &Project<R>, root: &Path, path: &str) -> Vec<String> {
    let file = project.graph().file(&full(root, path)).unwrap();
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .iter()
        .map(|diagnostic| {
            let token = &text[diagnostic.span.start as usize..diagnostic.span.end as usize];
            if token.is_empty() {
                diagnostic.message.clone()
            } else {
                format!("{} {token}", diagnostic.message)
            }
        })
        .collect()
}

/// Which of `paths` the probe reports unchecked after one pass.
fn unchecked<R: Resolver>(
    project: &mut Project<R>,
    oracle: &mut TsrsOracle,
    root: &Path,
    paths: &[&str],
) -> Vec<String> {
    pass(project, oracle);
    paths
        .iter()
        .filter(|path| shown(project, root, path).contains(&"unchecked".to_owned()))
        .map(|path| (*path).to_owned())
        .collect()
}

fn checking(include: &str) -> String {
    format!(
        r#"{{ "compilerOptions": {{ "allowJs": true, "checkJs": true, "noEmit": true, "module": "esnext", "moduleResolution": "bundler", "target": "esnext" }}, "include": [{include}] }}"#
    )
}

/// The gate's layouts (gate2-pr32 §1), each against `tsc`'s verdicts: the JavaScript files tsc
/// leaves unchecked are reported, those it checks are not.
#[test]
fn membership_agrees_with_tsc() {
    let bad = |export: &str| format!("{BAD}export const {export} = 1;\n");
    let app = checking(r#""src""#);
    let cases: Vec<Case> = vec![
        (
            "sibling",
            vec![
                ("app/tsconfig.json", app.clone()),
                (
                    "app/src/main.js",
                    format!("import {{ u }} from '../../lib/util.js';\n{BAD}export const m = u;\n"),
                ),
                ("lib/util.js", bad("u")),
                ("lib/other.js", bad("o")),
            ],
            vec!["app/src/main.js", "lib/util.js", "lib/other.js"],
            vec!["lib/other.js"],
        ),
        (
            "solution",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./packages/a" }, { "path": "./packages/b" }] }"#.to_owned(),
                ),
                (
                    "packages/a/tsconfig.json",
                    r#"{ "compilerOptions": { "composite": true, "allowJs": true, "checkJs": true, "outDir": "out", "declaration": true }, "include": ["src"] }"#.to_owned(),
                ),
                (
                    "packages/b/tsconfig.json",
                    r#"{ "compilerOptions": { "composite": true, "allowJs": true, "outDir": "out", "declaration": true }, "include": ["src"] }"#.to_owned(),
                ),
                ("packages/a/src/x.js", bad("x")),
                ("packages/b/src/y.js", bad("y")),
            ],
            vec!["packages/a/src/x.js", "packages/b/src/y.js"],
            vec!["packages/b/src/y.js"],
        ),
        (
            "app",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }, { "path": "./tsconfig.node.json" }] }"#.to_owned(),
                ),
                (
                    "tsconfig.app.json",
                    r#"{ "compilerOptions": { "composite": true, "allowJs": true, "checkJs": true, "outDir": "out/app" }, "include": ["src"] }"#.to_owned(),
                ),
                (
                    "tsconfig.node.json",
                    r#"{ "compilerOptions": { "composite": true, "allowJs": true, "outDir": "out/node" }, "include": ["vite.config.js"] }"#.to_owned(),
                ),
                ("src/a.js", bad("a")),
                ("vite.config.js", format!("{BAD}export default {{}};\n")),
                ("scripts/x.js", bad("s")),
            ],
            vec!["src/a.js", "vite.config.js", "scripts/x.js"],
            vec!["vite.config.js", "scripts/x.js"],
        ),
        (
            // A package's base sets `checkJs`, the project turns it off (tsc: unchecked).
            "override",
            vec![
                (
                    "node_modules/@cfg/base/package.json",
                    r#"{ "name": "@cfg/base", "version": "1.0.0" }"#.to_owned(),
                ),
                (
                    "node_modules/@cfg/base/tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#.to_owned(),
                ),
                (
                    "tsconfig.json",
                    r#"{ "extends": "@cfg/base/tsconfig.json", "compilerOptions": { "checkJs": false, "noEmit": true }, "include": ["src"] }"#.to_owned(),
                ),
                ("src/a.js", bad("a")),
            ],
            vec!["src/a.js"],
            vec!["src/a.js"],
        ),
        (
            // A local base that sets `checkJs` (tsc -p tsconfig.json: unchecked; tsc -p
            // base.json, which includes everything under it: checked): never proven either.
            "local-base",
            vec![
                (
                    "base.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true } }"#.to_owned(),
                ),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./base.json", "compilerOptions": { "checkJs": false, "noEmit": true }, "include": ["src"] }"#.to_owned(),
                ),
                ("src/a.js", bad("a")),
            ],
            vec!["src/a.js"],
            vec![],
        ),
        (
            // A `tsconfig.base.json` the packages extend: their files are checked by the
            // packages, a file outside them is unknown (the base would check it if run), not
            // checked.
            "monorepo-base",
            vec![
                (
                    "tsconfig.base.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true } }"#.to_owned(),
                ),
                (
                    "packages/a/tsconfig.json",
                    r#"{ "extends": "../../tsconfig.base.json", "include": ["src"] }"#.to_owned(),
                ),
                ("packages/a/src/x.js", bad("x")),
                ("tools/y.js", bad("y")),
            ],
            vec!["packages/a/src/x.js", "tools/y.js"],
            vec![],
        ),
        (
            "named",
            vec![
                (
                    "project.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noEmit": true }, "include": ["src"] }"#.to_owned(),
                ),
                ("src/a.js", bad("a")),
                ("other/b.js", bad("b")),
            ],
            vec!["src/a.js", "other/b.js"],
            vec!["other/b.js"],
        ),
        (
            "checkjs-alone",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#.to_owned(),
                ),
                ("src/a.js", bad("a")),
            ],
            vec!["src/a.js"],
            vec![],
        ),
        (
            // tsc reports nothing under `noCheck`; an editor may: unknown, never reported.
            "nocheck",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": true, "noCheck": true, "noEmit": true }, "include": ["src"] }"#.to_owned(),
                ),
                ("src/a.js", bad("a")),
            ],
            vec!["src/a.js"],
            vec![],
        ),
        (
            "jsdoc-import",
            vec![
                ("app/tsconfig.json", app.clone()),
                (
                    "app/src/main.js",
                    "/** @import { O } from '../../lib/other.js' */\nexport const m = 1;\n".to_owned(),
                ),
                (
                    "lib/other.js",
                    format!("{BAD}/** @typedef {{number}} O */\nexport const o = 1;\n"),
                ),
            ],
            vec!["app/src/main.js", "lib/other.js"],
            vec![],
        ),
        (
            "pragmas",
            vec![
                ("app/tsconfig.json", app.clone()),
                ("app/src/off.js", format!("// @ts-nocheck\n{BAD}export {{}};\n")),
                ("lib/on.js", format!("// @ts-check\n{BAD}export {{}};\n")),
            ],
            vec!["app/src/off.js", "lib/on.js"],
            vec!["app/src/off.js"],
        ),
    ];
    for (name, files, asked, expected) in cases {
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (*path, text.as_str()))
            .collect();
        let (root, mut project) = open(name, &files, true);
        let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
        assert_eq!(
            unchecked(&mut project, &mut oracle, &root, &asked),
            expected,
            "{name}"
        );
        // Every JavaScript file with no pragma was asked, each once.
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// An import of a file added in another file brings it into the program (asked again: now
/// checked), removed takes it out (asked again: unchecked); the same through a JSDoc `@import`
/// the import graph does not record. A body edit asks nothing again.
#[test]
fn an_import_added_or_removed_elsewhere_moves_the_answer() {
    let main = format!("{BAD}export const m = 1;\n");
    let (root, mut project) = open(
        "edits",
        &[
            ("app/tsconfig.json", &checking(r#""src""#)),
            ("app/src/main.js", &main),
            (
                "lib/other.js",
                &format!("{BAD}/** @typedef {{number}} O */\nexport const o = 1;\n"),
            ),
        ],
        true,
    );
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let paths = ["app/src/main.js", "lib/other.js"];
    assert_eq!(
        unchecked(&mut project, &mut oracle, &root, &paths),
        ["lib/other.js"]
    );
    let main_path = full(&root, "app/src/main.js");
    let edit = |project: &mut Project<NodeResolver>, text: &str| {
        write(&root, "app/src/main.js", text);
        project.update(&main_path, text);
    };
    edit(
        &mut project,
        &format!("import {{ o }} from '../../lib/other.js';\n{BAD}export const m = o;\n"),
    );
    assert!(unchecked(&mut project, &mut oracle, &root, &paths).is_empty());
    edit(&mut project, &main);
    assert_eq!(
        unchecked(&mut project, &mut oracle, &root, &paths),
        ["lib/other.js"]
    );
    edit(
        &mut project,
        &format!("/** @import {{ O }} from '../../lib/other.js' */\n{main}"),
    );
    assert!(unchecked(&mut project, &mut oracle, &root, &paths).is_empty());
    let memberships = oracle.stats.memberships;
    // A body edit: nothing moves, `other.js` is not asked again.
    edit(
        &mut project,
        &format!("/** @import {{ O }} from '../../lib/other.js' */\n{main}const z = 2;\n"),
    );
    assert!(unchecked(&mut project, &mut oracle, &root, &paths).is_empty());
    assert_eq!(oracle.stats.memberships, memberships + 1, "only main.js");
    let _ = std::fs::remove_dir_all(&root);
}

/// Where the universe cannot be complete nothing is proven unchecked: no repository root, a
/// script's `--checkJs`, and without a workspace (`--no-resolve`); a file a program holds is
/// still proven checked.
#[test]
fn an_incomplete_universe_proves_only_checked() {
    let files = [
        ("app/tsconfig.json", checking(r#""src""#)),
        (
            "app/src/main.js",
            format!("import '../../lib/util.js';\n{BAD}export const m = 1;\n"),
        ),
        ("lib/util.js", format!("{BAD}export const u = 1;\n")),
        ("lib/other.js", format!("{BAD}export const o = 1;\n")),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    let paths = ["app/src/main.js", "lib/util.js", "lib/other.js"];

    let (root, mut project) = open("no-git", &files, false);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    assert!(unchecked(&mut project, &mut oracle, &root, &paths).is_empty());
    // The coverage proves `main.js` and `util.js` checked; `other.js` alone is asked: unknown.
    assert_eq!(
        (oracle.stats.memberships, oracle.stats.unknown),
        (1, 1),
        "{:?}",
        oracle.stats
    );
    let _ = std::fs::remove_dir_all(&root);

    let mut scripted = files.clone();
    scripted.push((
        "package.json",
        r#"{ "scripts": { "lint": "tsc --allowJs --checkJs --noEmit lib/other.js" } }"#,
    ));
    let (root, mut project) = open("script", &scripted, true);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    assert!(unchecked(&mut project, &mut oracle, &root, &paths).is_empty());
    let _ = std::fs::remove_dir_all(&root);

    // `--no-resolve`: no workspace, no configs opened; the default project still proves it.
    let root = scratch("no-resolve");
    for (path, text) in &files {
        write(&root, path, text);
    }
    write(&root, GIT.0, GIT.1);
    let mut project = Project::with_checks(RelativeResolver::default(), checks());
    project.update_many_owned(sources(&root, &files));
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    assert!(unchecked(&mut project, &mut oracle, &root, &paths).is_empty());
    assert!(oracle.stats.yes >= 1, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}

/// `Ask::Rejected` against tsc's diagnostics (TS2322 at the declared name, TS2339 at the
/// member): yes where TypeScript reports one of the codes starting in the span, no for another
/// code, a span the diagnostic starts outside, a suppressed one (`@ts-expect-error`), and an
/// unchecked file. UTF-16 positions after non-ASCII text. One semantic-diagnostics request per
/// file.
#[test]
fn rejected_agrees_with_tsc() {
    let typed = "const s = \"日本語🚀\";
const /*R:2322*/a: string = 1;
const /*R:2345*/b: string = 2;
const /*R:2345,2322*/c: string = 3;
// @ts-expect-error
const /*R:2322*/d: string = 4;
const n = { k: 1 };
/*R+:2339*/n.missing;
/*R:2339*/n.other;
export { s, a, b, c, d };
";
    let plain = "const n = 1;\n/*R:2339*/n.foo;\nexport {};\n";
    let (root, mut project) = open(
        "rejected",
        &[
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "strict": true, "noEmit": true, "target": "esnext", "module": "esnext" }, "include": ["src"] }"#,
            ),
            ("src/typed.ts", typed),
            ("src/plain.js", plain),
        ],
        true,
    );
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    assert_eq!(
        shown(&project, &root, "src/typed.ts"),
        ["not rejected b", "not rejected d", "not rejected n"]
    );
    // JavaScript no config checks (the coverage proves it unchecked: no config sets `checkJs`).
    assert_eq!(
        shown(&project, &root, "src/plain.js"),
        ["unchecked", "not rejected n"]
    );
    assert_eq!(oracle.stats.diagnostics, 2, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}

/// rev-pr42 B1: `Ask::Rejected` reads every program holding the file. A solution references a
/// lenient and a strict project, both including `src`; `tsc -b` (7.0.2) reports TS7006 at `x`
/// and `y` (the strict project), none at `ok`. The default project is the lenient one: the
/// strict one's report is still found (yes: the non-gate form and the gate both stay silent),
/// and no is proven only in a repository, where every program is known.
#[test]
fn rejected_reads_every_program_holding_the_file() {
    let lenient = r#"{ "compilerOptions": { "composite": true, "strict": false, "noEmit": true, "target": "esnext", "module": "esnext" }, "include": ["src"] }"#;
    let strict = r#"{ "compilerOptions": { "composite": true, "strict": true, "noEmit": true, "target": "esnext", "module": "esnext" }, "include": ["src"] }"#;
    let a = "export function f(/*R:7006*/x, /*G:7006*/y) { return [x, y]; }\nexport const /*G:2322*/ok: string = \"s\";\n";
    let files = [
        (
            "tsconfig.json",
            r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }, { "path": "./tsconfig.strict.json" }] }"#,
        ),
        ("tsconfig.app.json", lenient),
        ("tsconfig.strict.json", strict),
        ("src/a.ts", a),
    ];
    let (root, mut project) = open("rejected-holders", &files, true);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    assert_eq!(shown(&project, &root, "src/a.ts"), ["accepted ok"]);
    let _ = std::fs::remove_dir_all(&root);

    // No repository: another program may hold the file, so no is never proven (the gate is
    // silent), while the strict project's report is still found.
    let (root, mut project) = open("rejected-holders-no-git", &files, false);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    assert!(shown(&project, &root, "src/a.ts").is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// rev-pr42 B2: a config edit that keeps the config listed reaches TypeScript (the host's
/// `invalidate` has the type layer read it again): `strict` turned on reports TS7006 at once,
/// as `tsc -p` does after the edit.
#[test]
fn a_config_edit_reaches_typescript() {
    let config = |strict: bool| {
        format!(
            r#"{{ "compilerOptions": {{ "strict": {strict}, "noEmit": true, "target": "esnext", "module": "esnext" }}, "include": ["src"] }}"#
        )
    };
    let a = "export function f(/*R:7006*/x) { return x; }\n";
    let lenient = config(false);
    let (root, mut project) = open(
        "config-edit",
        &[("tsconfig.json", lenient.as_str()), ("src/a.ts", a)],
        true,
    );
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    assert_eq!(shown(&project, &root, "src/a.ts"), ["not rejected x"]);
    let edit = |project: &mut Project<NodeResolver>, text: &str| {
        write(&root, "tsconfig.json", text);
        project.invalidate(&[&full(&root, "tsconfig.json")]);
    };
    edit(&mut project, &config(true));
    pass(&mut project, &mut oracle);
    assert!(shown(&project, &root, "src/a.ts").is_empty());
    edit(&mut project, &lenient);
    pass(&mut project, &mut oracle);
    assert_eq!(shown(&project, &root, "src/a.ts"), ["not rejected x"]);
    let _ = std::fs::remove_dir_all(&root);
}

/// sol-pr42 P1: a program reading a file the host does not track (a gitignored importer its
/// `include` names) may hold any file through it unseen, so nothing is proven unchecked there
/// for a live host (`--watch`, the language server: observed directories). Here the ignored
/// `main.js` imports nothing yet; `tsc -p app` would check `other.js` once it does, an edit the
/// host never hears. The host is told once (#148, `Stats::unseen`).
#[test]
fn an_untracked_importer_proves_nothing_unchecked() {
    let (root, mut project) = untracked_importer("untracked", true);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    assert!(
        unchecked(
            &mut project,
            &mut oracle,
            &root,
            &["app/src/tracked.js", "lib/other.js"]
        )
        .is_empty()
    );
    assert_eq!(
        oracle.stats.unseen,
        Some((
            spelled(&root, "app/tsconfig.json"),
            spelled(&root, "app/src/main.js")
        ))
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// #148: the same layout in a single run (`solid-check` without `--watch`: no observed
/// directories). The ignored importer is read as it is on disk and cannot change before the
/// answers are used: `tsc -p app` checks `tracked.js` (in `src`) and not `other.js`, as
/// answered; nothing to tell the host.
#[test]
fn an_untracked_importer_is_read_as_it_is_in_a_single_run() {
    let (root, mut project) = untracked_importer("untracked-once", false);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    assert_eq!(
        unchecked(
            &mut project,
            &mut oracle,
            &root,
            &["app/src/tracked.js", "lib/other.js"]
        ),
        ["lib/other.js"]
    );
    assert_eq!(oracle.stats.unseen, None);
    let _ = std::fs::remove_dir_all(&root);
}

/// A repository whose `app` program includes a gitignored `main.js` the host does not hold,
/// with `tracked.js` beside it and `lib/other.js` outside it; `live`: the host observes the
/// root.
fn untracked_importer(name: &str, live: bool) -> (PathBuf, Project<NodeResolver>) {
    let root = scratch(name);
    let files = [
        ("app/tsconfig.json", checking(r#""src""#)),
        ("app/src/main.js", format!("{BAD}export const m = 1;\n")),
        ("app/src/tracked.js", format!("{BAD}export const t = 1;\n")),
        ("lib/other.js", format!("{BAD}export const o = 1;\n")),
        (".gitignore", "app/src/main.js\n".to_owned()),
    ];
    for (path, text) in &files {
        write(&root, path, text);
    }
    write(&root, GIT.0, GIT.1);
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_observed_workspace(vec![root.clone()], live.then(|| vec![root.clone()]));
    let mut project = Project::with_checks(resolver, checks());
    // The host's files: the ignored one is not among them.
    project.update_many_owned(
        ["app/src/tracked.js", "lib/other.js"]
            .iter()
            .map(|path| {
                (
                    full(&root, path),
                    std::fs::read_to_string(root.join(path)).unwrap(),
                )
            })
            .collect::<Vec<(String, String)>>(),
    );
    (root, project)
}

/// #148 (audit 3, g2 caveat 1): one program anywhere in the repository reading a module the
/// host does not hold (a `.mjs` script its `include` takes, which the walk does not load) left
/// every `Ask::Rejected` of every file unknown, the programs that do not hold the file
/// included: a repository of many probe directories answered unknown where each one alone
/// answered no. In a single run that program is read as it is: `tsc -p app` accepts `ok`, so
/// the gate reports it. A live host never hears the script's edits: unknown, and it is told
/// once.
#[test]
fn an_untracked_module_elsewhere_leaves_rejected_proven_in_a_single_run() {
    let files = [
        (
            "app/tsconfig.json",
            r#"{ "compilerOptions": { "strict": true, "noEmit": true, "target": "esnext", "module": "esnext" }, "include": ["src"] }"#,
        ),
        (
            "app/src/a.ts",
            "const ok = 1;\nexport const v: number = /*G:2322*/ok;\n",
        ),
        (
            "tools/tsconfig.json",
            r#"{ "compilerOptions": { "allowJs": true, "noEmit": true, "target": "esnext", "module": "esnext" }, "include": ["."] }"#,
        ),
        ("tools/gen.mjs", "export const generated = 1;\n"),
    ];
    for live in [false, true] {
        let root = scratch(if live { "unseen-live" } else { "unseen-once" });
        for (path, text) in &files {
            write(&root, path, text);
        }
        write(&root, GIT.0, GIT.1);
        let resolver = NodeResolver::new(ResolveOptions::default());
        resolver.set_observed_workspace(vec![root.clone()], live.then(|| vec![root.clone()]));
        let mut project = Project::with_checks(resolver, checks());
        project.update_many_owned(sources(&root, &files));
        let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
        pass(&mut project, &mut oracle);
        let shown = shown(&project, &root, "app/src/a.ts");
        if live {
            assert!(shown.is_empty(), "{shown:?}");
            assert_eq!(
                oracle.stats.unseen,
                Some((
                    spelled(&root, "tools/tsconfig.json"),
                    spelled(&root, "tools/gen.mjs")
                ))
            );
        } else {
            assert_eq!(shown, ["accepted ok"]);
            assert_eq!(oracle.stats.unseen, None);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// One single run over `root` sharing the disk cache `store` (a fresh resolver, project and
/// oracle, as `solid-check` without `--watch`), the host holding `tracked`: what the probe
/// shows in `path`, and how many of the batch's questions came from the cache.
fn cached_run(
    root: &Path,
    store: &std::sync::Arc<solid_project::cache::MemoryStore>,
    tracked: &[&str],
    path: &str,
) -> (Vec<String>, usize) {
    // What the test just wrote settles first: a file changed within a clock tick of the
    // session's start is not recorded as read, and nothing read through it is kept (#164).
    std::thread::sleep(std::time::Duration::from_millis(30));
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.to_owned()]);
    let mut project = Project::with_checks(resolver, checks());
    project.set_store(Some(store.clone()));
    project.update_many_owned(
        tracked
            .iter()
            .map(|path| {
                (
                    full(root, path),
                    std::fs::read_to_string(root.join(path)).unwrap(),
                )
            })
            .collect::<Vec<(String, String)>>(),
    );
    project.set_type_env(1);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let from_cache = batch.from_cache;
    let reply = if batch.requests.is_empty() {
        Ok(solid_project::TypeReply::default())
    } else {
        oracle.answer(&batch)
    };
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    (shown(&project, root, path), from_cache)
}

/// #158: `Ask::Rejected` through the disk cache follows the declaration files the host does not
/// load. A gitignored `globals.d.ts` declares `H`: `number` makes `tsc` accept `v` (the gate
/// reports it), `string` makes it TS2322 at `v` (silent). Its text is in the membership key: each warm
/// run answers as a cold one, and an unchanged one answers from the cache. A declaration file
/// outside the repository (a relative import out of it) is in no key: an answer read through
/// it is never kept, so its edit is seen too.
#[test]
fn rejected_through_the_cache_follows_unloaded_declarations() {
    let root = scratch("cache-globals");
    let config = r#"{ "compilerOptions": { "strict": true, "noEmit": true, "target": "esnext", "module": "esnext", "moduleResolution": "bundler" }, "include": ["src"] }"#;
    write(&root, GIT.0, GIT.1);
    write(&root, "tsconfig.json", config);
    write(&root, ".gitignore", "src/globals.d.ts\n");
    write(&root, "src/a.ts", "export const /*G:2322*/v: number = H;\n");
    let global = |kind: &str| format!("declare var H: {kind};\n");
    write(&root, "src/globals.d.ts", &global("number"));
    let store = std::sync::Arc::new(solid_project::cache::MemoryStore::new());
    let run = || cached_run(&root, &store, &["src/a.ts"], "src/a.ts");
    assert_eq!(run(), (vec!["accepted v".to_owned()], 0));
    assert_eq!(run(), (vec!["accepted v".to_owned()], 1));
    write(&root, "src/globals.d.ts", &global("string"));
    assert_eq!(run(), (Vec::<String>::new(), 0));
    assert_eq!(run(), (Vec::<String>::new(), 1));
    write(&root, "src/globals.d.ts", &global("number"));
    assert_eq!(run().0, ["accepted v"]);
    let _ = std::fs::remove_dir_all(&root);

    // Outside the repository: `../ext/n.d.ts` from its root.
    let root = scratch("cache-outside");
    let outside = root.with_file_name(format!(
        "{}-ext",
        root.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_dir_all(&outside);
    let ext = outside.file_name().unwrap().to_string_lossy().into_owned();
    write(&root, GIT.0, GIT.1);
    write(&root, "tsconfig.json", config);
    write(
        &root,
        "src/a.ts",
        &format!("import type {{ N }} from '../../{ext}/n';\nexport const /*G:2322*/v: N = 1;\n"),
    );
    write(&outside, "n.d.ts", "export type N = number;\n");
    let run = || cached_run(&root, &store, &["src/a.ts"], "src/a.ts");
    assert_eq!(run(), (vec!["accepted v".to_owned()], 0));
    // Not kept: asked again.
    assert_eq!(run(), (vec!["accepted v".to_owned()], 0));
    write(&outside, "n.d.ts", "export type N = string;\n");
    assert_eq!(run(), (Vec::<String>::new(), 0));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&outside);
}
