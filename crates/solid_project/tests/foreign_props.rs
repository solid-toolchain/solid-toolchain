//! Cross-module prop constancy (PR2 X1, `solid_project`'s foreign-props fact): a component its
//! module exports, rendered there and by its importers, whose prop is constant at every site:
//! a snapshot of it never goes stale, so `solid/reactivity` stays silent, but only when the
//! world is closed (every way to reach the component is a tag the host reads) and every
//! importer's tag passes the prop constant. Each attack on the closure keeps the report.
//!
//! The fact walks the repository on disk (the root holding `.git`): the fixtures are written
//! to a temporary directory, and the project holds the files a run would load.

use std::path::PathBuf;

use solid_project::{Checks, Project, RelativeResolver};

/// Relative imports; bare specifiers left outside the project.
struct Relative;

impl solid_project::Resolver for Relative {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        RelativeResolver::default().resolve(importer, specifier, files)
    }

    fn js_programs(&self, _: &str) -> solid_project::JsPrograms {
        solid_project::JsPrograms::Unchecked
    }
}

/// A repository on disk: `.git`, a private package, and `files` (relative paths). The project
/// holds the files `held` names (all the code files when `None`).
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(test: &str, files: &[(&str, &str)]) -> Fixture {
        let base =
            std::env::temp_dir().join(format!("solid-foreign-props-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".git")).unwrap();
        let root = std::fs::canonicalize(&base).unwrap();
        let mut all: Vec<(&str, &str)> = vec![("package.json", PRIVATE)];
        for &(path, text) in files {
            all.retain(|(existing, _)| *existing != path);
            all.push((path, text));
        }
        for (path, text) in all {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Fixture { root }
    }

    fn path(&self, relative: &str) -> String {
        self.root.join(relative).to_string_lossy().into_owned()
    }

    /// A project holding `held` (relative paths), read from disk.
    fn project(&self, held: &[&str]) -> Project<Relative> {
        let mut project = Project::with_checks(Relative, Checks::default());
        let files: Vec<(String, String)> = held
            .iter()
            .map(|relative| {
                let text = std::fs::read_to_string(self.root.join(relative)).unwrap();
                (self.path(relative), text)
            })
            .collect();
        project.update_many(
            files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        project
    }

    /// The `solid/reactivity` reports in `relative`, as the source they cover.
    fn reported<R: solid_project::Resolver>(
        &self,
        project: &Project<R>,
        relative: &str,
    ) -> Vec<String> {
        let file = project.graph().file(&self.path(relative)).unwrap();
        let text = project.text(file).unwrap();
        project
            .diagnostics(file)
            .into_iter()
            .filter(|diagnostic| diagnostic.code == "solid/reactivity")
            .map(|diagnostic| {
                text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect()
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const PRIVATE: &str = r#"{ "name": "app", "private": true, "type": "module" }"#;

/// `Row` snapshots `props.label` and shows it: stale only if some site's `label` changes.
const ROW: &str = "export function Row(props) {
  const label = props.label;
  return <div>{label}</div>;
}
";

/// Every importer's tag passes `label` constant: a string, a bare attribute, a plain name.
const APP: &str = "import { Row } from './Row';
const name = 'n';
export function App() {
  return <><Row label=\"a\" /><Row label={name}></Row><Row /></>;
}
";

/// `files` over the base fixture (`Row.tsx`, `App.tsx`), with the reports in `Row.tsx` of a
/// project holding the code files `held` (the base two and the added ones when `None`).
fn row_reports(test: &str, files: &[(&str, &str)], held: Option<&[&str]>) -> usize {
    let mut all = vec![("src/Row.tsx", ROW), ("src/App.tsx", APP)];
    all.extend_from_slice(files);
    let fixture = Fixture::new(test, &all);
    let held: Vec<&str> = match held {
        Some(held) => held.to_vec(),
        None => all
            .iter()
            .map(|(path, _)| *path)
            .filter(|path| !path.ends_with(".json") && !path.ends_with(".html"))
            .collect(),
    };
    let project = fixture.project(&held);
    fixture.reported(&project, "src/Row.tsx").len()
}

#[test]
fn constant_sites_in_a_closed_world_silence_the_snapshot() {
    assert_eq!(row_reports("closed", &[], None), 0);
}

#[test]
fn a_changing_site_keeps_the_report() {
    let dynamic = "import { createSignal } from 'solid-js';
import { Row } from './Row';
export function Other() {
  const [s] = createSignal('a');
  return <Row label={s()} />;
}
";
    assert_eq!(
        row_reports("changing", &[("src/Other.tsx", dynamic)], None),
        1
    );
    // A member read, a spread, nested JSX: each may change, or hide the key.
    for (test, tag) in [
        ("member", "<Row label={o.k} />"),
        ("spread", "<Row {...o} />"),
        ("jsx", "<Row label={<b />} />"),
        ("namespaced", "<Row attr:label=\"a\" />"),
    ] {
        let other = format!(
            "import {{ Row }} from './Row';\nconst o = {{ k: 'a' }};\nexport const Other = () => {tag};\n"
        );
        assert_eq!(
            row_reports(test, &[("src/Other.tsx", &other)], None),
            1,
            "{tag}"
        );
    }
}

#[test]
fn an_importer_that_does_more_than_render_it_keeps_the_report() {
    for (test, other) in [
        ("reexport", "export { Row } from './Row';\n"),
        ("star", "export * from './Row';\n"),
        (
            "value",
            "import { Row } from './Row';\nexport const C = Row;\n",
        ),
        (
            "dynamic-component",
            "import { Row } from './Row';\nimport { Dynamic } from '@solidjs/web';\nexport const C = () => <Dynamic component={Row} label=\"a\" />;\n",
        ),
        (
            "namespace-value",
            "import * as M from './Row';\nexport const C = M.Row;\n",
        ),
        (
            "dynamic-import",
            "export const load = () => import('./Row').then(m => m.Row);\n",
        ),
        (
            "import-equals",
            "import R = require('./Row');\nexport const C = R;\n",
        ),
    ] {
        assert_eq!(
            row_reports(test, &[("src/Other.tsx", other)], None),
            1,
            "{test}"
        );
    }
}

#[test]
fn an_importer_that_only_renders_it_another_way_is_read() {
    for (test, other) in [
        (
            "namespace-tag",
            "import * as M from './Row';\nexport const C = () => <M.Row label=\"a\" />;\n",
        ),
        (
            "awaited-names",
            "export async function f() { const { Row: _, ...rest } = await import('./Row'); return rest; }\n",
        ),
        (
            "awaited-other",
            "export const other = 1;\nexport async function f() { const { other } = await import('./Other'); return other; }\n",
        ),
        (
            "typeof",
            "import { Row } from './Row';\nexport type P = Parameters<typeof Row>[0];\n",
        ),
    ] {
        let expected = usize::from(test == "awaited-names");
        assert_eq!(
            row_reports(test, &[("src/Other.tsx", other)], None),
            expected,
            "{test}"
        );
    }
}

#[test]
fn a_way_around_the_graph_keeps_the_report() {
    for (test, files) in [
        // A module loaded by a computed name, or a pattern that matches the file.
        (
            "computed",
            vec![(
                "src/load.ts",
                "export const load = (n: string) => import(n);\n",
            )],
        ),
        (
            "template",
            vec![(
                "src/load.ts",
                "export const load = (n: string) => import(`./${n}.tsx`);\n",
            )],
        ),
        (
            "glob",
            vec![(
                "src/load.ts",
                "export const all = import.meta.glob('./*.tsx');\n",
            )],
        ),
        (
            "require",
            vec![("src/load.ts", "export const r = require('./Row');\n")],
        ),
        (
            "mock",
            vec![(
                "src/load.test.ts",
                "import { vi } from 'vitest';\nvi.mock('./Row', async importOriginal => importOriginal());\n",
            )],
        ),
        (
            "eval",
            vec![(
                "src/load.ts",
                "export const r = eval(\"import('./Row')\");\n",
            )],
        ),
        // An import the resolver left outside the project that may name it.
        (
            "alias",
            vec![(
                "src/load.tsx",
                "import { Row } from '@/Row';\nexport const R = () => <Row label={x()} />;\n",
            )],
        ),
        (
            "self",
            vec![(
                "src/load.tsx",
                "import { Row } from 'app/src/Row';\nexport const R = () => <Row label={x()} />;\n",
            )],
        ),
        // A file another compiler reads imports from.
        (
            "mdx",
            vec![(
                "docs/page.mdx",
                "import { Row } from '../src/Row';\n\n<Row label={x} />\n",
            )],
        ),
        // A config, a page, a manifest naming it.
        (
            "config",
            vec![(
                "vite.config.ts",
                "export default { resolve: { alias: { row: './src/Row.tsx' } } };\n",
            )],
        ),
        (
            "page",
            vec![(
                "index.html",
                "<script type=\"module\">import('/src/Row.tsx')</script>\n",
            )],
        ),
        // A published package with no exports map: any file is importable.
        (
            "public",
            vec![("package.json", r#"{ "name": "lib", "type": "module" }"#)],
        ),
        (
            "exports",
            vec![(
                "package.json",
                r#"{ "name": "lib", "exports": { "./*": "./src/*.tsx" } }"#,
            )],
        ),
    ] {
        assert_eq!(row_reports(test, &files, None), 1, "{test}");
    }
    // A file on disk the project does not hold, importing it.
    let script = (
        "scripts/use.tsx",
        "import { Row } from '../src/Row';\nexport const R = () => <Row label={x()} />;\n",
    );
    assert_eq!(
        row_reports("unheld", &[script], Some(&["src/Row.tsx", "src/App.tsx"])),
        1
    );
}

#[test]
fn what_cannot_reach_it_leaves_the_world_closed() {
    for (test, files) in [
        (
            "glob-other",
            vec![(
                "src/load.ts",
                "export const all = import.meta.glob('./*.webp');\n",
            )],
        ),
        (
            "pattern-other",
            vec![(
                "src/load.ts",
                "import { join } from 'node:path';\nexport const loadContract = (n: string) => import(join('/m', n, `${n}.contract.ts`));\n",
            )],
        ),
        (
            "named-const",
            vec![(
                "src/load.ts",
                "const url = '/src/state.ts';\nexport const loadState = () => import(url);\n",
            )],
        ),
        // Text naming the stem inside a word, a bundle holding a copy of the code.
        (
            "word",
            vec![(
                "vite.config.ts",
                "export default { define: { __ROWS__: 'true' } };\n",
            )],
        ),
        (
            "bundle",
            vec![(
                "dist/out.js",
                "function Row(props) { const label = props.label; }\n",
            )],
        ),
        // A package that publishes only its entry.
        (
            "exports-entry",
            vec![(
                "package.json",
                r#"{ "name": "lib", "exports": { ".": "./dist/index.js" } }"#,
            )],
        ),
    ] {
        let held: Vec<&str> = ["src/Row.tsx", "src/App.tsx"]
            .into_iter()
            .chain(
                files
                    .iter()
                    .map(|(path, _)| *path)
                    .filter(|path| path.starts_with("src/") || path.ends_with("config.ts")),
            )
            .collect();
        assert_eq!(row_reports(test, &files, Some(&held)), 0, "{test}");
    }
}

#[test]
fn a_default_export_keeps_the_report() {
    let row = "export default function Row(props) {
  const label = props.label;
  return <div>{label}</div>;
}
";
    let app = "import Row from './Row';\nexport const App = () => <Row label=\"a\" />;\n";
    let fixture = Fixture::new("default", &[("src/Row.tsx", row), ("src/App.tsx", app)]);
    let project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
}

/// `props.pick()` hands the props object to the importer's function as `this`: silent only
/// when every importer passes a function that cannot use it.
#[test]
fn a_method_of_the_props_asks_the_importers_functions() {
    let row = "export function Row(props) {
  const label = props.label;
  return <div onClick={() => props.pick()}>{label}</div>;
}
";
    let with = |test: &str, app: &str| {
        let fixture = Fixture::new(
            test,
            &[
                ("src/Row.tsx", row),
                ("src/App.tsx", app),
                ("src/actions.ts", ACTIONS),
            ],
        );
        let project = fixture.project(&["src/Row.tsx", "src/App.tsx", "src/actions.ts"]);
        fixture.reported(&project, "src/Row.tsx").len()
    };
    for (test, pick) in [
        ("arrow", "() => 1"),
        ("bound-arrow", "go"),
        ("declared", "plain"),
        ("signal", "count"),
        ("imported", "close"),
        ("namespace", "A.close"),
    ] {
        let app = format!(
            "import {{ createSignal }} from 'solid-js';
import {{ close }} from './actions';
import * as A from './actions';
import {{ Row }} from './Row';
const go = () => 1;
function plain() {{ return 1; }}
export function App() {{
  const [count] = createSignal(0);
  return <Row label=\"a\" pick={{{pick}}} />;
}}
"
        );
        assert_eq!(with(test, &app), 0, "{test}");
    }
    for (test, pick) in [
        ("this", "writes"),
        ("member", "o.f"),
        ("imported-this", "A.writes"),
    ] {
        let app = format!(
            "import * as A from './actions';
import {{ Row }} from './Row';
const o = {{ f() {{ return 1; }} }};
function writes() {{ this.label = 'b'; }}
export const App = () => <Row label=\"a\" pick={{{pick}}} />;
"
        );
        assert_eq!(with(test, &app), 1, "{test}");
    }
}

const ACTIONS: &str = "export function close() { return 1; }
export function writes() { this.label = 'b'; }
";

/// The answer follows edits: an importer's tag changed, a file added on disk.
#[test]
fn an_edit_moves_the_answer() {
    let fixture = Fixture::new("edit", &[("src/Row.tsx", ROW), ("src/App.tsx", APP)]);
    let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 0);
    let changed = APP.replace("label={name}", "label={name.toUpperCase()}");
    project.update(&fixture.path("src/App.tsx"), &changed);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
    project.update(&fixture.path("src/App.tsx"), APP);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 0);
    // A script the project does not hold, written on disk, importing it.
    fixture.write(
        "scripts/use.tsx",
        "import { Row } from '../src/Row';\nexport const R = () => <Row label={x()} />;\n",
    );
    let path = fixture.path("scripts/use.tsx");
    project.disk_changed(&[path.as_str()]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
}

/// The walk's listing and the files it read from disk stay across edits (only a change on
/// disk moves them): a file written behind the project's back is not seen by an edit of a
/// graph file (nothing walked or read again), and is once the host reports it. Each kind of
/// change is seen: an edit of a file read, an add, a removal, a rename, a directory, a link,
/// a file another compiler reads.
#[test]
fn only_a_change_on_disk_walks_again() {
    let naming = "import { Row } from '../src/Row';\nexport const R = () => <Row label={x()} />;\n";
    let fixture = Fixture::new(
        "incremental",
        &[
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("scripts/a.mjs", "export const a = 1;\n"),
        ],
    );
    let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    let reports = |project: &Project<Relative>| fixture.reported(project, "src/Row.tsx").len();
    assert_eq!(reports(&project), 0);
    // An edit of a file the walk read, unreported: an edit of a graph file reads it not again.
    fixture.write("scripts/a.mjs", naming);
    project.update(&fixture.path("src/App.tsx"), &format!("{APP}\n"));
    assert_eq!(reports(&project), 0, "an edit reads no disk file again");
    let a = fixture.path("scripts/a.mjs");
    project.disk_changed(&[a.as_str()]);
    assert_eq!(reports(&project), 1, "the edit on disk is read");
    fixture.write("scripts/a.mjs", "export const a = 1;\n");
    project.disk_changed(&[a.as_str()]);
    assert_eq!(reports(&project), 0);
    // An add, unreported: not walked by an edit; reported: walked again.
    fixture.write("scripts/b.tsx", naming);
    project.update(&fixture.path("src/App.tsx"), APP);
    assert_eq!(reports(&project), 0, "an edit walks no directory again");
    let b = fixture.path("scripts/b.tsx");
    project.disk_changed(&[b.as_str()]);
    assert_eq!(reports(&project), 1, "the add is walked");
    // A rename: the old path gone, the new one added.
    let c = fixture.path("scripts/c.tsx");
    std::fs::rename(&b, &c).unwrap();
    project.disk_changed(&[b.as_str(), c.as_str()]);
    assert_eq!(reports(&project), 1, "the renamed file is walked");
    // A removal.
    std::fs::remove_file(&c).unwrap();
    project.disk_changed(&[c.as_str()]);
    assert_eq!(reports(&project), 0, "the removal is walked");
    // A directory added with a file in it, reported as the directory.
    fixture.write("tools/deep/d.tsx", naming);
    let tools = fixture.path("tools");
    project.disk_changed(&[tools.as_str()]);
    assert_eq!(reports(&project), 1, "the directory is walked");
    std::fs::remove_dir_all(&tools).unwrap();
    project.disk_changed(&[tools.as_str()]);
    assert_eq!(reports(&project), 0, "the directory removed is walked");
    // A file another compiler reads imports from.
    fixture.write("docs/page.mdx", "# Page\n");
    let mdx = fixture.path("docs/page.mdx");
    project.disk_changed(&[mdx.as_str()]);
    assert_eq!(reports(&project), 1, "the .mdx file opens the world");
    std::fs::remove_file(&mdx).unwrap();
    project.disk_changed(&[mdx.as_str()]);
    assert_eq!(reports(&project), 0);
    // A link out of the repository.
    #[cfg(unix)]
    {
        let link = fixture.path("out");
        std::os::unix::fs::symlink(std::env::temp_dir(), &link).unwrap();
        project.disk_changed(&[link.as_str()]);
        assert_eq!(reports(&project), 1, "the link out opens the world");
        std::fs::remove_file(&link).unwrap();
        project.disk_changed(&[link.as_str()]);
        assert_eq!(reports(&project), 0, "the link removed is walked");
    }
    // A change below `node_modules` walks nothing: the walk skips it.
    fixture.write("node_modules/p/index.js", naming);
    let module = fixture.path("node_modules/p/index.js");
    project.disk_changed(&[module.as_str()]);
    assert_eq!(reports(&project), 0);
    // A file the project starts holding (the graph's files moved): walked again.
    fixture.write("src/Other.tsx", "export const o = 1;\n");
    fixture.write("scripts/e.tsx", naming);
    project.update(&fixture.path("src/Other.tsx"), "export const o = 1;\n");
    assert_eq!(
        reports(&project),
        1,
        "a file added to the project walks again"
    );
}

/// A change reported under another spelling of the repository's path (a link to it) is not
/// matched to the walk's listing: every repository is walked and read again.
#[cfg(unix)]
#[test]
fn a_change_named_through_a_link_walks_again() {
    let fixture = Fixture::new(
        "spelled",
        &[
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("scripts/a.mjs", "export const a = 1;\n"),
        ],
    );
    let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 0);
    let alias =
        std::env::temp_dir().join(format!("solid-foreign-props-alias-{}", std::process::id()));
    let _ = std::fs::remove_file(&alias);
    std::os::unix::fs::symlink(&fixture.root, &alias).unwrap();
    fixture.write(
        "scripts/a.mjs",
        "import { Row } from '../src/Row';\nexport const R = () => <Row label={x()} />;\n",
    );
    let named = alias.join("scripts/a.mjs").to_string_lossy().into_owned();
    project.disk_changed(&[named.as_str()]);
    let reports = fixture.reported(&project, "src/Row.tsx").len();
    std::fs::remove_file(&alias).unwrap();
    assert_eq!(reports, 1);
}

/// The answer rests on facts each file's checks stored (`FileFacts`), never on reading the
/// project's files again: a warm load from the store reads none, and answers as the cold one.
#[test]
fn a_warm_store_answers_without_reading() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use solid_project::cache::{MemoryStore, Store};

    for (app, reports) in [
        (APP, 0),
        (&*APP.replace("label={name}", "label={String(name)}"), 1),
    ] {
        let fixture = Fixture::new("warm", &[("src/Row.tsx", ROW), ("src/App.tsx", app)]);
        let held = ["src/Row.tsx", "src/App.tsx"];
        let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
        let reads = Arc::new(AtomicUsize::new(0));
        let load = |store: &Arc<dyn Store>| {
            let mut project = Project::with_checks(Relative, Checks::default());
            project.set_store(Some(store.clone()));
            let counted = Arc::clone(&reads);
            project.set_reader(Some(Arc::new(move |path: &str| {
                counted.fetch_add(1, Ordering::Relaxed);
                std::fs::read_to_string(path).ok()
            })));
            project.update_many_contents(held.iter().map(|relative| {
                let text = std::fs::read_to_string(fixture.root.join(relative)).unwrap();
                (
                    fixture.path(relative),
                    solid_project::Contents::Unread(solid_project::cache::Digest::of(&text)),
                )
            }));
            project
        };
        let cold = load(&store);
        assert_eq!(
            fixture.reported(&cold, "src/Row.tsx").len(),
            reports,
            "{app}"
        );
        reads.store(0, Ordering::Relaxed);
        let warm = load(&store);
        assert_eq!(
            reads.load(Ordering::Relaxed),
            0,
            "a warm load reads nothing"
        );
        let file = warm.graph().file(&fixture.path("src/Row.tsx")).unwrap();
        let found: Vec<_> = warm
            .diagnostics(file)
            .into_iter()
            .filter(|diagnostic| diagnostic.code == "solid/reactivity")
            .collect();
        assert_eq!(found.len(), reports, "{app}");
    }
}

/// A module the project holds summaries only (a package's, an ignored file: no checks, no
/// text, `Project::set_modules`) is read from disk as the walk reads files the graph does not
/// hold: a computed load there opens the world.
#[test]
fn a_module_held_summaries_only_is_read_from_disk() {
    for (script, reports) in [
        ("export const run = () => 1;\n", 0),
        ("export const run = (name) => import(name);\n", 1),
    ] {
        let fixture = Fixture::new(
            "library",
            &[
                ("src/Row.tsx", ROW),
                ("src/App.tsx", APP),
                ("scripts/run.mjs", script),
            ],
        );
        let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
        project.set_modules([(fixture.path("scripts/run.mjs"), Vec::new(), None)]);
        assert_eq!(
            fixture.reported(&project, "src/Row.tsx").len(),
            reports,
            "{script}"
        );
    }
}

/// A project whose `Other` importer is in `files` (with the base `Row.tsx` and `App.tsx`):
/// the reports in `Row.tsx`, every code file held.
fn reports_with(test: &str, files: &[(&str, &str)]) -> usize {
    let code = |path: &&str| {
        let name = path.rsplit('/').next().unwrap_or(path);
        !name.starts_with('.')
            && [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs"]
                .iter()
                .any(|extension| name.ends_with(extension))
    };
    let held: Vec<&str> = ["src/Row.tsx", "src/App.tsx"]
        .into_iter()
        .chain(files.iter().map(|(path, _)| *path).filter(code))
        .collect();
    row_reports(test, files, Some(&held))
}

/// Review B1: an importer the resolver leaves unresolved (a root-relative path Vite resolves
/// from the root, a query) is no importer the host reads: the world is open.
#[test]
fn an_unresolved_import_opens_the_world() {
    for (test, specifier) in [
        ("root-relative", "/src/Row.tsx"),
        ("query", "./Row.tsx?v=1"),
    ] {
        let other = format!(
            "import {{ createSignal }} from 'solid-js';
import {{ Row }} from '{specifier}';
export const [n, setN] = createSignal(0);
export function Other() {{ return <Row label={{n()}} />; }}
"
        );
        assert_eq!(
            reports_with(test, &[("src/Other.tsx", &other)]),
            1,
            "{test}"
        );
    }
}

/// Relative imports, and the paths `answers` gives for other specifiers (a host's resolver
/// naming a file the project does not hold: a package's, a script the run does not load).
struct Answering {
    answers: Vec<(String, String)>,
}

impl solid_project::Resolver for Answering {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        match self.answers.iter().find(|(asked, _)| asked == specifier) {
            Some((_, answer)) => solid_project::Resolution::File(answer.clone()),
            None => RelativeResolver::default().resolve(importer, specifier, files),
        }
    }

    fn js_programs(&self, _: &str) -> solid_project::JsPrograms {
        solid_project::JsPrograms::Unchecked
    }
}

/// Review B1, an import the resolver answered with a file the project does not hold: one under
/// `node_modules` (a package's) or under the root (which the walk reads) keeps the world
/// closed; one elsewhere may import anything.
#[test]
fn an_import_of_a_file_the_project_does_not_hold() {
    let other = "import { Row } from './Row';
import { run } from 'tool';
run();
export const Other = () => <Row label=\"b\" />;
";
    let plain = "export const run = () => 0;\n";
    let rendering = "import { createSignal } from 'solid-js';
import { Row } from '../src/Row';
const [n] = createSignal(0);
export const run = () => <Row label={n()} />;
";
    for (test, answer, script, expected) in [
        ("package", "node_modules/tool/index.js", plain, 0),
        (
            "package-store",
            "../store/node_modules/tool/index.js",
            plain,
            0,
        ),
        ("under-root", "scripts/tool.mjs", plain, 0),
        ("under-root-renders", "scripts/tool.mjs", rendering, 1),
        ("outside", "../elsewhere/tool.mjs", plain, 1),
    ] {
        let files = [
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("src/Other.tsx", other),
            ("scripts/tool.mjs", script),
            ("node_modules/tool/index.js", plain),
        ];
        let fixture = Fixture::new(test, &files);
        let mut project = Project::with_checks(
            Answering {
                answers: vec![("tool".to_owned(), fixture.path(answer))],
            },
            Checks::default(),
        );
        let held: Vec<(String, String)> = ["src/Row.tsx", "src/App.tsx", "src/Other.tsx"]
            .iter()
            .map(|relative| {
                let text = std::fs::read_to_string(fixture.root.join(relative)).unwrap();
                (fixture.path(relative), text)
            })
            .collect();
        project.update_many(
            held.iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        assert_eq!(
            fixture.reported(&project, "src/Row.tsx").len(),
            expected,
            "{test}"
        );
    }
}

/// Review B2: a specifier no package can have (`#Row`, `~Row`, `@Row`, `virtual:Row`) is a
/// bundler's alias or a plugin's module; a `RegExp` alias may map any specifier; a text names
/// the module right after `#`, `~`, `@` or `:`.
#[test]
fn an_alias_or_a_name_after_a_prefix_opens_the_world() {
    for (test, specifier) in [
        ("hash", "#Row"),
        ("tilde", "~/Row"),
        ("at", "@/components"),
        ("virtual", "virtual:rows"),
    ] {
        let other = format!(
            "import {{ Row }} from '{specifier}';\nexport const Other = () => <Row label={{x()}} />;\n"
        );
        assert_eq!(
            reports_with(test, &[("src/Other.tsx", &other)]),
            1,
            "{test}"
        );
    }
    // Explained by a declared string alias or path pattern: the rest of the specifier names
    // the file, here another.
    let other = "import { cn } from '@/lib/utils';\nexport const Other = () => cn();\n";
    for (test, name, config) in [
        (
            "vite-alias",
            "vite.config.ts",
            "export default { resolve: { alias: { '@': '/lib' } } };\n",
        ),
        (
            "vite-find",
            "vite.config.ts",
            "export default { resolve: { alias: [{ find: '@', replacement: '/lib' }] } };\n",
        ),
        (
            "paths",
            "tsconfig.json",
            "{\n  // the app's\n  \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"], }, },\n}\n",
        ),
    ] {
        assert_eq!(
            reports_with(test, &[(name, config), ("src/Other.tsx", other)]),
            0,
            "{test}"
        );
    }
    // Explained, but naming the module; an alias with a resolver of its own.
    let naming = "import { Row } from '@/Row';\nexport const Other = () => <Row label={x()} />;\n";
    let alias = "export default { resolve: { alias: { '@': '/src' } } };\n";
    assert_eq!(
        reports_with(
            "alias-naming",
            &[("vite.config.ts", alias), ("src/Other.tsx", naming)]
        ),
        1
    );
    let elsewhere = "export default { resolve: { alias: { '~': '/lib' } } };\n";
    assert_eq!(
        reports_with(
            "alias-other",
            &[("vite.config.ts", elsewhere), ("src/Other.tsx", other)]
        ),
        1
    );
    let resolver = "export default { resolve: { alias: [{ find: '@', replacement: '', customResolver: (id) => id }] } };\n";
    assert_eq!(
        reports_with(
            "custom-resolver",
            &[("vite.config.ts", resolver), ("src/Other.tsx", other)]
        ),
        1
    );
    let regex = "export default { resolve: { alias: [{ find: /^#(.*)$/, replacement: '/src/$1.tsx' }] } };\n";
    assert_eq!(reports_with("regex-alias", &[("vite.config.ts", regex)]), 1);
    let strings = "export default { resolve: { alias: [{ find: '@lib', replacement: '/lib' }], dedupe: ['solid-js'] } };\n";
    assert_eq!(
        reports_with("string-alias", &[("vite.config.ts", strings)]),
        0
    );
    for (test, text) in [
        (
            "after-colon",
            "export default { define: { x: 'virtual:Row' } };\n",
        ),
        ("after-hash", "export default { define: { x: '#Row' } };\n"),
        ("after-tilde", "export default { define: { x: '~Row' } };\n"),
        ("after-at", "export default { define: { x: '@Row' } };\n"),
    ] {
        assert_eq!(reports_with(test, &[("vite.config.ts", text)]), 1, "{test}");
    }
}

/// Review B3: a repository inside another repository or a workspace: code above the root (a
/// sibling package importing `../app/src/Row`) is never walked, so the world is open.
#[test]
fn a_repository_inside_another_opens_the_world() {
    // The fixture's root holds `.git`; the module's repository is `app/` (its own `.git`).
    let nested = [
        ("app/.git", "gitdir: ../.git/modules/app\n"),
        ("app/package.json", PRIVATE),
        ("app/src/Row.tsx", ROW),
        ("app/src/App.tsx", APP),
    ];
    let fixture = Fixture::new("nested-git", &nested);
    let project = fixture.project(&["app/src/Row.tsx", "app/src/App.tsx"]);
    assert_eq!(fixture.reported(&project, "app/src/Row.tsx").len(), 1);
    // A workspace root above (no `.git` there): each marker.
    for (test, marker, text) in [
        ("pnpm", "pnpm-workspace.yaml", "packages: ['*']\n"),
        (
            "workspaces",
            "package.json",
            r#"{ "private": true, "workspaces": ["app", "web"] }"#,
        ),
        ("lerna", "lerna.json", "{}"),
        ("nx", "nx.json", "{}"),
        ("turbo", "turbo.json", "{}"),
    ] {
        let base = std::env::temp_dir().join(format!(
            "solid-foreign-props-above-{test}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("app/.git")).unwrap();
        std::fs::create_dir_all(base.join("app/src")).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        std::fs::write(base.join(marker), text).unwrap();
        std::fs::write(base.join("app/package.json"), PRIVATE).unwrap();
        std::fs::write(base.join("app/src/Row.tsx"), ROW).unwrap();
        std::fs::write(base.join("app/src/App.tsx"), APP).unwrap();
        let held = |relative: &str| {
            let path = base.join(relative);
            (
                path.to_string_lossy().into_owned(),
                std::fs::read_to_string(&path).unwrap(),
            )
        };
        let files = [held("app/src/Row.tsx"), held("app/src/App.tsx")];
        let mut project = Project::with_checks(Relative, Checks::default());
        project.update_many(
            files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        let row = project.graph().file(&files[0].0).unwrap();
        let reported = project
            .diagnostics(row)
            .into_iter()
            .filter(|diagnostic| diagnostic.code == "solid/reactivity")
            .count();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(reported, 1, "{test}");
    }
}

/// Review B4: an import a build tool adds is never in the graph. A name read with no binding
/// like the component's export may be bound by one (an auto-import plugin); a plugin not
/// modelled as adding none may add any.
#[test]
fn an_import_a_tool_may_add_opens_the_world() {
    let unbound = "export const O = () => <Row label={n()} />;\n";
    assert_eq!(reports_with("unbound", &[("src/Other.tsx", unbound)]), 1);
    let value = "export const C = typeof Row === 'function' ? 1 : 0;\n";
    assert_eq!(
        reports_with("unbound-value", &[("src/Other.tsx", value)]),
        1
    );
    let auto = "import solid from 'vite-plugin-solid';
import AutoImport from 'unplugin-auto-import/vite';
export default { plugins: [solid(), AutoImport({ dirs: ['./src/components'], dts: false })] };
";
    assert_eq!(reports_with("auto-import", &[("vite.config.ts", auto)]), 1);
    for (test, config) in [
        (
            "local-plugin",
            "import solid from 'vite-plugin-solid';\nconst mine = () => ({ name: 'mine' });\nexport default { plugins: [solid(), mine()] };\n",
        ),
        (
            "babel-plugin",
            "import solid from 'vite-plugin-solid';\nexport default { plugins: [solid({ babel: { plugins: ['auto-import'] } })] };\n",
        ),
        (
            "spread",
            "import solid from 'vite-plugin-solid';\nconst more = [];\nexport default { plugins: [solid(), ...more] };\n",
        ),
        (
            "vitest-project",
            "import { defineConfig } from 'vitest/config';\nimport auto from 'unplugin-auto-import/vite';\nexport default defineConfig({ test: { projects: [{ plugins: [auto()] }] } });\n",
        ),
        (
            "webpack",
            "const webpack = require('webpack');\nmodule.exports = { plugins: [new webpack.ProvidePlugin({ R: ['./src/components', 'R'] })] };\n",
        ),
        (
            "inject",
            "export default { esbuild: { inject: ['./src/shim.ts'] } };\n",
        ),
        (
            "jest-mapper",
            "export default { moduleNameMapper: { '^ui$': '<rootDir>/src/R.tsx' } };\n",
        ),
    ] {
        let name = if test == "webpack" {
            "webpack.config.cjs"
        } else if test == "jest-mapper" {
            "jest.config.ts"
        } else {
            "vite.config.ts"
        };
        assert_eq!(reports_with(test, &[(name, config)]), 1, "{test}");
    }
    // A driver of a bundler not named as a config.
    let script = "import { build } from 'vite';\nimport auto from 'unplugin-auto-import/vite';\nexport const run = () => build({ plugins: [auto()] });\n";
    assert_eq!(reports_with("driver", &[("scripts/build.ts", script)]), 1);
    // Babel's configs.
    for (test, name, text) in [
        ("babelrc", ".babelrc", r#"{ "plugins": ["auto-import"] }"#),
        (
            "babel-json",
            "babel.config.json",
            r#"{ "env": { "test": { "plugins": ["x"] } } }"#,
        ),
        (
            "babel-field",
            "package.json",
            r#"{ "name": "app", "private": true, "babel": { "plugins": ["x"] } }"#,
        ),
        (
            "jest-field",
            "package.json",
            r#"{ "name": "app", "private": true, "jest": { "moduleNameMapper": {} } }"#,
        ),
    ] {
        assert_eq!(reports_with(test, &[(name, text)]), 1, "{test}");
    }
    // Modelled plugins, presets, an inert tool's plugins: the world stays closed.
    for (test, name, text) in [
        (
            "solid-react-tailwind",
            "vite.config.ts",
            "import { defineConfig } from 'vite';\nimport solid from '@solidjs/vite-plugin';\nimport react from '@vitejs/plugin-react';\nimport tailwindcss from '@tailwindcss/vite';\nexport default defineConfig({ plugins: [solid({ ssr: true, exclude: ['x.ts'] }), react(), tailwindcss()], resolve: { alias: { '@': '/lib' } } });\n",
        ),
        (
            "eslint",
            "eslint.config.js",
            "import solid from 'eslint-plugin-solid';\nexport default [{ plugins: { solid } }];\n",
        ),
    ] {
        assert_eq!(reports_with(test, &[(name, text)]), 0, "{test}");
    }
}

/// Review 2 C, and the owner's ruling (2026-12-10): Babel is detected, never modelled. Any
/// Babel config opens the world, whatever it holds: `.babelrc*` (`.js`, `.cjs`, `.mjs`
/// included: their names are read before the code extensions), `babel.config.*`, a
/// `package.json` `babel` field, a `presets` array or a `babel` option in a bundler's config.
#[test]
fn any_babel_config_opens_the_world() {
    let resolver = "module.exports = { presets: ['babel-preset-solid'],
  plugins: [['module-resolver', { alias: { ui: './src/Row.tsx' } }]] };
";
    for (test, name, text) in [
        ("babelrc-js", ".babelrc.js", resolver),
        ("babelrc-cjs", ".babelrc.cjs", resolver),
        (
            "babelrc-mjs",
            ".babelrc.mjs",
            "export default { presets: ['babel-preset-solid'] };\n",
        ),
        ("babelrc-empty", ".babelrc", "{}"),
        ("babelrc-json-empty", ".babelrc.json", "{}"),
        (
            "babel-presets",
            ".babelrc",
            r#"{ "presets": ["babel-preset-solid", ["@babel/preset-env", {}]] }"#,
        ),
        ("babel-config-json", "babel.config.json", "{}"),
        (
            "babel-config-js",
            "babel.config.js",
            "module.exports = { presets: ['babel-preset-solid'] };\n",
        ),
        (
            "babel-config-nested",
            "packages/ui/.babelrc.js",
            "module.exports = {};\n",
        ),
        (
            "babel-field-empty",
            "package.json",
            r#"{ "name": "app", "private": true, "babel": {} }"#,
        ),
        (
            "plugin-babel-option",
            "vite.config.ts",
            "import solid from 'vite-plugin-solid';\nexport default { plugins: [solid({ babel: {} })] };\n",
        ),
        (
            "config-presets",
            "vite.config.ts",
            "export default { presets: ['babel-preset-solid'] };\n",
        ),
    ] {
        assert_eq!(reports_with(test, &[(name, text)]), 1, "{test}");
    }
    // A Babel config's name in a link opens it too.
    let fixture = Fixture::new(
        "babel-link",
        &[
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("config/babel.js", "module.exports = {};\n"),
        ],
    );
    std::os::unix::fs::symlink(
        fixture.root.join("config/babel.js"),
        fixture.root.join(".babelrc.js"),
    )
    .unwrap();
    let project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
}

/// The base `Row`, `App`, and `Other`, which renders `Row` imported as `ui` with a changing
/// label: a true report wherever `ui` may name `Row`.
const UI_OTHER: &str = "import { createSignal } from 'solid-js';
import { Row } from 'ui';
export const [n, setN] = createSignal(0);
export function Other() { return <Row label={n()} />; }
";

/// Review 2 B: a bundler's config read only by its name missed a config split into modules
/// (`mergeConfig` of a base), a symbolic link named as a config, and a script driving the
/// bundler. Each now has its aliases read and its text watched (a true report stands); the
/// controls, whose alias names another file, keep the world closed.
#[test]
fn every_config_a_bundler_reads_is_read() {
    let merged = "import { mergeConfig } from 'vite';
import solid from 'vite-plugin-solid';
import base from './vite.base.js';
export default mergeConfig(base, { plugins: [solid()] });
";
    let base = |target: &str| {
        format!(
            "import {{ defineConfig }} from 'vite';\nexport default defineConfig({{ resolve: {{ alias: {{ ui: '{target}' }} }} }});\n"
        )
    };
    let driver = |require: bool, target: &str| {
        let import = if require {
            "const { createServer } = require('vite');\nconst solid = require('vite-plugin-solid');"
        } else {
            "import { createServer } from 'vite';\nimport solid from 'vite-plugin-solid';"
        };
        let plugins = if require { "" } else { "plugins: [solid()], " };
        format!(
            "{import}\nawait createServer({{ configFile: false, {plugins}resolve: {{ alias: {{ ui: '{target}' }} }} }});\n"
        )
    };
    for (target, expected) in [("/src/Row.tsx", 1), ("/lib/other.ts", 0)] {
        let split = base(target);
        // The base held by the project, or only on disk.
        assert_eq!(
            reports_with(
                &format!("merge-{expected}"),
                &[
                    ("vite.config.js", merged),
                    ("vite.base.js", &split),
                    ("src/Other.tsx", UI_OTHER),
                ],
            ),
            expected,
            "merge {target}"
        );
        let mut all = vec![
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("vite.config.js", merged),
            ("vite.base.js", split.as_str()),
            ("src/Other.tsx", UI_OTHER),
        ];
        let fixture = Fixture::new(&format!("merge-disk-{expected}"), &all);
        let project = fixture.project(&["src/Row.tsx", "src/App.tsx", "src/Other.tsx"]);
        assert_eq!(
            fixture.reported(&project, "src/Row.tsx").len(),
            expected,
            "merge on disk {target}"
        );
        // A base two imports away, imported with TypeScript's `.js` for its `.ts`, neither
        // naming the bundler (read only as what a config imports).
        let middle = "export { default } from './config/base.js';\n";
        let plain = format!("export default {{ resolve: {{ alias: {{ ui: '{target}' }} }} }};\n");
        all.retain(|(path, _)| *path != "vite.base.js");
        all.push(("vite.base.js", middle));
        all.push(("config/base.ts", plain.as_str()));
        let fixture = Fixture::new(&format!("merge-deep-{expected}"), &all);
        let project = fixture.project(&["src/Row.tsx", "src/App.tsx", "src/Other.tsx"]);
        assert_eq!(
            fixture.reported(&project, "src/Row.tsx").len(),
            expected,
            "merge two away {target}"
        );
        // A script driving the bundler, held or on disk, by `import` or `require`.
        for require in [false, true] {
            let script = driver(require, target);
            assert_eq!(
                reports_with(
                    &format!("driver-{require}-{expected}"),
                    &[("scripts/dev.mjs", &script), ("src/Other.tsx", UI_OTHER)],
                ),
                expected,
                "driver held {require} {target}"
            );
            let fixture = Fixture::new(
                &format!("driver-disk-{require}-{expected}"),
                &[
                    ("src/Row.tsx", ROW),
                    ("src/App.tsx", APP),
                    ("scripts/dev.mjs", &script),
                    ("src/Other.tsx", UI_OTHER),
                ],
            );
            let project = fixture.project(&["src/Row.tsx", "src/App.tsx", "src/Other.tsx"]);
            assert_eq!(
                fixture.reported(&project, "src/Row.tsx").len(),
                expected,
                "driver on disk {require} {target}"
            );
        }
    }
    // A config's alias targets in JSON: no literal path, so the world is open whatever the
    // table names (review 3, default-deny).
    let table = "import { defineConfig } from 'vite';\nimport aliases from './aliases.json';\nexport default defineConfig({ resolve: { alias: { ui: aliases.ui } } });\n";
    for (target, expected) in [("/src/Row.tsx", 1), ("/lib/other.ts", 1)] {
        let json = format!(r#"{{ "ui": "{target}" }}"#);
        let fixture = Fixture::new(
            &format!("alias-json-{expected}"),
            &[
                ("src/Row.tsx", ROW),
                ("src/App.tsx", APP),
                ("vite.config.ts", table),
                ("aliases.json", &json),
                ("src/Other.tsx", UI_OTHER),
            ],
        );
        let project = fixture.project(&["src/Row.tsx", "src/App.tsx", "src/Other.tsx"]);
        assert_eq!(
            fixture.reported(&project, "src/Row.tsx").len(),
            expected,
            "alias json {target}"
        );
    }
    // A config (only on disk) importing what the walk cannot place: a package's preset too
    // (its config is not read: review 3, default-deny); the control, a bundler's package.
    for (test, specifier, expected) in [
        ("subpath", "#config/base", 1),
        ("missing", "./vite.base.js", 1),
        ("own-package", "app/vite.base.js", 1),
        ("package", "some-preset/vite", 1),
        ("bundler", "vite", 0),
    ] {
        let config = format!(
            "import {{ mergeConfig }} from 'vite';\nimport base from '{specifier}';\nexport default mergeConfig(base, {{}});\n"
        );
        let fixture = Fixture::new(
            test,
            &[
                ("src/Row.tsx", ROW),
                ("src/App.tsx", APP),
                ("vite.config.ts", &config),
            ],
        );
        let project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
        assert_eq!(
            fixture.reported(&project, "src/Row.tsx").len(),
            expected,
            "{test}"
        );
    }
    // A link named as a config (or a manifest): its target is not read as one.
    for (test, name) in [
        ("config-link", "vite.config.js"),
        ("tsconfig-link", "tsconfig.json"),
    ] {
        let fixture = Fixture::new(
            test,
            &[
                ("src/Row.tsx", ROW),
                ("src/App.tsx", APP),
                (
                    "config/shared.js",
                    "export default { resolve: { alias: { ui: '/src/Row.tsx' } } };\n",
                ),
                ("src/Other.tsx", UI_OTHER),
            ],
        );
        std::os::unix::fs::symlink(
            fixture.root.join("config/shared.js"),
            fixture.root.join(name),
        )
        .unwrap();
        let project = fixture.project(&["src/Row.tsx", "src/App.tsx", "src/Other.tsx"]);
        assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1, "{test}");
    }
    // The same file, no link, imported by nothing: a tool may be pointed at it where the walk
    // does not read (a CI command, an environment variable), so it opens the world (review 3,
    // default-deny).
    assert_eq!(
        reports_with(
            "config-unlinked",
            &[
                (
                    "config/shared.js",
                    "export default { resolve: { alias: { ui: '/src/Row.tsx' } } };\n",
                ),
                ("src/Other.tsx", UI_OTHER),
            ],
        ),
        1
    );
}

/// Review 2 A: a TypeScript config another extends holds `paths` too: each config of the
/// chain has its text watched and its `paths` keys read as aliases.
#[test]
fn a_typescript_config_s_extends_chain_is_read() {
    let tsconfig =
        r#"{ "extends": "./config/paths.json", "compilerOptions": { "allowJs": true } }"#;
    // Naming the module: a true report stands.
    assert_eq!(
        reports_with(
            "extends-names",
            &[
                ("tsconfig.json", tsconfig),
                (
                    "config/paths.json",
                    r#"{ "compilerOptions": { "paths": { "ui": ["../src/Row.tsx"] } } }"#,
                ),
                ("src/Other.tsx", UI_OTHER),
            ],
        ),
        1
    );
    // Two levels, an array, a name without `.json`.
    assert_eq!(
        reports_with(
            "extends-deep",
            &[
                ("tsconfig.json", r#"{ "extends": ["./config/base"] }"#),
                ("config/base.json", r#"{ "extends": "./paths.json" }"#),
                (
                    "config/paths.json",
                    r#"{ "compilerOptions": { "paths": { "ui": ["../src/Row.tsx"] } } }"#,
                ),
                ("src/Other.tsx", UI_OTHER),
            ],
        ),
        1
    );
    // A specifier only an extended `paths` key explains: the world stays closed.
    let other = "import { cn } from '~/lib/utils';\nexport const Other = () => cn();\n";
    let paths = r#"{ "compilerOptions": { "paths": { "~/*": ["../lib/*"] } } }"#;
    assert_eq!(
        reports_with(
            "extends-explains",
            &[
                ("tsconfig.json", tsconfig),
                ("config/paths.json", paths),
                ("src/Other.tsx", other),
            ],
        ),
        0
    );
    assert_eq!(
        reports_with(
            "extends-unread",
            &[("config/paths.json", paths), ("src/Other.tsx", other)],
        ),
        1
    );
}

/// Relative imports; the bare specifiers `answers` names deferred (as a lazy resolver defers
/// them), worked out to the file it gives.
struct Deferring {
    answers: Vec<(String, String)>,
}

impl solid_project::Resolver for Deferring {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        if self.answers.iter().any(|(asked, _)| asked == specifier) {
            return solid_project::Resolution::Deferred;
        }
        RelativeResolver::default().resolve(importer, specifier, files)
    }

    fn resolve_now(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        match self.answers.iter().find(|(asked, _)| asked == specifier) {
            Some((_, answer)) => solid_project::Resolution::File(answer.clone()),
            None => RelativeResolver::default().resolve(importer, specifier, files),
        }
    }

    fn js_programs(&self, _: &str) -> solid_project::JsPrograms {
        solid_project::JsPrograms::Unchecked
    }
}

/// Review 2 A: a deferred bare import may name a project file (tsconfig `paths`, `baseUrl`,
/// a self-reference). The world is open while one is left; the host's next `take_demand`
/// works them out (loading nothing), and the answer is asked again with the edge in the graph.
#[test]
fn a_deferred_import_is_worked_out_before_answering() {
    let constant =
        "import { Row } from 'ui';\nexport function Other() { return <Row label=\"b\" />; }\n";
    let package = "import { Row } from './Row';
import { run } from 'tool';
run();
export const Other = () => <Row label=\"b\" />;
";
    for (test, other, answers, expected) in [
        (
            "deferred-changing",
            UI_OTHER,
            vec![("ui", "src/Row.tsx")],
            1,
        ),
        (
            "deferred-constant",
            constant,
            vec![("ui", "src/Row.tsx")],
            0,
        ),
        (
            "deferred-package",
            package,
            vec![("tool", "node_modules/tool/index.js")],
            0,
        ),
    ] {
        let fixture = Fixture::new(
            test,
            &[
                ("src/Row.tsx", ROW),
                ("src/App.tsx", APP),
                ("src/Other.tsx", other),
                (
                    "node_modules/tool/index.js",
                    "export const run = () => 0;\n",
                ),
            ],
        );
        let mut project = Project::with_checks(
            Deferring {
                answers: answers
                    .iter()
                    .map(|(asked, answer)| ((*asked).to_owned(), fixture.path(answer)))
                    .collect(),
            },
            Checks::default(),
        );
        let held: Vec<(String, String)> = ["src/Row.tsx", "src/App.tsx", "src/Other.tsx"]
            .iter()
            .map(|relative| {
                let text = std::fs::read_to_string(fixture.root.join(relative)).unwrap();
                (fixture.path(relative), text)
            })
            .collect();
        project.update_many(
            held.iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        // Left deferred: open, the report stands.
        assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1, "{test}");
        let demanded = project.take_demand();
        // Worked out, nothing loaded for the props fact.
        assert!(demanded.modules.is_empty(), "{test}: {demanded:?}");
        assert_eq!(
            fixture.reported(&project, "src/Row.tsx").len(),
            expected,
            "{test}"
        );
    }
}

/// `Row` hands its props to `props.pick` as `this`; `App` passes an arrow.
const PICKING_ROW: &str = "export function Row(props) {
  const label = props.label;
  return <div onClick={() => props.pick()}>{label}</div>;
}
";

/// The reports in `Row.tsx` (a method of the props: [`PICKING_ROW`]) with `files`.
fn picking_reports(test: &str, files: &[(&str, &str)]) -> usize {
    let app = "import { Row } from './Row';\nexport const App = () => <Row label=\"a\" pick={() => 0} />;\n";
    let mut all = vec![("src/Row.tsx", PICKING_ROW), ("src/App.tsx", app)];
    all.extend_from_slice(files);
    let fixture = Fixture::new(test, &all);
    let held: Vec<&str> = all
        .iter()
        .map(|(path, _)| *path)
        .filter(|path| !path.ends_with(".json"))
        .collect();
    let project = fixture.project(&held);
    fixture.reported(&project, "src/Row.tsx").len()
}

/// Review B5: a name the exporting module has only through `export *` is the other module's,
/// whatever local of that name the module declares without exporting it.
#[test]
fn a_name_only_through_export_star_is_not_known() {
    let implementation = "export function f() { this.label = 'changed'; }\n";
    let shadowing = "export * from './impl';\nconst f = () => 1;\nexport const unrelated = f;\n";
    let other = "import { Row } from './Row';\nimport { f } from './mod';\nexport const Other = () => <Row label=\"b\" pick={f} />;\n";
    let files = [
        ("src/impl.ts", implementation),
        ("src/mod.ts", shadowing),
        ("src/Other.tsx", other),
    ];
    assert_eq!(picking_reports("star-shadow", &files), 1);
    // Exported under the name, an arrow: free.
    let own = "export * from './impl';\nconst g = () => 1;\nexport { g as f };\n";
    let files = [
        ("src/impl.ts", implementation),
        ("src/mod.ts", own),
        ("src/Other.tsx", other),
    ];
    assert_eq!(picking_reports("star-own", &files), 0);
}

/// Review B6: a binding declared twice (`var`) holds the last declarator run, which no
/// single declarator proves.
#[test]
fn a_binding_declared_twice_is_not_free() {
    let importer = "import { Row } from './Row';
var f = function () { this.label = 'changed'; };
if (globalThis.never) { var f = () => 0; }
export const Other = () => <Row label=\"b\" pick={f} />;
";
    assert_eq!(
        picking_reports("var-importer", &[("src/Other.tsx", importer)]),
        1
    );
    // In the exporting module.
    let module = "export var f = () => 0;\nif (globalThis.never) { var f = function () { this.label = 'x'; }; }\n";
    let other = "import { Row } from './Row';\nimport { f } from './mod';\nexport const Other = () => <Row label=\"b\" pick={f} />;\n";
    assert_eq!(
        picking_reports(
            "var-module",
            &[("src/mod.ts", module), ("src/Other.tsx", other)]
        ),
        1
    );
}

/// Review B7: a mock whose implementation may be set later (`mockImplementation(function () {
/// this… })`, `mockReturnThis`, a helper handed the mock) is no free function.
#[test]
fn a_mock_whose_implementation_may_be_set_is_not_free() {
    for (test, uses) in [
        (
            "implementation",
            "f.mockImplementation(function () { this.label = 'changed'; });",
        ),
        (
            "once",
            "f.mockImplementationOnce(function () { this.label = 'changed'; });",
        ),
        ("return-this", "f.mockReturnThis();"),
        ("return-value", "f.mockReturnValue(1);"),
        ("helper", "setUp(f);"),
        (
            "mocked",
            "vi.mocked(f).mockImplementation(function () { this.label = 'x'; });",
        ),
    ] {
        let other = format!(
            "import {{ vi, expect }} from 'vitest';
import {{ Row }} from './Row';
const f = vi.fn();
{uses}
export const Other = () => <Row label=\"b\" pick={{f}} />;
"
        );
        assert_eq!(
            picking_reports(test, &[("src/Other.tsx", &other)]),
            1,
            "{test}"
        );
    }
    // Passed to another component, which may set it.
    let elsewhere = "import { vi } from 'vitest';
import { Row } from './Row';
import { Setter } from './Setter';
const f = vi.fn();
export const Other = () => <><Row label=\"b\" pick={f} /><Setter fn={f} /></>;
";
    let setter = "export const Setter = (props) => { props.fn.mockImplementation(function () { this.label = 'x'; }); return null; };\n";
    assert_eq!(
        picking_reports(
            "other-tag",
            &[("src/Other.tsx", elsewhere), ("src/Setter.tsx", setter)]
        ),
        1
    );
    // Asserted only: free.
    let asserted = "import { vi, expect } from 'vitest';
import { Row } from './Row';
const f = vi.fn();
export const Other = () => <Row label=\"b\" pick={f} />;
export const check = () => expect(f).toHaveBeenCalled();
";
    assert_eq!(
        picking_reports("asserted", &[("src/Other.tsx", asserted)]),
        0
    );
    // Returned by a local helper under a key read only by an assertion, or destructured to a
    // binding held the same way: free. Read otherwise, rest-destructured, or the helper
    // exported or handed on: not.
    for (test, uses, expected) in [
        (
            "helper-asserted",
            "const b = make(); expect(b.f).toHaveBeenCalled(); b.g;",
            0,
        ),
        (
            "helper-destructured",
            "const { f: h } = make(); expect(h).toHaveBeenCalled();",
            0,
        ),
        (
            "helper-other-key",
            "const { g } = make(); g.mockImplementation(function () { this.label = 'x'; });",
            0,
        ),
        (
            "helper-set",
            "const b = make(); b.f.mockImplementation(function () { this.label = 'x'; });",
            1,
        ),
        ("helper-escapes", "const b = make(); setUp(b);", 1),
        (
            "helper-rest",
            "const { ...all } = make(); all.f.mockReturnThis();",
            1,
        ),
        (
            "helper-destructured-set",
            "const { f: h } = make(); h.mockReturnThis();",
            1,
        ),
        ("helper-handed", "setUp(make);", 1),
        ("helper-discarded", "make().f.mockReturnThis();", 1),
    ] {
        let other = format!(
            "import {{ vi, expect }} from 'vitest';
import {{ Row }} from './Row';
function make() {{
  const f = vi.fn();
  const g = vi.fn();
  render(() => <Row label=\"b\" pick={{f}} />);
  return {{ f, g }};
}}
{uses}
"
        );
        assert_eq!(
            picking_reports(test, &[("src/Other.tsx", &other)]),
            expected,
            "{test}"
        );
    }
    let exported = "import { vi } from 'vitest';
import { Row } from './Row';
export const make = () => {
  const f = vi.fn();
  render(() => <Row label=\"b\" pick={f} />);
  return { f };
};
";
    assert_eq!(
        picking_reports("helper-exported", &[("src/Other.tsx", exported)]),
        1
    );
    // Review 2 D: the mock itself exported (a shared fixture): an importer the file never sees
    // may set its implementation. Every export form; the unexported twin is free.
    for (test, declaration, expected) in [
        ("export-const", "export const f = vi.fn();", 1),
        ("export-let", "export let f = vi.fn();", 1),
        ("export-var", "export var f = vi.fn();", 1),
        ("export-list", "const f = vi.fn();\nexport { f };", 1),
        (
            "export-renamed",
            "const f = vi.fn();\nexport { f as g };",
            1,
        ),
        ("export-default", "const f = vi.fn();\nexport default f;", 1),
        ("not-exported", "const f = vi.fn();", 0),
    ] {
        let fixture = format!(
            "import {{ vi }} from 'vitest';
import {{ Row }} from './Row';
{declaration}
export function Other() {{ return <Row label=\"b\" pick={{f}} />; }}
"
        );
        assert_eq!(
            picking_reports(test, &[("src/fixtures.tsx", &fixture)]),
            expected,
            "{test}"
        );
    }
}

/// Review B8: a generator's call gives an iterator (destructured, its first yield), an async
/// function's a promise: what they `return` is not what the binding holds.
#[test]
fn a_generator_or_async_function_returns_nothing_proven() {
    for (test, make) in [
        (
            "generator",
            "export function* make() {\n  yield function () { this.label = 'changed'; };\n  return [() => 0];\n}\n",
        ),
        (
            "async",
            "export async function make() {\n  return [() => 0];\n}\n",
        ),
    ] {
        let other = "import { Row } from './Row';\nimport { make } from './make';\nconst [f] = make();\nexport const Other = () => <Row label=\"b\" pick={f} />;\n";
        assert_eq!(
            picking_reports(test, &[("src/make.ts", make), ("src/Other.tsx", other)]),
            1,
            "{test}"
        );
    }
    let plain = "export function make() {\n  return [() => 0];\n}\n";
    let other = "import { Row } from './Row';\nimport { make } from './make';\nconst [f] = make();\nexport const Other = () => <Row label=\"b\" pick={f} />;\n";
    assert_eq!(
        picking_reports("plain", &[("src/make.ts", plain), ("src/Other.tsx", other)]),
        0
    );
}

/// Review N2: an exported component nothing renders (no site in its module, no importer's
/// tag) reports, as before the fact: nothing says how it is rendered.
#[test]
fn a_component_nothing_renders_reports() {
    let fixture = Fixture::new("unrendered", &[("src/Row.tsx", ROW)]);
    let project = fixture.project(&["src/Row.tsx"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
    // Imported, never rendered.
    let unused = "import { Row } from './Row';\nexport const keep = 1;\n";
    let fixture = Fixture::new(
        "imported-unrendered",
        &[("src/Row.tsx", ROW), ("src/App.tsx", unused)],
    );
    let project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
    // Rendered in its own module only: the site is there.
    let own = format!("{ROW}export const Own = () => <Row label=\"a\" />;\n");
    let fixture = Fixture::new("rendered-here", &[("src/Row.tsx", &own)]);
    let project = fixture.project(&["src/Row.tsx"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 0);
}

/// Review N3: an HMR callback is handed a module (another's, or this one's next version) that
/// may render the component where the graph cannot see.
#[test]
fn an_hmr_accept_opens_the_world() {
    for (test, main) in [
        (
            "deps",
            "import { render } from '@solidjs/web';\nif (import.meta.hot) import.meta.hot.accept('./Row', (m) => render(() => <m.Row label={x()} />, document.body));\n",
        ),
        ("self-callback", "import.meta.hot?.accept((m) => m);\n"),
        (
            "exports",
            "import.meta.hot.acceptExports(['Row'], (m) => m);\n",
        ),
        (
            "alias",
            "const hot = import.meta.hot;\nhot?.accept('./Row', (m) => m);\n",
        ),
    ] {
        assert_eq!(reports_with(test, &[("src/main.tsx", main)]), 1, "{test}");
    }
    let inert =
        "if (import.meta.hot) { import.meta.hot.dispose(() => {}); import.meta.hot.accept(); }\n";
    assert_eq!(reports_with("inert", &[("src/main.tsx", inert)]), 0);
}

/// Review F1 (the host's half): a config the project holds, edited (not saved), is read again
/// from the project's text.
#[test]
fn an_edit_of_a_held_config_moves_the_answer() {
    let fixture = Fixture::new(
        "held-config",
        &[
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("vite.config.ts", "export default {};\n"),
        ],
    );
    let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx", "vite.config.ts"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 0);
    project.update(
        &fixture.path("vite.config.ts"),
        "import auto from 'unplugin-auto-import/vite';\nexport default { plugins: [auto()] };\n",
    );
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
    project.update(&fixture.path("vite.config.ts"), "export default {};\n");
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 0);
}

/// Review N1: the closed-world check reads each watched text once per version, not once per
/// question. `n` components, each rendered constant by one importer, and `n` watched pages: a
/// change on disk (one page edited) settles every answer again in work linear in `n` (the
/// counted work at `4n` at most 4.5 times `n`'s; a per-question read of every page is `n²`).
#[test]
fn settling_every_answer_is_linear_in_questions_and_texts() {
    let work = |n: usize| {
        let mut files: Vec<(String, String)> = Vec::new();
        let mut app = String::new();
        let mut tags = String::new();
        for i in 0..n {
            files.push((
                format!("src/R{i}.tsx"),
                format!(
                    "export function R{i}(props) {{\n  const label = props.label;\n  return <div>{{label}}</div>;\n}}\n"
                ),
            ));
            app.push_str(&format!("import {{ R{i} }} from './R{i}';\n"));
            tags.push_str(&format!("<R{i} label=\"a\" />"));
            files.push((
                format!("pages/p{i}.html"),
                format!(
                    "<script type=\"module\" src=\"/assets/page{i}.js\"></script>\n<a href=\"/docs/guide{i}/intro.html\">{}</a>\n",
                    "lorem ipsum ".repeat(20)
                ),
            ));
        }
        app.push_str(&format!("export const App = () => <>{tags}</>;\n"));
        files.push(("src/App.tsx".to_owned(), app));
        let borrowed: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let fixture = Fixture::new(&format!("linear-{n}"), &borrowed);
        let held: Vec<&str> = files
            .iter()
            .map(|(path, _)| path.as_str())
            .filter(|path| path.ends_with(".tsx"))
            .collect();
        let mut project = fixture.project(&held);
        // Every component silent: each asked, each answered.
        assert_eq!(fixture.reported(&project, "src/R0.tsx").len(), 0);
        fixture.write(
            "pages/p0.html",
            "<script type=\"module\">console.log(1);</script>\n",
        );
        let page = fixture.path("pages/p0.html");
        let (units, _) = solid_kernel::work::counted(|| project.disk_changed(&[page.as_str()]));
        assert_eq!(
            fixture
                .reported(&project, &format!("src/R{}.tsx", n - 1))
                .len(),
            0
        );
        units
    };
    let (small, large) = (work(16), work(64));
    assert!(
        large * 2 <= small * 9,
        "work at 16: {small}, at 64: {large} (more than 4.5 times)"
    );
}

/// A probe: its name, the files over the base fixture, the reports expected.
type Case<'a> = (&'a str, Vec<(&'a str, &'a str)>, usize);

/// Files over the base fixture.
type Files<'a> = &'a [(&'a str, &'a str)];

/// Review 3: the closed world is default-deny. Each probe maps `ui` to `src/Row.tsx` (or may)
/// where the walk does not read: a config a tool names or that imports no bundler, an alias
/// value not written as a literal path, Babel reached through another config, a modelled
/// plugin reading a file the walk does not. Each keeps the true report; each control closes.
#[test]
fn review_3_closed_world_holes_keep_the_report() {
    let babel = "module.exports = { presets: ['solid'], plugins: [['module-resolver', { alias: { ui: './src/Row.tsx' } }]] };\n";
    let vite = |alias: &str| {
        format!(
            "import {{ defineConfig, loadEnv }} from 'vite';\nimport solid from 'vite-plugin-solid';\nexport default defineConfig(({{ mode }}) => {{\n  const env = loadEnv(mode, process.cwd(), '');\n  return {{ plugins: [solid()], resolve: {{ alias: {{ ui: {alias} }} }} }};\n}});\n"
        )
    };
    let r_env = vite("`/src/${env.UI_COMPONENT}.tsx`");
    let r_env2 = vite("process.env.UI_ENTRY");
    // `loadEnv` reads `.env` files: data from outside the config's text (review 4's value-based
    // reading), whatever the alias.
    let env_literal = vite("'/lib/other.ts'");
    let plain = |alias: &str| {
        format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from 'vite-plugin-solid';\nexport default defineConfig(({{ mode }}) => {{\n  return {{ plugins: [solid()], resolve: {{ alias: {{ ui: {alias} }} }} }};\n}});\n"
        )
    };
    let literal = plain("'/lib/other.ts'");
    let resolved = plain("fileURLToPath(new URL('./lib/other.ts', import.meta.url))").replace(
        "import solid",
        "import { fileURLToPath } from 'node:url';\nimport solid",
    );
    let cfgflag = |config: &str| {
        format!(
            r#"{{ "name": "app", "private": true, "type": "module", "scripts": {{ "dev": "vite --config {config}" }} }}"#
        )
    };
    let r_cfgflag = cfgflag("vite.lib.js");
    let cfgflag_read = cfgflag("vite.lib.config.js");
    let tsconfig_paths = |argument: &str| {
        format!(
            "import {{ defineConfig }} from 'vite';\nimport solid from 'vite-plugin-solid';\nimport tsconfigPaths from 'vite-tsconfig-paths';\nexport default defineConfig({{ plugins: [solid(), tsconfigPaths({argument})] }});\n"
        )
    };
    let t_proj = tsconfig_paths("{ projects: ['./config/app.json'] }");
    let t_plain = tsconfig_paths("");
    let t_root = tsconfig_paths("{ root: './config' }");
    let method = "import { defineConfig } from 'vite';\nexport default defineConfig({ resolve: { get alias() { return { ui: process.env.UI }; } } });\n";
    let assigned = "import { defineConfig } from 'vite';\nconst config = defineConfig({ resolve: {} });\nconfig.resolve.alias = { ui: process.env.UI };\nexport default config;\n";
    let spread = "import { defineConfig } from 'vite';\nconst extra = globalThis.extra;\nexport default defineConfig({ ...extra });\n";
    let vprojects = |projects: &str| {
        format!(
            "import {{ defineConfig }} from 'vitest/config';\nexport default defineConfig({{ test: {{ projects: [{projects}] }} }});\n"
        )
    };
    let c_vprojects = vprojects("'./test/dom.vitest.js'");
    let inline_projects = vprojects("{ test: { name: 'dom', environment: 'jsdom' } }");
    let alias_object = "export default { resolve: { alias: { ui: '/src/Row.tsx' } } };\n";
    let other_alias = "export default { resolve: { alias: { ui: '/lib/other.ts' } } };\n";
    let cases: Vec<Case<'_>> = vec![
        // BLOCKER 1: configs a tool names, or that import no bundler.
        (
            "r_sb",
            vec![(
                ".storybook/main.js",
                "import path from 'node:path';\nexport default {\n  framework: { name: 'storybook-solidjs-vite' },\n  async viteFinal(config) {\n    config.resolve.alias = { ...config.resolve.alias, ui: path.resolve(import.meta.dirname, '../src/Row.tsx') };\n    return config;\n  },\n};\n",
            )],
            1,
        ),
        (
            "r_ws",
            vec![(
                "vitest.workspace.js",
                "export default [{ extends: './vite.config.js', test: { name: 'dom' }, resolve: { alias: { ui: '/src/Row.tsx' } } }];\n",
            )],
            1,
        ),
        (
            "r_cfgflag",
            vec![("package.json", &r_cfgflag), ("vite.lib.js", alias_object)],
            1,
        ),
        (
            "r_cfgflag_read",
            vec![
                ("package.json", &cfgflag_read),
                ("vite.lib.config.js", other_alias),
            ],
            0,
        ),
        (
            "c_vprojects",
            vec![
                ("vitest.config.js", &c_vprojects),
                ("test/dom.vitest.js", alias_object),
            ],
            1,
        ),
        (
            "c_vprojects_inline",
            vec![("vitest.config.js", &inline_projects)],
            0,
        ),
        (
            "c_creq",
            vec![
                (
                    "vite.config.js",
                    "import { createRequire } from 'node:module';\nimport { mergeConfig } from 'vite';\nconst req = createRequire(import.meta.url);\nconst base = req('./vite.base.cjs');\nexport default mergeConfig(base, {});\n",
                ),
                (
                    "vite.base.cjs",
                    "module.exports = { resolve: { alias: { ui: '/src/Row.tsx' } } };\n",
                ),
            ],
            1,
        ),
        (
            "c_dyn2",
            vec![
                (
                    "vite.config.js",
                    "import { mergeConfig } from 'vite';\nconst { default: base } = await import(new URL('./vite.base.js', import.meta.url).href);\nexport default mergeConfig(base, {});\n",
                ),
                ("vite.base.js", alias_object),
            ],
            1,
        ),
        // BLOCKER 2: alias values not written as literal paths.
        (
            "r_env",
            vec![("vite.config.js", &r_env), (".env", "UI_COMPONENT=Row\n")],
            1,
        ),
        ("r_env2", vec![("vite.config.js", &r_env2)], 1),
        ("env_literal", vec![("vite.config.js", &env_literal)], 1),
        ("literal", vec![("vite.config.js", &literal)], 0),
        ("resolved", vec![("vite.config.js", &resolved)], 0),
        (
            "c_json",
            vec![
                (
                    "vite.config.js",
                    "import { defineConfig } from 'vite';\nimport { readFileSync } from 'node:fs';\nconst table = JSON.parse(readFileSync('./aliases.json', 'utf8'));\nexport default defineConfig({ resolve: { alias: { ui: table.ui } } });\n",
                ),
                ("aliases.json", r#"{ "ui": "/src/Row.tsx" }"#),
            ],
            1,
        ),
        // BLOCKER 3: Babel through another config.
        (
            "r_bcf",
            vec![
                (
                    "webpack.config.js",
                    "const path = require('path');\nmodule.exports = { module: { rules: [{ test: /\\.jsx$/, loader: 'babel-loader', options: { configFile: path.resolve(__dirname, 'tools/babel.js') } }] } };\n",
                ),
                ("tools/babel.js", babel),
            ],
            1,
        ),
        (
            "r_jest",
            vec![
                (
                    "jest.config.js",
                    "module.exports = { transform: { '\\\\.[jt]sx?$': ['babel-jest', { configFile: './tools/babel.js' }] } };\n",
                ),
                ("tools/babel.js", babel),
            ],
            1,
        ),
        (
            "r_pkgjest2",
            vec![
                (
                    "package.json",
                    r#"{ "name": "app", "private": true, "jest": { "transform": { "\\.[jt]sx?$": ["babel-jest", { "configFile": "./tools/babel.js" }] } } }"#,
                ),
                ("tools/babel.js", babel),
            ],
            1,
        ),
        // BLOCKER 4: a modelled plugin reading a file the walk does not.
        (
            "t_proj",
            vec![
                ("vite.config.js", &t_proj),
                (
                    "config/app.json",
                    r#"{ "compilerOptions": { "allowJs": true, "baseUrl": "..", "paths": { "ui": ["src/Row.tsx"] } }, "include": ["../src"] }"#,
                ),
            ],
            1,
        ),
        ("t_plain", vec![("vite.config.js", &t_plain)], 0),
        // Each check alone: the file the config hands on is imported by a script too (no
        // root), so only the config's own construct opens the world.
        (
            "t_root",
            vec![
                ("vite.config.js", &t_root),
                (
                    "config/tsconfig.json",
                    r#"{ "compilerOptions": { "baseUrl": "..", "paths": { "ui": ["src/Row.tsx"] } } }"#,
                ),
            ],
            1,
        ),
        ("method", vec![("vite.config.js", method)], 1),
        (
            "vite_root",
            vec![(
                "vite.config.js",
                "import { defineConfig } from 'vite';\nexport default defineConfig({ root: process.env.SITE });\n",
            )],
            1,
        ),
        (
            "cfgflag_imported",
            vec![
                ("package.json", &r_cfgflag),
                ("vite.lib.js", alias_object),
                ("scripts/run.mjs", "import '../vite.lib.js';\n"),
            ],
            1,
        ),
        (
            "creq_imported",
            vec![
                (
                    "vite.config.js",
                    "import { createRequire } from 'node:module';\nimport { mergeConfig } from 'vite';\nconst req = createRequire(import.meta.url);\nexport default mergeConfig(req('./vite.base.js'), {});\n",
                ),
                ("vite.base.js", alias_object),
                ("scripts/run.mjs", "import '../vite.base.js';\n"),
            ],
            1,
        ),
        (
            "dyn_imported",
            vec![
                (
                    "vite.config.js",
                    "import { mergeConfig } from 'vite';\nconst name = './vite.base.js';\nconst { default: base } = await import(name);\nexport default mergeConfig(base, {});\n",
                ),
                ("vite.base.js", alias_object),
                ("scripts/run.mjs", "import '../vite.base.js';\n"),
            ],
            1,
        ),
        (
            "json_whole",
            vec![
                (
                    "vite.config.js",
                    "import { defineConfig } from 'vite';\nimport { readFileSync } from 'node:fs';\nexport default defineConfig(JSON.parse(readFileSync('./vite.json', 'utf8')));\n",
                ),
                (
                    "vite.json",
                    r#"{ "resolve": { "alias": { "ui": "/src/Row.tsx" } } }"#,
                ),
            ],
            1,
        ),
        ("assigned", vec![("vite.config.js", assigned)], 1),
        (
            "assign_into",
            vec![(
                "vite.config.js",
                "import { defineConfig } from 'vite';\nconst config = defineConfig({ resolve: { alias: {} } });\nObject.assign(config.resolve.alias, { ui: process.env.UI });\nexport default config;\n",
            )],
            1,
        ),
        ("spread", vec![("vite.config.js", spread)], 1),
    ];
    let mut wrong = Vec::new();
    for (test, files, expected) in cases {
        let mut files = files;
        files.push(("src/Other.tsx", UI_OTHER));
        let found = reports_with(test, &files);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Default-deny: a code file nothing imports is a test, a story, a page's script, a config the
/// walk reads, or a script no tool reads as its config; any other opens the world (an
/// unreached module exporting a default, a CommonJS module, a loader's hooks).
#[test]
fn a_root_no_tool_is_known_to_read_opens_the_world() {
    let cases: [(&str, Files<'_>, usize); 12] = [
        (
            "default-root",
            &[("lib/tool.js", "export default { a: 1 };\n")],
            1,
        ),
        (
            "cjs-root",
            &[("lib/tool.cjs", "module.exports = { a: 1 };\n")],
            1,
        ),
        (
            "hooks-root",
            &[(
                "lib/hooks.mjs",
                "export async function resolve(s, c, next) { return next(s, c); }\n",
            )],
            1,
        ),
        (
            "register-root",
            &[(
                "lib/run.mjs",
                "import { register } from 'node:module';\nregister('./hooks.mjs', import.meta.url);\n",
            )],
            1,
        ),
        (
            "bun-root",
            &[("lib/preload.ts", "Bun.plugin({ name: 'x', setup() {} });\n")],
            1,
        ),
        (
            "babel-root",
            &[("lib/run.mjs", "import '@babel/register';\n")],
            1,
        ),
        (
            "gulpfile",
            &[("gulpfile.js", "export function build() {}\n")],
            1,
        ),
        // A cycle nothing else imports: each file is a root.
        (
            "cycle",
            &[
                ("lib/a.js", "import './b.js';\nexport default {};\n"),
                ("lib/b.js", "import './a.js';\nexport const b = 1;\n"),
            ],
            1,
        ),
        // Recognised: a script, a test, a story, a declaration file.
        (
            "script",
            &[(
                "scripts/run.mjs",
                "import { readFileSync } from 'node:fs';\nexport function run() { return readFileSync('x'); }\n",
            )],
            0,
        ),
        ("test", &[("src/Row.test.tsx", "export default {};\n")], 0),
        (
            "story",
            &[("src/Row.stories.tsx", "export default { title: 'Row' };\n")],
            0,
        ),
        (
            "declaration",
            &[("src/env.d.ts", "export default interface X {}\n")],
            0,
        ),
    ];
    let mut wrong = Vec::new();
    for (test, files, expected) in cases {
        let found = reports_with(test, files);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // A page's script: an entry, whatever it exports.
    let page = "<!doctype html><script type=\"module\" src=\"/src/main.tsx\"></script>\n";
    let main = "import { App } from './App';\nexport default App;\n";
    assert_eq!(
        reports_with("page", &[("index.html", page), ("src/main.tsx", main)]),
        0
    );
    assert_eq!(reports_with("no-page", &[("src/main.tsx", main)]), 1);
}

/// Review 3 (LSP cost): a change on disk at a file the walk never read (an unrelated JSON
/// file) moves no answer, so none is settled again; one it read (a page) settles them all.
#[test]
fn a_change_the_walk_never_read_settles_nothing_again() {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut app = String::new();
    let mut tags = String::new();
    for i in 0..16 {
        files.push((
            format!("src/R{i}.tsx"),
            format!(
                "export function R{i}(props) {{\n  const label = props.label;\n  return <div>{{label}}</div>;\n}}\n"
            ),
        ));
        app.push_str(&format!("import {{ R{i} }} from './R{i}';\n"));
        tags.push_str(&format!("<R{i} label=\"a\" />"));
    }
    app.push_str(&format!("export const App = () => <>{tags}</>;\n"));
    files.push(("src/App.tsx".to_owned(), app));
    files.push((
        "index.html".to_owned(),
        "<script type=\"module\" src=\"/src/App.tsx\"></script>\n".to_owned(),
    ));
    files.push(("site/sizes.json".to_owned(), r#"{ "a": 1 }"#.to_owned()));
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let fixture = Fixture::new("unread-change", &borrowed);
    let held: Vec<&str> = files
        .iter()
        .map(|(path, _)| path.as_str())
        .filter(|path| path.ends_with(".tsx"))
        .collect();
    let mut project = fixture.project(&held);
    assert_eq!(fixture.reported(&project, "src/R0.tsx").len(), 0);
    fixture.write("site/sizes.json", r#"{ "a": 2 }"#);
    let json = fixture.path("site/sizes.json");
    let (unread, _) = solid_kernel::work::counted(|| project.disk_changed(&[json.as_str()]));
    assert_eq!(fixture.reported(&project, "src/R15.tsx").len(), 0);
    fixture.write(
        "index.html",
        "<script type=\"module\" src=\"/src/App.tsx?v=2\"></script>\n",
    );
    let page = fixture.path("index.html");
    let (read, _) = solid_kernel::work::counted(|| project.disk_changed(&[page.as_str()]));
    assert_eq!(fixture.reported(&project, "src/R15.tsx").len(), 0);
    assert!(
        unread * 10 < read,
        "an unrelated JSON edit: {unread} units, a page edit: {read}"
    );
}

/// Review 4: the closed world read configs by their text, so a config that builds a path, takes
/// data from outside its text or calls a local function named like a plugin passed; an
/// uppercase `<SCRIPT>`, a comment inside `import (…)` and an explicitly selected config of an
/// inert tool's name were never read. Each missed caller (a changing site through `ui`, or an
/// inline module) keeps `Row`'s report; the controls show which part of each check decides.
#[test]
fn review_4_value_based_configs_and_pages_keep_the_report() {
    let vite = |head: &str, body: &str| {
        format!(
            "import solid from 'vite-plugin-solid';\n{head}\nexport default {{ plugins: [solid()], {body} }};\n"
        )
    };
    let url = "import { fileURLToPath } from 'node:url';";
    let path = "import path from 'node:path';";
    let alias = |value: &str| vite(url, &format!("resolve: {{ alias: {{ ui: {value} }} }}"));
    let concatenated = alias("fileURLToPath(new URL('./src/' + 'R' + 'ow.tsx', import.meta.url))");
    let contiguous = alias("fileURLToPath(new URL('./src/Row.tsx', import.meta.url))");
    let percent = alias("fileURLToPath(new URL('./src/%52ow.tsx', import.meta.url))");
    let escaped = alias("'/src/R\\u006fw.tsx'");
    let template = alias("`/src/${'R'}ow.tsx`");
    let joined = vite(
        path,
        "resolve: { alias: { ui: path.join(__dirname, 'src', 'R' + 'ow.tsx') } }",
    );
    let built_other = alias("fileURLToPath(new URL('./lib/' + 'oth' + 'er.ts', import.meta.url))");
    // `URL` imported from `node:url` is the global (synkopa's `site/redesign-react` config).
    let imported_url = |path: &str| {
        vite(
            "import { fileURLToPath, URL } from 'node:url';",
            &format!(
                "resolve: {{ alias: {{ ui: fileURLToPath(new URL({path}, import.meta.url)) }} }}"
            ),
        )
    };
    let imported_other = imported_url("'./lib/other.ts'");
    let imported_row = imported_url("'./src/' + 'R' + 'ow.tsx'");
    let unknown = alias("fileURLToPath(new URL('./src/' + globalThis.name, import.meta.url))");
    // Data from outside the text: any `JSON` but `stringify`, any `fs` read, any call not
    // resolved to a modelled function.
    let options = r#"{ "alias": { "ui": "./src/Row.tsx" } }"#;
    let parse = |head: &str, call: &str| {
        vite(
            &format!(
                "import {{ readFileSync }} from 'node:fs';\n{head}\nconst options = {call}(readFileSync(new URL('./build-options.json', import.meta.url), 'utf8'));"
            ),
            "resolve: options",
        )
    };
    let destructured = parse("const { parse } = JSON;", "parse");
    let direct = parse("", "JSON.parse");
    let applied = vite(
        "import { readFileSync } from 'node:fs';",
        "resolve: Reflect.apply(JSON.parse, null, [readFileSync('./build-options.json', 'utf8')])",
    );
    let computed = parse("", "JSON['parse']");
    let certificate = vite(
        "import { readFileSync } from 'node:fs';",
        "server: { https: { key: readFileSync('./key.pem') } }",
    );
    let stringified = vite("", "define: { __VERSION__: JSON.stringify('1') }");
    let assembled = vite(
        "",
        "resolve: Object.fromEntries([['alias', { ui: '/lib/other.ts' }]])",
    );
    let method = vite(
        "",
        "resolve: { alias: { ui: '/lib/other.ts'.replace('other', 'x') } }",
    );
    let environment = vite("", "resolve: { mainFiles: [process.env.MAIN] }");
    let environment_test = vite(
        "",
        "build: { minify: !!process.env.CI, sourcemap: process.env.CI ? true : false }",
    );
    // A local function named like a modelled plugin's import: no plugin.
    let shadowed = |name: &str| {
        format!(
            "import compile from 'vite-plugin-solid';\nimport solid from 'vite-plugin-solid';\nexport default function configure() {{\n  function {name}() {{\n    return {{ name: 'local-paths', resolveId(id) {{ if (id === 'ui') return process.env.UI_TARGET ? '' : ''; }} }};\n  }}\n  return {{ plugins: [compile(), {name}()] }};\n}}\n"
        )
    };
    let shadowing = shadowed("solid");
    let renamed = shadowed("resolverPlugin");
    let modelled = "import compile from 'vite-plugin-solid';\nimport solid from 'vite-plugin-solid';\nexport default function configure() {\n  return { plugins: [compile(), solid()] };\n}\n";
    // An explicitly selected config of an inert tool's name.
    let selected = |config: &str, program: &str| {
        format!(
            r#"{{ "name": "app", "private": true, "type": "module", "scripts": {{ "build": "{program} --config {config}" }} }}"#
        )
    };
    let release = "import solid from 'vite-plugin-solid';\nimport resolve from './build-options.json';\nexport default { plugins: [solid()], resolve };\n";
    let release_vite = selected("release.config.mjs", "vite");
    let production_vite = selected("production.config.mjs", "vite");
    let release_eslint = selected("release.config.mjs", "eslint");
    let other_options = r#"{ "alias": { "ui": "./lib/other.ts" } }"#;
    // Pages: an uppercase tag, an inline module.
    let inline = |tag: &str| {
        format!(
            "<div id=\"app\"></div>\n<{tag} type=\"module\">\n  import {{ createSignal, createComponent }} from 'solid-js';\n  import {{ render }} from '@solidjs/web';\n  import {{ Row }} from './src/Row.tsx';\n  const [n, setN] = createSignal(0);\n  render(() => createComponent(Row, {{ get label() {{ return n(); }} }}), document.body);\n</{tag}>\n"
        )
    };
    let upper = inline("SCRIPT");
    let lower = inline("script");
    // A comment between `import` and `(`.
    let loader = |call: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport async function main() {{\n  const kind = 'Row';\n  const {{ Row: View }} = await {call}(`./${{kind}}.tsx`);\n  const [n] = createSignal(0);\n  return <View label={{n()}} />;\n}}\n"
        )
    };
    let commented = loader("import /* selected widget */ ");
    let plain = loader("import");
    // One check each: an unknown global, a value of `fs`, a string built from a parameter, a
    // compound assignment, a flag after an inert tool's name in a command.
    let global = vite("", "resolve: hiddenResolve");
    let fs_value = vite("import * as fs from 'node:fs';", "resolve: fs.hidden");
    let built_unknown = "import solid from 'vite-plugin-solid';\nexport default ({ mode }) => ({ plugins: [solid()], resolve: { mainFiles: [mode + 'ow'] } });\n";
    let compound = vite(
        "let main = 'R';\nmain += 'ow';",
        "resolve: { mainFiles: [main] }",
    );
    let inert_word = r#"{ "name": "app", "private": true, "type": "module", "scripts": { "build": "vite --config cfg --mode lint-staged" } }"#;
    let joined_method = vite(
        "const parts = ['R', 'ow'];",
        "resolve: { mainFiles: [parts.join('')] } ",
    );
    let cases: Vec<Case<'_>> = vec![
        ("global", vec![("vite.config.js", &global)], 1),
        ("fs-value", vec![("vite.config.js", &fs_value)], 1),
        ("built-unknown", vec![("vite.config.js", built_unknown)], 1),
        ("compound", vec![("vite.config.js", &compound)], 1),
        // A directory handed as the config (configs the walk does not read): the tool after
        // an inert tool's name in the command is still the program's.
        (
            "inert-word",
            vec![("package.json", inert_word), ("cfg/notes.txt", "x")],
            1,
        ),
        ("joined-method", vec![("vite.config.js", &joined_method)], 1),
        ("concatenated", vec![("vite.config.js", &concatenated)], 1),
        ("contiguous", vec![("vite.config.js", &contiguous)], 1),
        ("percent", vec![("vite.config.js", &percent)], 1),
        ("escaped", vec![("vite.config.js", &escaped)], 1),
        ("template", vec![("vite.config.js", &template)], 1),
        ("joined", vec![("vite.config.js", &joined)], 1),
        ("built-other", vec![("vite.config.js", &built_other)], 0),
        (
            "imported-url-other",
            vec![("vite.config.js", &imported_other)],
            0,
        ),
        (
            "imported-url-row",
            vec![("vite.config.js", &imported_row)],
            1,
        ),
        ("unknown-part", vec![("vite.config.js", &unknown)], 1),
        (
            "destructured",
            vec![
                ("vite.config.js", &destructured),
                ("build-options.json", options),
            ],
            1,
        ),
        (
            "direct",
            vec![("vite.config.js", &direct), ("build-options.json", options)],
            1,
        ),
        (
            "applied",
            vec![
                ("vite.config.js", &applied),
                ("build-options.json", options),
            ],
            1,
        ),
        (
            "computed-json",
            vec![
                ("vite.config.js", &computed),
                ("build-options.json", options),
            ],
            1,
        ),
        ("certificate", vec![("vite.config.js", &certificate)], 1),
        ("stringified", vec![("vite.config.js", &stringified)], 0),
        ("assembled", vec![("vite.config.js", &assembled)], 1),
        ("method", vec![("vite.config.js", &method)], 1),
        ("environment", vec![("vite.config.js", &environment)], 1),
        (
            "environment-test",
            vec![("vite.config.js", &environment_test)],
            0,
        ),
        ("shadowing", vec![("vite.config.js", &shadowing)], 1),
        ("renamed", vec![("vite.config.js", &renamed)], 1),
        ("modelled", vec![("vite.config.js", modelled)], 0),
        (
            "release",
            vec![
                ("package.json", &release_vite),
                ("release.config.mjs", release),
                ("build-options.json", options),
            ],
            1,
        ),
        (
            "production",
            vec![
                ("package.json", &production_vite),
                ("production.config.mjs", release),
                ("build-options.json", options),
            ],
            1,
        ),
        (
            "release-other",
            vec![
                ("package.json", &release_vite),
                ("release.config.mjs", release),
                ("build-options.json", other_options),
            ],
            0,
        ),
        // Review 9 Q2: a JSON file of no other kind holding a key a resolver reads and naming the
        // module opens the world, whatever reads it (a tool a `justfile` runs may).
        (
            "release-eslint",
            vec![
                ("package.json", &release_eslint),
                ("release.config.mjs", release),
                ("build-options.json", options),
            ],
            1,
        ),
        (
            "release-eslint-other",
            vec![
                ("package.json", &release_eslint),
                ("release.config.mjs", release),
                ("build-options.json", other_options),
            ],
            0,
        ),
    ];
    let mut wrong = Vec::new();
    for (test, files, expected) in cases {
        let mut files = files;
        files.push(("src/Other.tsx", UI_OTHER));
        // The configs on disk only (a JSON import the test resolver leaves unresolved would
        // open the world in a held config).
        let found = row_reports(
            test,
            &files,
            Some(&["src/Row.tsx", "src/App.tsx", "src/Other.tsx"]),
        );
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    let pages: Vec<Case<'_>> = vec![
        ("upper", vec![("other.html", &upper)], 1),
        ("lower", vec![("other.html", &lower)], 1),
        ("commented", vec![("src/Loader.tsx", &commented)], 1),
        ("plain", vec![("src/Loader.tsx", &plain)], 1),
    ];
    for (test, files, expected) in pages {
        let found = reports_with(test, &files);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Review 4 (note): an inline module script's import is a page entry, as a `<script src>` is:
/// an `App` that exports a default is no unknown tool's config when a page imports it.
#[test]
fn an_inline_module_s_import_is_a_page_entry() {
    let app = "import { Row } from './Row';\nconst App = () => <Row label=\"a\" />;\nexport default App;\n";
    let mut wrong = Vec::new();
    for (test, page, expected) in [
        (
            "inline",
            Some(
                "<div id=\"app\"></div><script type=\"module\">import \"/src/App.tsx\";</script>\n",
            ),
            0,
        ),
        (
            "inline-upper",
            Some(
                "<div id=\"app\"></div><SCRIPT TYPE=\"module\">import \"/src/App.tsx\";</SCRIPT>\n",
            ),
            0,
        ),
        ("none", None, 1),
    ] {
        let mut files = vec![("src/App.tsx", app)];
        files.extend(page.map(|page| ("index.html", page)));
        let found = reports_with(test, &files);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Review 5 (fallback audit): three defaults decided "closed" alone and lost `Row`'s report.
/// P1: an inline page script was never read as code (a computed `import()` there); P2: a file
/// of no listed kind was never read (a `jest.config.json`'s `moduleNameMapper`); P3: a callee
/// named like a `path` function was trusted by its name (a local `resolve`). N2: a watched
/// JSON text's `\u` escape spelled a name its raw text does not. Each probe keeps the report;
/// each control shows which part of the check decides (the closed world stays closed).
#[test]
fn review_5_fallback_defaults_keep_the_report() {
    let page = |body: &str| format!("<div id=\"app\"></div>\n{body}\n");
    let module = |code: &str| page(&format!("<script type=\"module\">\n{code}\n</script>"));
    // P1: inline scripts.
    let computed = module(
        "const name = 'R' + 'ow';\nconst { Row } = await import(`./src/${name}.tsx`);\nconsole.log(Row);",
    );
    let traced_other = module("const name = 'x';\nawait import(`./lib/${name}.css`);");
    let unparsable = module("const = ;");
    let parsable = module("console.log(1);");
    let classic = page("<script>\nvar n = 'R' + 'ow';\nimport('./src/' + n + '.tsx');\n</script>");
    let classic_plain = page("<script>\nwindow.theme = localStorage.theme;\n</script>");
    let babel = page("<script type=\"text/babel\">\nconsole.log(1);\n</script>");
    let typescript = page("<script type=\"text/typescript\">\nconsole.log(1);\n</script>");
    // A type the browser does not run (a runner reading its text): read as code, and every
    // word of it is a name (synkopa's `text/x-dc` design page).
    let runner = |code: &str| page(&format!("<script type=\"text/x-dc\">\n{code}\n</script>"));
    let runner_plain = runner("const TOTAL = 128;\nshow(TOTAL);");
    let runner_word = runner("show('load Row');");
    let runner_computed = runner("const n = 'R' + 'ow';\nimport(`./src/${n}.tsx`);");
    let runner_unparsable = runner("load Row from widgets");
    let data = page(
        "<script type=\"application/json\">{ \"a\": 1 }</script>\n<script type=\"application/ld+json\">{}</script>",
    );
    let handler = page("<button onclick=\"import('./src/' + 'R' + 'ow.tsx')\">go</button>");
    let handler_plain = page("<button onclick=\"go()\">go</button>\n<p>import/export</p>");
    // P2: files of no listed kind.
    let mapper = r#"{ "testEnvironment": "jsdom", "moduleNameMapper": { "^ui$": "<rootDir>/src/Row.tsx" } }"#;
    // P3: a computed import through a callee named like a `path` function.
    let loader = |head: &str, call: &str| {
        format!(
            "{head}\nasync function main() {{\n  const loaded = await import({call});\n  console.log(loaded);\n}}\nvoid main();\n"
        )
    };
    let local_resolve = loader(
        "const resolve = (name, extension) => `./${name}.${extension}`;",
        "resolve('Row', 'tsx')",
    );
    let local_join = loader(
        "function join(...parts) { return './' + parts[0] + '.tsx'; }",
        "join('Row', 'x.css')",
    );
    let local_string = loader(
        "const String = (name) => './' + name + '.tsx';",
        "String('Row')",
    );
    let local_url = loader(
        "class URL { constructor() { this.href = './R' + 'ow.tsx'; } }",
        "new URL('./lib/x.css', import.meta.url).href",
    );
    // A global `resolve` (another script's): no `path` function.
    let global_resolve = loader("", "resolve('./lib', 'x.css')");
    let shadowed_require = loader(
        "const require = () => ({ join: (a) => './' + a + '.tsx' });\nconst path = require('node:path');",
        "path.join('Row', 'x.css')",
    );
    let imported_resolve = loader(
        "import { resolve } from 'node:path';",
        "resolve('./lib', 'x.css')",
    );
    let renamed_join = loader("import { join as j } from 'path';", "j('./lib', 'x.css')");
    let default_path = loader(
        "import path from 'node:path';",
        "path.posix.join('./lib', 'x.css')",
    );
    let required_path = loader(
        "const path = require('path');",
        "path.join('./lib', 'x.css')",
    );
    let global_string = loader("", "String('./lib/x.css')");
    let global_url = loader("", "new URL('./lib/x.css', import.meta.url).href");
    let imported_url = loader(
        "import { URL } from 'node:url';",
        "new URL('./lib/x.css', import.meta.url).pathname",
    );
    // N2: an import map or a TypeScript config whose escape spells `Row`, with a changing
    // site through `ui`.
    let through_ui = "import { createSignal } from 'solid-js';
import { Row } from 'ui';
const [n] = createSignal('a');
export const Other = () => <Row label={n()} />;
";
    let import_map = |target: &str| {
        page(&format!(
            "<script type=\"importmap\">{{ \"imports\": {{ \"ui\": \"/src/{target}.tsx\" }} }}</script>\n<script type=\"module\" src=\"/src/Other.tsx\"></script>"
        ))
    };
    let escaped_map = import_map("\\u0052ow");
    let escaped_other_map = import_map("\\u004fther");
    let tsconfig = |target: &str| {
        format!(r#"{{ "compilerOptions": {{ "paths": {{ "ui": ["./src/{target}.tsx"] }} }} }}"#)
    };
    let escaped_paths = tsconfig("\\u0052ow");
    let escaped_other_paths = tsconfig("\\u004fther");
    let broken_escaped = r#"{ "compilerOptions": { "paths": { "ui": ["./src/\u004fther.tsx"] } "#;
    let mut wrong = Vec::new();
    let cases: Vec<Case<'_>> = vec![
        // P1
        ("p1-computed", vec![("other.html", &computed)], 1),
        ("p1-traced-other", vec![("other.html", &traced_other)], 0),
        ("p1-unparsable", vec![("other.html", &unparsable)], 1),
        ("p1-parsable", vec![("other.html", &parsable)], 0),
        ("p1-classic", vec![("other.html", &classic)], 1),
        ("p1-classic-plain", vec![("other.html", &classic_plain)], 0),
        ("p1-babel", vec![("other.html", &babel)], 1),
        ("p1-typescript", vec![("other.html", &typescript)], 1),
        ("p1-runner-plain", vec![("other.html", &runner_plain)], 0),
        ("p1-runner-word", vec![("other.html", &runner_word)], 1),
        (
            "p1-runner-computed",
            vec![("other.html", &runner_computed)],
            1,
        ),
        (
            "p1-runner-unparsable",
            vec![("other.html", &runner_unparsable)],
            1,
        ),
        ("p1-data", vec![("other.html", &data)], 0),
        ("p1-handler", vec![("other.html", &handler)], 1),
        ("p1-handler-plain", vec![("other.html", &handler_plain)], 0),
        // P2
        ("p2-jest-json", vec![("jest.config.json", mapper)], 1),
        ("p2-swcrc", vec![(".swcrc", "{}")], 1),
        ("p2-parcelrc", vec![(".parcelrc", "{}")], 1),
        ("p2-bunfig", vec![("bunfig.toml", "preload = []")], 1),
        ("p2-workspace", vec![("vitest.workspace.json", "[]")], 1),
        ("p2-yaml-config", vec![("tool.config.yaml", "a: 1")], 1),
        (
            "p2-nested-config",
            vec![("packages/a/jest.config.json", mapper)],
            1,
        ),
        // Review 9 Q2: a JSON file of no other kind holding a key a resolver reads and naming the
        // module opens the world, whatever reads it (a tool a `justfile` runs may).
        ("p2-data-json", vec![("src/locales/en.json", mapper)], 1),
        (
            "p2-data-json-keyless",
            vec![(
                "src/locales/en.json",
                r#"{ "title": "Row", "row": "src/Row.tsx" }"#,
            )],
            0,
        ),
        ("p2-readme", vec![("README.md", "# Row")], 0),
        ("p2-gitignore", vec![(".gitignore", "dist")], 0),
        ("p2-prettierrc", vec![(".prettierrc", "{}")], 0),
        ("p2-env", vec![(".env.local", "VITE_A=1")], 0),
        ("p2-asset", vec![("public/logo.png", "png")], 0),
        (
            "p2-ci",
            vec![(".github/workflows/config.yml", "on: push")],
            0,
        ),
        ("p2-changeset", vec![(".changeset/config.json", "{}")], 0),
        ("p2-tauri", vec![("app/tauri.conf.json", "{}")], 0),
        (
            "p2-rust",
            vec![("crates/a/src/config.rs", "fn main() {}")],
            0,
        ),
        // P3
        (
            "p3-local-resolve",
            vec![("src/Other.tsx", &local_resolve)],
            1,
        ),
        ("p3-local-join", vec![("src/Other.tsx", &local_join)], 1),
        ("p3-local-string", vec![("src/Other.tsx", &local_string)], 1),
        ("p3-local-url", vec![("src/Other.tsx", &local_url)], 1),
        (
            "p3-shadowed-require",
            vec![("src/Other.tsx", &shadowed_require)],
            1,
        ),
        (
            "p3-global-resolve",
            vec![("src/Other.tsx", &global_resolve)],
            1,
        ),
        (
            "p3-imported-resolve",
            vec![("src/Other.tsx", &imported_resolve)],
            0,
        ),
        ("p3-renamed-join", vec![("src/Other.tsx", &renamed_join)], 0),
        ("p3-default-path", vec![("src/Other.tsx", &default_path)], 0),
        (
            "p3-required-path",
            vec![("src/Other.tsx", &required_path)],
            0,
        ),
        (
            "p3-global-string",
            vec![("src/Other.tsx", &global_string)],
            0,
        ),
        ("p3-global-url", vec![("src/Other.tsx", &global_url)], 0),
        ("p3-imported-url", vec![("src/Other.tsx", &imported_url)], 0),
        // N2
        (
            "n2-import-map",
            vec![("index.html", &escaped_map), ("src/Other.tsx", through_ui)],
            1,
        ),
        (
            "n2-import-map-other",
            vec![
                ("index.html", &escaped_other_map),
                ("src/Other.tsx", through_ui),
            ],
            0,
        ),
        (
            "n2-paths",
            vec![
                ("tsconfig.json", &escaped_paths),
                ("src/Other.tsx", through_ui),
            ],
            1,
        ),
        (
            "n2-paths-other",
            vec![
                ("tsconfig.json", &escaped_other_paths),
                ("src/Other.tsx", through_ui),
            ],
            0,
        ),
        (
            "n2-paths-broken",
            vec![
                ("tsconfig.json", broken_escaped),
                ("src/Other.tsx", through_ui),
            ],
            1,
        ),
    ];
    for (test, files, expected) in cases {
        let found = reports_with(test, &files);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Review 5 P2 in a live session: a `jest.config.json` created after the walk walks the
/// repository again and opens the world; removed, it closes it again.
#[test]
fn a_tool_config_of_no_listed_kind_created_on_disk_moves_the_answer() {
    let fixture = Fixture::new(
        "created-config",
        &[("src/Row.tsx", ROW), ("src/App.tsx", APP)],
    );
    let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 0);
    let config = fixture.path("jest.config.json");
    assert!(solid_project::reads_on_disk(&config));
    assert!(solid_project::reads_on_disk(&fixture.path(".swcrc")));
    fixture.write(
        "jest.config.json",
        r#"{ "moduleNameMapper": { "^ui$": "<rootDir>/src/Row.tsx" } }"#,
    );
    project.disk_changed(&[config.as_str()]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
    std::fs::remove_file(&config).unwrap();
    project.disk_changed(&[config.as_str()]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 0);
    // A page added that names the module: the watched texts' merged index is built again
    // (review 5 N1: the merged index is kept only for the same indexes).
    fixture.write(
        "other.html",
        "<script type=\"module\" src=\"/src/App.tsx\"></script>\n<a href=\"/src/Row.tsx\">row</a>\n",
    );
    let page = fixture.path("other.html");
    project.disk_changed(&[page.as_str()]);
    assert_eq!(fixture.reported(&project, "src/Row.tsx").len(), 1);
}

/// Review 6: five defaults kept the world closed where base reported `Row`. B1: an inline
/// page script's specifier written with a JS escape (`'./src/Row.tsx'`) names the module
/// to the browser, not to the page's raw text; B2: a Jest `preset` naming a file of options (a
/// `moduleNameMapper`) the walk never read; B3: a `src` script of a compiled type, and a page
/// that drives Babel; B4: a page of another extension (`.shtml`, a backend's `.php` template,
/// any file holding `<script`); B5: an inert directory's name above the repository. N5: a
/// template's handler `import(…)`; N6: a `.git` file, `.eslintcache` and CI files are inert.
/// Each probe keeps the report; each control shows the closed world stays closed.
#[test]
fn review_6_fallback_defaults_keep_the_report() {
    let page = |body: &str| format!("<div id=\"app\"></div>\n{body}\n");
    let module = |code: &str| page(&format!("<script type=\"module\">\n{code}\n</script>"));
    // B1: the backslash is in the page's text.
    let escaped =
        module("import * as m from './src/\\u0052ow.tsx';\nconsole.log(Object.values(m)[0]);");
    let escaped_other = module("import './lib/\\u0078.css';");
    let escaped_classic =
        page("<script>\nimport('./src/\\u0052ow.tsx').then((m) => console.log(m));\n</script>");
    let escaped_classic_other = page("<script>\nimport('./lib/\\u0078.css');\n</script>");
    // B2.
    let mapper = r#"{ "testEnvironment": "jsdom", "moduleNameMapper": { "^ui$": "<rootDir>/src/Row.tsx" } }"#;
    let jest_manifest = |preset: &str| {
        format!(
            r#"{{ "name": "app", "private": true, "type": "module", "jest": {{ "preset": "{preset}" }} }}"#
        )
    };
    let manifest_path = jest_manifest("./test/preset.json");
    let manifest_root_dir = jest_manifest("<rootDir>/test/preset.json");
    let manifest_package = jest_manifest("ts-jest");
    let jest_config = |preset: &str| {
        format!("export default {{ testEnvironment: 'jsdom', preset: {preset} }};\n")
    };
    let config_path = jest_config("'./test/preset.json'");
    let config_computed = jest_config("process.env.PRESET");
    let config_package = jest_config("'ts-jest'");
    let config_nitro = "export default { nitro: { preset: 'node-server' } };\n";
    // B3.
    let babel_src =
        page("<script type=\"text/babel\" data-presets=\"solid\" src=\"/src/App.tsx\"></script>");
    let typescript_src = page("<script type=\"text/typescript\" src=\"/src/App.tsx\"></script>");
    let babel_driver =
        page("<script>\nBabel.registerPlugin('live', () => ({ visitor: {} }));\n</script>");
    let babel_standalone = page(
        "<script src=\"https://unpkg.com/@babel/standalone/babel.min.js\"></script>\n<script type=\"module\" src=\"/src/App.tsx\"></script>",
    );
    let module_src = page("<script type=\"module\" src=\"/src/App.tsx\"></script>");
    // B4.
    let names_row = module("import { Row } from '/src/Row.tsx';\nconsole.log(Row);");
    let names_none = module("console.log(1);");
    let php = "<?php $title = 'x'; ?>\n<div id=\"app\"></div>\n<script type=\"module\">import 'http://localhost:5173/@vite/client'; import 'http://localhost:5173/src/Row.tsx';</script>\n";
    let upper_tag =
        "<div id=\"app\"></div>\n<SCRIPT type=\"module\">import '/src/Row.tsx';</SCRIPT>\n";
    let late_nul = format!("{}\0{upper_tag}", " ".repeat(9000));
    // N5.
    let template = |handler: &str| {
        page(&format!(
            "<script type=\"text/html\" id=\"t\"><button onclick=\"{handler}\">go</button></script>"
        ))
    };
    let template_import = template("import('./src/' + 'R' + 'ow.tsx')");
    let template_plain = template("go()");
    let mut wrong = Vec::new();
    let cases: Vec<Case<'_>> = vec![
        // B1
        ("b1-module", vec![("other.html", &escaped)], 1),
        ("b1-module-other", vec![("other.html", &escaped_other)], 0),
        ("b1-classic", vec![("other.html", &escaped_classic)], 1),
        (
            "b1-classic-other",
            vec![("other.html", &escaped_classic_other)],
            0,
        ),
        // B2
        (
            "b2-manifest-path",
            vec![
                ("package.json", &manifest_path),
                ("test/preset.json", mapper),
            ],
            1,
        ),
        (
            "b2-manifest-root-dir",
            vec![
                ("package.json", &manifest_root_dir),
                ("test/preset.json", mapper),
            ],
            1,
        ),
        (
            "b2-manifest-package",
            vec![("package.json", &manifest_package)],
            0,
        ),
        (
            "b2-config-path",
            vec![
                ("jest.config.mjs", &config_path),
                ("test/preset.json", mapper),
            ],
            1,
        ),
        (
            "b2-config-computed",
            vec![("jest.config.mjs", &config_computed)],
            1,
        ),
        (
            "b2-config-package",
            vec![("jest.config.mjs", &config_package)],
            0,
        ),
        ("b2-config-nitro", vec![("app.config.mjs", config_nitro)], 0),
        ("b2-preset-file", vec![("jest-preset.json", mapper)], 1),
        // Review 9 Q2: a JSON file of no other kind holding a key a resolver reads and naming the
        // module opens the world, whatever reads it (a tool a `justfile` runs may).
        ("b2-preset-unnamed", vec![("test/preset.json", mapper)], 1),
        // B3
        ("b3-babel-src", vec![("other.html", &babel_src)], 1),
        (
            "b3-typescript-src",
            vec![("other.html", &typescript_src)],
            1,
        ),
        ("b3-babel-driver", vec![("other.html", &babel_driver)], 1),
        (
            "b3-babel-standalone",
            vec![("other.html", &babel_standalone)],
            1,
        ),
        ("b3-module-src", vec![("other.html", &module_src)], 0),
        // B4
        ("b4-shtml", vec![("public/other.shtml", &names_row)], 1),
        (
            "b4-shtml-plain",
            vec![("public/other.shtml", &names_none)],
            0,
        ),
        ("b4-xhtml", vec![("public/other.xhtml", &names_row)], 1),
        ("b4-php", vec![("templates/page.php", php)], 1),
        ("b4-upper-ext", vec![("public/OTHER.HTML", &names_row)], 1),
        ("b4-content", vec![("views/page.view", upper_tag)], 1),
        (
            "b4-content-plain",
            vec![("views/page.view", "<div>Row</div>")],
            0,
        ),
        (
            "b4-pug",
            vec![("views/page.pug", "script(src='/src/Row.tsx')")],
            1,
        ),
        (
            "b4-json",
            vec![("src/locales/en.json", "{ \"a\": \"<script>Row\" }")],
            0,
        ),
        // A binary file (a NUL byte first) is no page, whatever bytes follow.
        (
            "b4-binary",
            vec![(
                "samples/kick.sfz2",
                "\0\0<script type=\"module\">import '/src/Row.tsx';</script>",
            )],
            0,
        ),
        // A NUL byte past the first 8 KiB: text, read.
        ("b4-late-nul", vec![("views/page.view", &late_nul)], 1),
        // N5
        ("n5-template", vec![("other.html", &template_import)], 1),
        (
            "n5-template-plain",
            vec![("other.html", &template_plain)],
            0,
        ),
        // N6
        (
            "n6-git-file",
            vec![("vendor/sub/.git", "gitdir: ../../.git/modules/sub")],
            0,
        ),
        ("n6-eslintcache", vec![(".eslintcache", "[]")], 0),
        ("n6-gitlab-ci", vec![(".gitlab-ci.yml", "build: {}")], 0),
        ("n6-travis", vec![(".travis.yml", "language: node_js")], 0),
        // B5: an inert directory's name above the repository is no part of it.
        (
            "b5/test-results/proj",
            vec![("jest.config.json", mapper)],
            1,
        ),
        ("b5/.cargo/proj", vec![("jest.config.json", mapper)], 1),
        (
            "b5/test-results/proj-inert",
            vec![(".github/jest.config.json", mapper)],
            // Review 9 Q2: a mapper naming the module opens the world wherever it is.
            1,
        ),
    ];
    for (test, files, expected) in cases {
        let found = reports_with(test, &files);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("solid-foreign-props-b5"));
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Review 6 B5: `reads_on_disk` (no walk root) reads no directory as inert, so a host
/// forwards an edit of a config under one.
#[test]
fn reads_on_disk_reads_no_ancestor_as_inert() {
    assert!(solid_project::reads_on_disk(
        "/home/u/.cargo/git/checkouts/app/jest.config.json"
    ));
    assert!(solid_project::reads_on_disk(
        "/srv/test-results/app/other.shtml"
    ));
}

/// Review 7, under the repo-visible premise (owner ruling 2026-12-10): callers come only from
/// what the repository's own toolchain sees. B2: a CI config's job hands Jest a config (GitLab,
/// a GitLab `include: local:`, Travis, a GitHub workflow); N1: Jest options the manifest hides
/// (an escaped key, `projects`, `--preset`, a workspace package's preset); N2: Playwright's
/// `tsconfig`; N4: an HTML character reference in a handler, a page's script inserting HTML; a
/// Babel mention in a page found by its text. Each probe keeps the report; each control shows
/// the closed world stays closed.
#[test]
fn review_7_repo_visible_callers_keep_the_report() {
    let mapper = r#"{ "rootDir": "..", "moduleNameMapper": { "^ui$": "<rootDir>/src/Row.tsx" } }"#;
    let options = ("ci/options.json", mapper);
    let plain_jest = (
        "jest.config.mjs",
        "export default { testEnvironment: 'jsdom' };\n",
    );
    let manifest =
        |extra: &str| format!(r#"{{ "name": "app", "private": true, "type": "module"{extra} }}"#);
    // B2.
    let gitlab = "unit:\n  script: \"npx jest --config ci/options.json\"\n";
    let gitlab_list = "unit:\n  script:\n    - pnpm install\n    - npx jest -c ci/options.json\n";
    let gitlab_include = "include:\n  - local: ci/unit.yml\n";
    let gitlab_include_item = "include:\n  - 'ci/unit.yml'\n";
    let gitlab_include_glob = "include:\n  - local: 'ci/*.yml'\n";
    let travis = "language: node_js\nscript: \"npx jest --config ci/options.json\"\n";
    let workflow = "on: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: npx jest --config ci/options.json\n";
    let workflow_block = "jobs:\n  test:\n    steps:\n      - run: |\n          npx jest \\\n            --config=ci/options.json\n";
    let workflow_directory = "jobs:\n  test:\n    steps:\n      - run: npx jest --config ci/options.json\n        working-directory: web\n";
    let workflow_cd =
        "jobs:\n  test:\n    steps:\n      - run: cd web && npx jest --config ci/options.json\n";
    let action = "runs:\n  using: composite\n  steps:\n    - run: npx jest --config ci/options.json\n      shell: bash\n";
    let gitlab_plain = "unit:\n  script:\n    - npx jest --config jest.config.mjs\n    - npx eslint -c ci/options.json\n    - bash -c 'echo ok'\n    - cargo test -p core\n    - npx --yes @tauri-apps/cli@2 build --config ci/options.json\n";
    let shell = "unit:\n  script:\n    - bash -c \"npx jest --config ci/options.json\"\n";
    let inline_config =
        manifest(r#", "scripts": { "test": "jest --config '{\"roots\":[\"<rootDir>/src\"]}'" }"#);
    // N1.
    // The backslash is in the manifest's text (`"pre\u0073et"`).
    let escaped_key = manifest(&format!(
        r#", "j{0}u0065st": {{ "pre{0}u0073et": "./ci/options.json" }}"#,
        '\\'
    ));
    // A pattern's mapping: no text spells the module's name.
    let escaped_mapper = manifest(&format!(
        r#", "jest": {{ "moduleName{}u004dapper": {{ "^ui/(.*)$": "<rootDir>/src/$1" }} }}"#,
        '\\'
    ));
    let projects_path = manifest(r#", "jest": { "projects": ["<rootDir>/ci/options.json"] }"#);
    let projects_inline = manifest(r#", "jest": { "projects": [{ "displayName": "unit" }] }"#);
    let projects_inline_preset =
        manifest(r#", "jest": { "projects": [{ "preset": "./ci/options.json" }] }"#);
    let script_preset = manifest(r#", "scripts": { "test": "jest --preset ./ci/options.json" }"#);
    let script_preset_package = manifest(r#", "scripts": { "test": "jest --preset ts-jest" }"#);
    let script_preset_workspace = manifest(r#", "scripts": { "test": "jest --preset team-jest" }"#);
    let preset_workspace = manifest(r#", "jest": { "preset": "team-jest" }"#);
    let team = r#"{ "name": "team-jest", "exports": { "./jest-preset": "./settings.json" } }"#;
    let team_plain = r#"{ "name": "team-jest" }"#;
    let config_workspace = "export default { preset: 'team-jest' };\n";
    // N2.
    let playwright =
        |tsconfig: &str| format!("export default {{ testDir: 'e2e', tsconfig: {tsconfig} }};\n");
    let playwright_path = playwright("'./ci/options.json'");
    let playwright_computed = playwright("process.env.TSCONFIG");
    let tsconfig_paths = r#"{ "compilerOptions": { "allowJs": true, "baseUrl": "..", "paths": { "ui": ["./src/Row.tsx"] } } }"#;
    let tsconfig_plain = r#"{ "compilerOptions": { "strict": true } }"#;
    let tsconfig_extends = r#"{ "extends": "./base.json" }"#;
    let script_tsconfig =
        manifest(r#", "scripts": { "e2e": "playwright test --tsconfig ci/options.json" }"#);
    // N4.
    let page = |body: &str| format!("<div id=\"app\"></div>\n{body}\n");
    let handler = |code: &str| page(&format!("<button onclick=\"{code}\">go</button>"));
    let decimal = handler("import&#40;'./src/' + 'R' + 'ow.tsx')");
    let hexadecimal = handler("imp&#x6F;rt&#x28;'./src/' + 'R' + 'ow.tsx')");
    let named = handler("import&lpar;'./src/' + 'R' + 'ow.tsx')");
    let named_comment = handler("import&sol;&ast;x*/('./src/' + 'R' + 'ow.tsx')");
    let handler_plain = handler("go&#40;)");
    let inserted = page(
        "<script type=\"application/json\" id=\"d\">{\"html\": \"<button onclick=\\\"import('/src/' + 'R' + 'ow.tsx')\\\">go</button>\"}</script>\n<script>\nconst data = JSON.parse(document.getElementById('d').textContent);\ndocument.body.insertAdjacentHTML('beforeend', data.html);\n</script>",
    );
    // The handler in a data attribute, its `(` a JavaScript escape (the backslash in the text).
    let inner = page(&format!(
        "<div id=\"t\" data-html=\"&lt;img src=x onerror=&quot;import{}u0028'./src/' + 'R' + 'ow.tsx')&quot;&gt;\"></div>\n<script type=\"module\">\nconst t = document.getElementById('t');\ndocument.body.innerHTML = JSON.parse('\"' + t.dataset.html + '\"');\n</script>",
        '\\'
    ));
    // `document.write` runs the scripts it writes: whatever it writes.
    let written = page("<script>\ndocument.write(atob('PHNjcmlwdD4='));\n</script>");
    let parsed = page(
        "<script type=\"application/json\" id=\"h\">{\"html\": \"<a href=\\\"javascript:import('./src/' + 'R' + 'ow.tsx')\\\">go</a>\"}</script>\n<script>\nconst html = JSON.parse(document.getElementById('h').textContent).html;\nconst d = new DOMParser().parseFromString(html, 'text/html');\ndocument.body.append(d.body.firstChild);\n</script>",
    );
    let script_plain =
        page("<script>\ndocument.body.append(document.createElement('p'));\n</script>");
    // Markup built of the page's own literals, no `import` spelled (a site's counters).
    let inner_literal = page(
        "<script>\nfetch('/stars').then((r) => r.json()).then((j) => { document.querySelector('[data-stars]').innerHTML = '<b>&nbsp;' + Number(j.count) + '</b>'; });\n</script>",
    );
    // Babel in a page found by its text.
    let babel_comment = "<!-- Babel -->\n<div id=\"app\"></div>\n";
    let mut wrong = Vec::new();
    let cases: Vec<Case<'_>> = vec![
        // B2
        ("r7-gitlab", vec![(".gitlab-ci.yml", gitlab), options], 1),
        (
            "r7-gitlab-list",
            vec![(".gitlab-ci.yml", gitlab_list), options],
            1,
        ),
        (
            "r7-gitlab-include",
            vec![
                (".gitlab-ci.yml", gitlab_include),
                ("ci/unit.yml", gitlab),
                options,
            ],
            1,
        ),
        (
            "r7-gitlab-include-item",
            vec![
                (".gitlab-ci.yml", gitlab_include_item),
                ("ci/unit.yml", gitlab),
                options,
            ],
            1,
        ),
        (
            "r7-gitlab-include-glob",
            vec![(".gitlab-ci.yml", gitlab_include_glob)],
            1,
        ),
        (
            "r7-gitlab-include-plain",
            vec![
                (".gitlab-ci.yml", gitlab_include),
                ("ci/unit.yml", "unit:\n  script: npm test\n"),
                options,
            ],
            // Review 9 Q2: the mapper names the module, whatever reads it.
            1,
        ),
        ("r7-travis", vec![(".travis.yml", travis), options], 1),
        (
            "r7-workflow",
            vec![(".github/workflows/ci.yml", workflow), options],
            1,
        ),
        (
            "r7-workflow-block",
            vec![(".github/workflows/ci.yaml", workflow_block), options],
            1,
        ),
        (
            "r7-workflow-directory",
            vec![
                (".github/workflows/ci.yml", workflow_directory),
                ("web/ci/options.json", mapper),
            ],
            1,
        ),
        (
            "r7-workflow-cd",
            vec![
                (".github/workflows/ci.yml", workflow_cd),
                ("web/ci/options.json", mapper),
            ],
            1,
        ),
        (
            "r7-action",
            vec![(".github/actions/test/action.yml", action), options],
            1,
        ),
        (
            "r7-ci-babel",
            vec![(".gitlab-ci.yml", "build:\n  script: npx babel src -d lib\n")],
            1,
        ),
        (
            "r7-ci-plain",
            vec![(".gitlab-ci.yml", gitlab_plain), plain_jest, options],
            // Review 9 Q2: the mapper names the module, whatever reads it.
            1,
        ),
        (
            "r7-ci-plain-keyless",
            vec![
                (".gitlab-ci.yml", gitlab_plain),
                plain_jest,
                ("ci/options.json", r#"{ "verbose": true }"#),
            ],
            0,
        ),
        ("r7-shell", vec![(".gitlab-ci.yml", shell), options], 1),
        (
            "r7-inline-config",
            vec![("package.json", &inline_config)],
            1,
        ),
        // N1
        (
            "r7-escaped-key",
            vec![("package.json", &escaped_key), options],
            1,
        ),
        (
            "r7-escaped-mapper",
            vec![("package.json", &escaped_mapper)],
            1,
        ),
        (
            "r7-projects-path",
            vec![("package.json", &projects_path), options],
            1,
        ),
        (
            "r7-projects-inline",
            vec![("package.json", &projects_inline)],
            0,
        ),
        (
            "r7-projects-inline-preset",
            vec![("package.json", &projects_inline_preset), options],
            1,
        ),
        (
            "r7-script-preset",
            vec![("package.json", &script_preset), options],
            1,
        ),
        (
            "r7-script-preset-package",
            vec![("package.json", &script_preset_package)],
            0,
        ),
        (
            "r7-script-preset-workspace",
            vec![
                ("package.json", &script_preset_workspace),
                ("packages/team-jest/package.json", team_plain),
            ],
            1,
        ),
        (
            "r7-preset-exports",
            vec![
                ("package.json", &preset_workspace),
                ("packages/team-jest/package.json", team),
                ("packages/team-jest/settings.json", mapper),
            ],
            1,
        ),
        (
            "r7-preset-inert-directory",
            vec![
                ("package.json", &preset_workspace),
                (".github/team-jest/package.json", team_plain),
                (".github/team-jest/jest-preset.json", mapper),
            ],
            1,
        ),
        (
            "r7-config-preset-workspace",
            vec![
                ("jest.config.mjs", config_workspace),
                ("packages/team-jest/package.json", team_plain),
            ],
            1,
        ),
        (
            "r7-config-preset-package",
            vec![("jest.config.mjs", config_workspace)],
            0,
        ),
        // N2
        (
            "r7-playwright-tsconfig",
            vec![
                ("playwright.config.mjs", &playwright_path),
                ("ci/options.json", tsconfig_paths),
            ],
            1,
        ),
        (
            "r7-playwright-tsconfig-extends",
            vec![
                ("playwright.config.mjs", &playwright_path),
                ("ci/options.json", tsconfig_extends),
                ("ci/base.json", tsconfig_paths),
            ],
            1,
        ),
        (
            "r7-playwright-tsconfig-computed",
            vec![("playwright.config.mjs", &playwright_computed)],
            1,
        ),
        (
            "r7-playwright-tsconfig-plain",
            vec![
                ("playwright.config.mjs", &playwright_path),
                ("ci/options.json", tsconfig_plain),
            ],
            0,
        ),
        (
            "r7-script-tsconfig",
            vec![
                ("package.json", &script_tsconfig),
                ("ci/options.json", tsconfig_paths),
            ],
            1,
        ),
        // N4
        ("r7-reference-decimal", vec![("other.html", &decimal)], 1),
        ("r7-reference-hex", vec![("other.html", &hexadecimal)], 1),
        ("r7-reference-named", vec![("other.html", &named)], 1),
        (
            "r7-reference-comment",
            vec![("other.html", &named_comment)],
            1,
        ),
        (
            "r7-reference-plain",
            vec![("other.html", &handler_plain)],
            0,
        ),
        ("r7-inserted-json", vec![("other.html", &inserted)], 1),
        ("r7-inserted-inner", vec![("other.html", &inner)], 1),
        ("r7-inserted-write", vec![("other.html", &written)], 1),
        ("r7-inserted-parsed", vec![("other.html", &parsed)], 1),
        ("r7-inserted-plain", vec![("other.html", &script_plain)], 0),
        (
            "r7-inserted-literal",
            vec![("other.html", &inner_literal)],
            0,
        ),
        // Babel
        (
            "r7-babel-page",
            vec![("public/other.page", babel_comment)],
            1,
        ),
        (
            "r7-babel-html",
            vec![("public/other.html", babel_comment)],
            1,
        ),
        (
            "r7-babel-no-markup",
            vec![("NOTICE", "This product includes Babel.\n")],
            0,
        ),
    ];
    for (test, files, expected) in cases {
        let found = reports_with(test, &files);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Review 7 N1: a Jest preset named by a package installed as a link into the repository (a
/// workspace package with no `package.json` name the walk reads) keeps the report; a link to
/// a package outside the repository is an installed package's (out of the premise).
#[cfg(unix)]
#[test]
fn a_preset_linked_into_the_repository_keeps_the_report() {
    let manifest = r#"{ "name": "app", "private": true, "type": "module", "jest": { "preset": "team-jest" } }"#;
    for (test, inside, expected) in [("r7-link-inside", true, 1), ("r7-link-outside", false, 0)] {
        let fixture = Fixture::new(
            test,
            &[
                ("src/Row.tsx", ROW),
                ("src/App.tsx", APP),
                ("package.json", manifest),
                // What the preset holds is not read either way (its name aside).
                ("tools/team/README.md", "# team\n"),
            ],
        );
        let outside = std::env::temp_dir().join(format!("{test}-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        let target = if inside {
            fixture.root.join("tools/team")
        } else {
            outside.clone()
        };
        std::fs::create_dir_all(fixture.root.join("node_modules")).unwrap();
        std::os::unix::fs::symlink(&target, fixture.root.join("node_modules/team-jest")).unwrap();
        let project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
        assert_eq!(
            fixture.reported(&project, "src/Row.tsx").len(),
            expected,
            "{test}"
        );
        let _ = std::fs::remove_dir_all(&outside);
    }
}

/// Review 7 B1: a page found by its text (any extension) edited or created in a live session
/// moves the answer as a cold run's walk would, and hosts forward its edits
/// (`reads_on_disk`).
#[test]
fn a_page_found_by_its_text_edited_on_disk_moves_the_answer() {
    let names_row = "<div id=\"app\"></div>\n<script type=\"module\">\nimport { Row } from '/src/Row.tsx';\nconsole.log(Row);\n</script>\n";
    let fixture = Fixture::new(
        "r7-watch",
        &[
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("public/other.page", "<div id=\"app\"></div>\n"),
        ],
    );
    let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    let reports = |project: &Project<Relative>| fixture.reported(project, "src/Row.tsx").len();
    assert_eq!(reports(&project), 0);
    let page = fixture.path("public/other.page");
    assert!(solid_project::reads_on_disk(&page));
    assert!(solid_project::reads_on_disk(
        &fixture.path("views/page.view")
    ));
    assert!(solid_project::reads_on_disk(
        &fixture.path("public/other.shtml")
    ));
    assert!(!solid_project::reads_on_disk(
        &fixture.path("public/logo.png")
    ));
    assert!(!solid_project::reads_on_disk(
        &fixture.path("docs/notes.md")
    ));
    // Edited in place: now a page.
    fixture.write("public/other.page", names_row);
    project.disk_changed(&[page.as_str()]);
    assert_eq!(reports(&project), 1, "the edit in place is read as a page");
    // Edited back: no page.
    fixture.write("public/other.page", "<div id=\"app\"></div>\n");
    project.disk_changed(&[page.as_str()]);
    assert_eq!(reports(&project), 0, "the edit back is read");
    // Created in an existing directory.
    let created = fixture.path("public/new.page");
    fixture.write("public/new.page", names_row);
    project.disk_changed(&[created.as_str()]);
    assert_eq!(reports(&project), 1, "the page created is read");
    std::fs::remove_file(&created).unwrap();
    project.disk_changed(&[created.as_str()]);
    assert_eq!(reports(&project), 0);
    // A Babel mention in markup, edited in.
    fixture.write(
        "public/other.page",
        "<!-- Babel -->\n<div id=\"app\"></div>\n",
    );
    project.disk_changed(&[page.as_str()]);
    assert_eq!(reports(&project), 1, "the Babel mention is read");
    // A CI config created (a listed kind by its name) and edited in place.
    fixture.write("public/other.page", "<div id=\"app\"></div>\n");
    project.disk_changed(&[page.as_str()]);
    assert_eq!(reports(&project), 0);
    let ci = fixture.path(".gitlab-ci.yml");
    assert!(solid_project::reads_on_disk(&ci));
    fixture.write(".gitlab-ci.yml", "unit:\n  script: npm test\n");
    // A config no tool is known to read and that names no module (a mapper naming it opens
    // the world whatever reads it, review 9 Q2): named by the CI config, it opens.
    fixture.write("ci/options.json", r#"{ "verbose": true }"#);
    project.disk_changed(&[ci.as_str(), fixture.path("ci/options.json").as_str()]);
    assert_eq!(reports(&project), 0);
    fixture.write(
        ".gitlab-ci.yml",
        "unit:\n  script: npx jest --config ci/options.json\n",
    );
    project.disk_changed(&[ci.as_str()]);
    assert_eq!(reports(&project), 1, "the CI config's edit is read");
}

/// Review 8: callers the repository's own toolchain shows keep the report: options inline in a
/// CI command and the CI text itself (B2'), CI services by any name (B3), quoted and variable
/// values (B4, B5), a container's command (B6), the directory a command moves to (B7), a page's
/// module inserting HTML (B8), a percent-encoded `javascript:` URL (B9), and the shell scripts
/// and Makefile recipes a command runs (Q1). A named file found nowhere opens the world.
#[test]
fn review_8_repo_visible_callers_keep_the_report() {
    let mapper = r#"{ "rootDir": "..", "moduleNameMapper": { "^ui$": "<rootDir>/src/Row.tsx" } }"#;
    let options = ("ci/options.json", mapper);
    let tools = ("tools/ci.json", mapper);
    let plain_jest = (
        "jest.config.mjs",
        "export default { testEnvironment: 'jsdom' };\n",
    );
    let tools_jest = (
        "tools/jest.config.mjs",
        "export default { testEnvironment: 'jsdom' };\n",
    );
    let manifest =
        |extra: &str| format!(r#"{{ "name": "app", "private": true, "type": "module"{extra} }}"#);
    let scripts = |test: &str| {
        manifest(&format!(
            r#", "scripts": {{ "test": {} }}"#,
            serde_json::Value::String(test.to_owned())
        ))
    };
    let gitlab = |line: &str| format!("unit:\n  script:\n    - {line}\n");
    let workflow = |line: &str| {
        format!(
            "on: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: {line}\n"
        )
    };
    // B2'
    let cli_mapper = r#"npx jest --moduleNameMapper='{"^ui$":"<rootDir>/src/Row.tsx"}'"#;
    let cli_config = r#"npx jest --config='{"rootDir":".","transform":{},"moduleNameMapper":{"^ui$":"<rootDir>/src/Row.tsx"}}'"#;
    let gitlab_cli_mapper = gitlab(cli_mapper);
    let workflow_cli_mapper = workflow(cli_mapper);
    let gitlab_cli_config = gitlab(cli_config);
    let workflow_cli_config = workflow(cli_config);
    // A flag the walk does not model, naming the module: the CI text is watched.
    let gitlab_named = gitlab("npx jest --setupFiles ./src/Row.tsx");
    let gitlab_plain = gitlab("npx jest");
    // B3
    let jenkins = "pipeline {\n  agent any\n  stages {\n    stage('Test') {\n      steps {\n        sh 'npx jest --config ci/options.json'\n      }\n    }\n  }\n}\n";
    let jenkins_plain = "pipeline {\n  stages {\n    stage('Test') {\n      steps {\n        sh 'npm ci'\n      }\n    }\n  }\n}\n";
    let workflow_config = workflow("npx jest --config ci/options.json");
    // B4
    let single = scripts("jest --config='ci/options.json'");
    let double = scripts("jest --config=\"ci/options.json\"");
    let gitlab_single = gitlab("npx jest --config='ci/options.json'");
    let workflow_escaped = workflow(r#""npx jest --config \"ci/options.json\"""#);
    // B5
    let workflow_env = "on: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    env:\n      JEST_CONFIG: ci/options.json\n    steps:\n      - run: npx jest --config \"$JEST_CONFIG\"\n";
    let gitlab_variables = "variables:\n  JEST_CONFIG: ci/options.json\nunit:\n  script:\n    - npx jest --config \"$JEST_CONFIG\"\n";
    let workflow_matrix = "on: push\njobs:\n  test:\n    strategy:\n      matrix:\n        dir: [tools]\n    defaults:\n      run:\n        working-directory: ${{ matrix.dir }}\n    steps:\n      - run: npx jest --config ci.json\n";
    let gitlab_cd_variable = "variables:\n  APP_DIR: tools\nunit:\n  script:\n    - cd \"$APP_DIR\"\n    - npx jest --config ci.json\n";
    // B6
    let workflow_docker = workflow(
        "docker run --rm -v \"$PWD:/app\" -w /app node:22 npx jest --config ci/options.json",
    );
    let gitlab_docker = gitlab(
        "docker run --rm -v \"$CI_PROJECT_DIR:/app\" -w /app node:22 npx jest --config ci/options.json",
    );
    let workflow_docker_plain = workflow("docker build -t app .");
    let workflow_shell_env = workflow("env CI=1 sh -c 'npx jest --config ci/options.json'");
    // B7
    let cd_script = scripts("cd tools && jest --config ci.json");
    let pnpm_dir = scripts("pnpm -C tools exec jest --config ci.json");
    let workflow_yarn_cwd = workflow("yarn --cwd tools jest --config ci.json");
    let cd_plain = scripts("cd tools && jest --config jest.config.mjs");
    let missing = scripts("jest --config nowhere.json");
    let missing_tsconfig = scripts("tsc -p nowhere.json");
    let playwright_project = scripts("playwright test --project chromium");
    let preload_package = scripts("node -r dotenv/config scripts/x.mjs");
    // B8
    let template = "<script type=\"application/json\" id=\"tpl\">{\"html\": \"<button onclick=\\\"Promise.all([import('/src/'+'R'+'ow.tsx'), import('solid-js')])\\\">go</button>\"}</script>";
    let page_boot = format!(
        "<div id=\"app\"></div>\n{template}\n<script type=\"module\" src=\"/src/boot.js\"></script>\n"
    );
    let boot_inserts = "const { html } = JSON.parse(document.getElementById('tpl').textContent);\ndocument.body.insertAdjacentHTML('beforeend', html);\n";
    let boot_plain = "console.log(document.getElementById('tpl').textContent.length);\n";
    let page_boot_plain =
        "<div id=\"app\"></div>\n<script type=\"module\" src=\"/src/boot.js\"></script>\n";
    let boot_literal = "document.body.innerHTML = '<p>' + Number(1) + '</p>';\n";
    let boot_writes = "document.write(atob('PHNjcmlwdD4='));\n";
    // B9
    let percent = "<div id=\"app\"></div>\n<a href=\"javascript:Promise.all([import%28'/src/'+'R'+'ow.tsx'%29, import%28'solid-js'%29])\">go</a>\n";
    let percent_plain = "<div id=\"app\"></div>\n<a href=\"javascript:go%28%29\">go</a>\n";
    // Q1
    let run_config = "#!/bin/sh\nset -e\nnpx jest --config ci/options.json\n";
    let run_plain = "#!/bin/sh\nnpx jest\n";
    let makefile = "test:\n\tnpx jest --config ci/options.json\n";
    let workflow_make = workflow("make test");
    let workflow_subshell = workflow(
        "(cd \"$RUNNER_TEMP\" && shasum -a 256 -c -) && npx jest --config jest.config.mjs",
    );
    let sh_script = scripts("sh scripts/test.sh");
    let bash_script = scripts("bash ./scripts/test.sh");
    let path_script = scripts("./scripts/test.sh --ci");
    let none_script = scripts("sh scripts/none.sh");
    let makefile_prerequisite =
        ".PHONY: test unit\ntest: unit\nunit:\n\t@npx jest --config ci/options.json\n";
    let makefile_plain = "test:\n\tnpx jest\n";
    let makefile_build = "build:\n\techo build\n";
    let mut wrong = Vec::new();
    let cases: Vec<Case<'_>> = vec![
        // B2'
        (
            "r8-gitlab-cli-mapper",
            vec![(".gitlab-ci.yml", &gitlab_cli_mapper)],
            1,
        ),
        (
            "r8-workflow-cli-mapper",
            vec![(".github/workflows/ci.yml", &workflow_cli_mapper)],
            1,
        ),
        (
            "r8-gitlab-cli-config",
            vec![(".gitlab-ci.yml", &gitlab_cli_config)],
            1,
        ),
        (
            "r8-workflow-cli-config",
            vec![(".github/workflows/ci.yml", &workflow_cli_config)],
            1,
        ),
        (
            "r8-gitlab-named",
            vec![(".gitlab-ci.yml", &gitlab_named)],
            1,
        ),
        (
            "r8-gitlab-plain",
            vec![(".gitlab-ci.yml", &gitlab_plain)],
            0,
        ),
        // B3
        ("r8-jenkinsfile", vec![("Jenkinsfile", jenkins), options], 1),
        (
            "r8-jenkinsfile-plain",
            vec![("Jenkinsfile", jenkins_plain)],
            0,
        ),
        (
            "r8-gitea",
            vec![(".gitea/workflows/ci.yml", &workflow_config), options],
            1,
        ),
        (
            "r8-forgejo",
            vec![(".forgejo/workflows/ci.yaml", &workflow_config), options],
            1,
        ),
        (
            "r8-github",
            vec![(".github/workflows/ci.yml", &workflow_config), options],
            1,
        ),
        (
            "r8-groovy",
            vec![("ci/jenkins/build.groovy", "node { sh 'npm test' }\n")],
            1,
        ),
        // B4
        (
            "r8-quoted-single",
            vec![("package.json", &single), options],
            1,
        ),
        (
            "r8-quoted-double",
            vec![("package.json", &double), options],
            1,
        ),
        (
            "r8-gitlab-quoted",
            vec![(".gitlab-ci.yml", &gitlab_single), options],
            1,
        ),
        (
            "r8-workflow-escaped",
            vec![(".github/workflows/ci.yml", &workflow_escaped), options],
            1,
        ),
        // B5
        (
            "r8-workflow-env",
            vec![(".github/workflows/ci.yml", workflow_env), options],
            1,
        ),
        (
            "r8-gitlab-variables",
            vec![(".gitlab-ci.yml", gitlab_variables), options],
            1,
        ),
        (
            "r8-workflow-matrix",
            vec![(".github/workflows/ci.yml", workflow_matrix), tools],
            1,
        ),
        (
            "r8-gitlab-cd-variable",
            vec![(".gitlab-ci.yml", gitlab_cd_variable), tools],
            1,
        ),
        // B6
        (
            "r8-workflow-docker",
            vec![(".github/workflows/ci.yml", &workflow_docker), options],
            1,
        ),
        (
            "r8-gitlab-docker",
            vec![(".gitlab-ci.yml", &gitlab_docker), options],
            1,
        ),
        (
            "r8-workflow-docker-plain",
            vec![(".github/workflows/ci.yml", &workflow_docker_plain)],
            0,
        ),
        (
            "r8-workflow-shell-env",
            vec![(".github/workflows/ci.yml", &workflow_shell_env), options],
            1,
        ),
        // B7
        ("r8-cd-script", vec![("package.json", &cd_script), tools], 1),
        ("r8-pnpm-dir", vec![("package.json", &pnpm_dir), tools], 1),
        (
            "r8-yarn-cwd",
            vec![(".github/workflows/ci.yml", &workflow_yarn_cwd), tools],
            1,
        ),
        (
            "r8-cd-plain",
            vec![("package.json", &cd_plain), tools_jest],
            0,
        ),
        ("r8-missing-config", vec![("package.json", &missing)], 1),
        (
            "r8-missing-tsconfig",
            vec![("package.json", &missing_tsconfig)],
            1,
        ),
        (
            "r8-playwright-project",
            vec![("package.json", &playwright_project)],
            0,
        ),
        (
            "r8-preload-package",
            vec![("package.json", &preload_package)],
            0,
        ),
        // B8
        (
            "r8-boot-inserts",
            vec![("other.html", &page_boot), ("src/boot.js", boot_inserts)],
            1,
        ),
        (
            "r8-boot-writes",
            vec![
                ("other.html", page_boot_plain),
                ("src/boot.js", boot_writes),
            ],
            1,
        ),
        (
            "r8-boot-plain",
            vec![("other.html", &page_boot), ("src/boot.js", boot_plain)],
            0,
        ),
        (
            "r8-boot-literal",
            vec![
                ("other.html", page_boot_plain),
                ("src/boot.js", boot_literal),
            ],
            0,
        ),
        // B9
        ("r8-percent", vec![("other.html", percent)], 1),
        ("r8-percent-plain", vec![("other.html", percent_plain)], 0),
        // Q1
        (
            "r8-sh-script",
            vec![
                ("package.json", &sh_script),
                ("scripts/test.sh", run_config),
                options,
            ],
            1,
        ),
        (
            "r8-bash-script",
            vec![
                ("package.json", &bash_script),
                ("scripts/test.sh", run_config),
                options,
            ],
            1,
        ),
        (
            "r8-path-script",
            vec![
                ("package.json", &path_script),
                ("scripts/test.sh", run_config),
                options,
            ],
            1,
        ),
        ("r8-missing-script", vec![("package.json", &none_script)], 1),
        (
            "r8-script-plain",
            vec![
                ("package.json", &sh_script),
                ("scripts/test.sh", run_plain),
                plain_jest,
            ],
            0,
        ),
        (
            "r8-make",
            vec![
                (".github/workflows/ci.yml", &workflow_make),
                ("Makefile", makefile),
                options,
            ],
            1,
        ),
        (
            "r8-make-prerequisite",
            vec![
                (".github/workflows/ci.yml", &workflow_make),
                ("Makefile", makefile_prerequisite),
                options,
            ],
            1,
        ),
        (
            "r8-make-no-rule",
            vec![
                (".github/workflows/ci.yml", &workflow_make),
                ("Makefile", makefile_build),
            ],
            1,
        ),
        // Corpus lessons: a `cd` in a subshell moves nothing after it; an action's reference and
        // a description's prose are no commands; a script the job writes is its own text.
        (
            "r8-subshell-cd",
            vec![(".github/workflows/ci.yml", &workflow_subshell), plain_jest],
            0,
        ),
        (
            "r8-uses-description",
            vec![(
                ".github/actions/build/action.yml",
                "name: Build\ndescription: >\n  Builds the app (docs/build.md). With a key\n  it signs.\nruns:\n  using: composite\n  steps:\n    - uses: ./.github/actions/setup\n",
            )],
            0,
        ),
        (
            "r8-written-script",
            vec![(
                ".github/workflows/ci.yml",
                "jobs:\n  smoke:\n    steps:\n      - run: |\n          cat > run.sh <<EOF\n          echo ok\n          EOF\n          xvfb-run -a bash run.sh | tee run.log\n",
            )],
            0,
        ),
        (
            "r8-make-plain",
            vec![
                (".github/workflows/ci.yml", &workflow_make),
                ("Makefile", makefile_plain),
            ],
            0,
        ),
    ];
    for (test, files, expected) in cases {
        let found = reports_with(test, &files);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Review 8 Q1: a shell script a `package.json` script runs, edited in place, moves the answer
/// (a host forwards its edit: `reads_on_disk`).
#[test]
fn a_shell_script_a_command_runs_edited_on_disk_moves_the_answer() {
    let manifest = r#"{ "name": "app", "private": true, "type": "module", "scripts": { "test": "sh scripts/test.sh" } }"#;
    let fixture = Fixture::new(
        "r8-watch",
        &[
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("package.json", manifest),
            ("scripts/test.sh", "npx jest\n"),
            // Names no module (a mapper naming it opens the world whatever reads it, review 9
            // Q2): named by the script, it opens.
            ("ci/options.json", r#"{ "verbose": true }"#),
        ],
    );
    let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    let reports = |project: &Project<Relative>| fixture.reported(project, "src/Row.tsx").len();
    assert_eq!(reports(&project), 0);
    let script = fixture.path("scripts/test.sh");
    assert!(solid_project::reads_on_disk(&script));
    fixture.write("scripts/test.sh", "npx jest --config ci/options.json\n");
    project.disk_changed(&[script.as_str()]);
    assert_eq!(reports(&project), 1, "the script's edit is read");
    fixture.write("scripts/test.sh", "npx jest\n");
    project.disk_changed(&[script.as_str()]);
    assert_eq!(reports(&project), 0, "the edit back is read");
}

/// Review 9: callers the repository's own toolchain shows keep the report. Each case runs
/// twice: with review 9's config (`ci/options.json` mapping `ui` to the module, which the
/// walk now watches wherever it is: Q2's backstop) and with a config naming no module (`{
/// "verbose": true }`), which opens the world only where a command the walk reads names it (a
/// named file of no config's kind): the second shows the command reader alone. Arguments after
/// a script (R1); a quoted command handed to any program (R2); a script the job writes with
/// `echo` (R3); a one-line Jenkinsfile and `bat` (O1); a Makefile's `include` (O2); flags in a
/// variable (O3); an extensionless script, a script on a shell's input, an apostrophe in a
/// heredoc, an unclosed quote (O4); the repository files Q2 names (a `justfile`, a Taskfile, a
/// compose service, a Dockerfile, a hook, a script's `execSync`).
#[test]
fn review_9_repo_visible_callers_keep_the_report() {
    let mapper = r#"{ "rootDir": "..", "moduleNameMapper": { "^ui$": "<rootDir>/src/Row.tsx" } }"#;
    let quiet = r#"{ "verbose": true }"#;
    let manifest = |test: &str| {
        format!(
            r#"{{ "name": "app", "private": true, "type": "module", "scripts": {{ "test": {} }} }}"#,
            serde_json::Value::String(test.to_owned())
        )
    };
    let workflow = |run: &str| {
        format!(
            "on: push\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: {run}\n"
        )
    };
    let forwards = "#!/bin/sh\nset -e\nnpx jest \"$@\"\n";
    let plain = "#!/bin/sh\nnpx jest\n";
    let config_script = "#!/bin/sh\nset -e\nnpx jest --config ci/options.json\n";
    // Each case: its name, its files (but the config), and the reports with each config.
    type Case9 = (&'static str, Vec<(&'static str, String)>, usize, usize);
    let s = |text: &str| text.to_owned();
    let cases: Vec<Case9> = vec![
        // R1: the flags after a script are read as the command's.
        (
            "r9-args-sh",
            vec![
                (
                    "package.json",
                    manifest("sh scripts/jest.sh --config ci/options.json"),
                ),
                ("scripts/jest.sh", s(forwards)),
            ],
            1,
            1,
        ),
        (
            "r9-args-dot",
            vec![
                (
                    "package.json",
                    manifest("./scripts/jest.sh --config ci/options.json"),
                ),
                ("scripts/jest.sh", s(forwards)),
            ],
            1,
            1,
        ),
        (
            "r9-args-ci",
            vec![
                (
                    ".github/workflows/ci.yml",
                    workflow("bash scripts/jest.sh --config ci/options.json"),
                ),
                ("scripts/jest.sh", s(forwards)),
            ],
            1,
            1,
        ),
        // The flag alone decides: the script forwards nothing.
        (
            "r9-args-plain-script",
            vec![
                (
                    "package.json",
                    manifest("sh scripts/jest.sh --config ci/options.json"),
                ),
                ("scripts/jest.sh", s(plain)),
            ],
            1,
            1,
        ),
        // A script forwarding its caller's arguments to a tool: what they are is not known.
        (
            "r9-forwarded",
            vec![
                ("package.json", manifest("sh scripts/jest.sh")),
                ("scripts/jest.sh", s(forwards)),
            ],
            1,
            1,
        ),
        (
            "r9-args-control",
            vec![
                ("package.json", manifest("sh scripts/jest.sh --ci")),
                ("scripts/jest.sh", s(plain)),
            ],
            1,
            0,
        ),
        // R2: a quoted command handed to a program the walk does not model.
        (
            "r9-nodemon",
            vec![(
                "package.json",
                manifest("nodemon --exec \"jest --config ci/options.json\""),
            )],
            1,
            1,
        ),
        (
            "r9-cross-env-shell",
            vec![(
                "package.json",
                manifest("cross-env-shell NODE_ENV=test \"jest --config ci/options.json\""),
            )],
            1,
            1,
        ),
        (
            "r9-firebase",
            vec![(
                "package.json",
                manifest("firebase emulators:exec \"jest --config ci/options.json\""),
            )],
            1,
            1,
        ),
        (
            "r9-quoted-control",
            vec![("package.json", manifest("nodemon --exec \"jest --ci\""))],
            1,
            0,
        ),
        // Prose in a quoted word reads as no command (a `git` message, an `echo`).
        (
            "r9-quoted-prose",
            vec![(
                "package.json",
                manifest(
                    "echo \"Using $NODE_ENV for the build\" && git commit -m \"see docs/setup and run it\"",
                ),
            )],
            1,
            0,
        ),
        // R3: a script the job writes with `echo` is read from that text; one it copies from a
        // text the walk does not read opens.
        (
            "r9-echo-written",
            vec![(
                ".github/workflows/ci.yml",
                s(
                    "on: push\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: |\n          echo \"npx jest --config ci/options.json\" > run.sh\n          sh run.sh\n",
                ),
            )],
            1,
            1,
        ),
        (
            "r9-echo-unquoted-written",
            vec![(
                ".gitlab-ci.yml",
                s(
                    "test:\n  script:\n    - echo npx jest --config ci/options.json > t.sh\n    - sh t.sh\n",
                ),
            )],
            1,
            1,
        ),
        (
            "r9-gitlab-echo-written",
            vec![(
                ".gitlab-ci.yml",
                s(
                    "test:\n  script:\n    - echo \"npx jest --config ci/options.json\" > t.sh\n    - sh t.sh\n",
                ),
            )],
            1,
            1,
        ),
        (
            "r9-heredoc-written",
            vec![(
                ".github/workflows/ci.yml",
                s(
                    "on: push\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: |\n          cat > run.sh <<EOF\n          npx jest --config ci/options.json\n          EOF\n          sh run.sh\n",
                ),
            )],
            1,
            1,
        ),
        (
            "r9-copied-written",
            vec![
                (
                    ".gitlab-ci.yml",
                    s("test:\n  script:\n    - cp scripts/unit.sh run.sh\n    - sh run.sh\n"),
                ),
                ("scripts/unit.sh", s(plain)),
            ],
            1,
            1,
        ),
        (
            "r9-echo-written-control",
            vec![(
                ".gitlab-ci.yml",
                s("test:\n  script:\n    - echo \"npx jest --ci\" > t.sh\n    - sh t.sh\n"),
            )],
            1,
            0,
        ),
        // O1: a one-line Jenkinsfile; Jenkins' `bat` step.
        (
            "r9-jenkins-one-line",
            vec![(
                "Jenkinsfile",
                s(
                    "stages { stage('test') { steps { sh 'npx jest --config ci/options.json' } } }\n",
                ),
            )],
            1,
            1,
        ),
        (
            "r9-jenkins-bat",
            vec![(
                "Jenkinsfile",
                s(
                    "pipeline {\n  agent any\n  stages {\n    stage('t') {\n      steps {\n        bat 'npx jest --config ci/options.json'\n      }\n    }\n  }\n}\n",
                ),
            )],
            1,
            1,
        ),
        (
            "r9-jenkins-one-line-control",
            vec![(
                "Jenkinsfile",
                s("stages { stage('test') { steps { sh 'npm ci' } } }\n"),
            )],
            1,
            0,
        ),
        // O2: a Makefile's `include`.
        (
            "r9-make-include-prerequisite",
            vec![
                ("package.json", manifest("make test")),
                ("Makefile", s("include ci.mk\n\n.PHONY: test\ntest: unit\n")),
                ("ci.mk", s("unit:\n\tnpx jest --config ci/options.json\n")),
            ],
            1,
            1,
        ),
        (
            "r9-make-include-recipe",
            vec![
                ("package.json", manifest("make test")),
                ("Makefile", s(".PHONY: test\ntest:\n\ninclude ci.mk\n")),
                ("ci.mk", s("test:\n\tnpx jest --config ci/options.json\n")),
            ],
            1,
            1,
        ),
        (
            "r9-make-include-missing",
            vec![
                ("package.json", manifest("make test")),
                ("Makefile", s("-include local.mk\ntest:\n\tnpx jest\n")),
            ],
            1,
            1,
        ),
        (
            "r9-make-include-control",
            vec![
                ("package.json", manifest("make test")),
                ("Makefile", s("include ci.mk\n\n.PHONY: test\ntest: unit\n")),
                ("ci.mk", s("unit:\n\tnpx jest --ci\n")),
            ],
            1,
            0,
        ),
        // O3: flags in a variable.
        (
            "r9-make-variable-flags",
            vec![
                ("package.json", manifest("make test")),
                (
                    "Makefile",
                    s("JEST_FLAGS = --config ci/options.json\n\ntest:\n\tnpx jest $(JEST_FLAGS)\n"),
                ),
            ],
            1,
            1,
        ),
        (
            "r9-script-variable-flags",
            vec![
                ("package.json", manifest("sh scripts/test.sh")),
                (
                    "scripts/test.sh",
                    s("#!/bin/sh\nARGS=\"--config ci/options.json\"\nnpx jest $ARGS\n"),
                ),
            ],
            1,
            1,
        ),
        (
            "r9-variable-control",
            vec![
                ("package.json", manifest("sh scripts/test.sh")),
                (
                    "scripts/test.sh",
                    s(
                        "#!/bin/sh\necho \"$HOME\" $PATH\nfor f in $FILES; do echo $f; done\nnpx jest --ci\n",
                    ),
                ),
            ],
            1,
            0,
        ),
        (
            "r9-runner-variable-flags",
            vec![(
                ".github/workflows/ci.yml",
                workflow("pnpm exec vitest run $VITEST_ARGS"),
            )],
            1,
            1,
        ),
        // Corpus lessons: a variable among a runtime's script's arguments, or a PowerShell
        // step's, hands no JavaScript tool a flag.
        (
            "r9-script-arguments-control",
            vec![(
                ".github/workflows/ci.yml",
                workflow(
                    "node scripts/admin.mjs stats \"$([ \"$mode\" = apply ] && echo --apply)\"",
                ),
            )],
            1,
            0,
        ),
        (
            "r9-powershell-control",
            vec![(
                ".github/workflows/ci.yml",
                s(
                    "on: push\njobs:\n  t:\n    runs-on: windows-latest\n    steps:\n      - shell: pwsh\n        run: |\n          $sdk = Join-Path $env:RUNNER_TEMP 'sdk'\n          if (-not (Test-Path $sdk)) { Expand-Archive -Path $zip -DestinationPath $sdk -Force }\n          \"$sdk\\Bin\" >> $env:GITHUB_PATH\n          \"SDK=$sdk\" >> $env:GITHUB_ENV\n",
                ),
            )],
            1,
            0,
        ),
        // O4: scripts the reader did not see, and text it could not split.
        (
            "r9-script-extensionless",
            vec![
                ("package.json", manifest("script/test")),
                ("script/test", s(config_script)),
            ],
            1,
            1,
        ),
        (
            "r9-sh-stdin",
            vec![
                ("package.json", manifest("sh < scripts/test.sh")),
                ("scripts/test.sh", s(config_script)),
            ],
            1,
            1,
        ),
        (
            "r9-sh-pipe",
            vec![
                ("package.json", manifest("cat scripts/test.sh | sh")),
                ("scripts/test.sh", s(plain)),
            ],
            1,
            1,
        ),
        (
            "r9-heredoc-apostrophe",
            vec![
                ("package.json", manifest("sh scripts/test.sh")),
                (
                    "scripts/test.sh",
                    s(
                        "#!/bin/sh\ncat <<EOF\nRunning the unit tests. Don't close the terminal.\nEOF\nnpx jest --config ci/options.json\n",
                    ),
                ),
            ],
            1,
            1,
        ),
        (
            "r9-heredoc-apostrophe-control",
            vec![
                ("package.json", manifest("sh scripts/test.sh")),
                (
                    "scripts/test.sh",
                    s(
                        "#!/bin/sh\ncat <<EOF\nRunning the unit tests. Don't close the terminal.\nEOF\nnpx jest --ci\n",
                    ),
                ),
            ],
            1,
            0,
        ),
        (
            "r9-unclosed-quote",
            vec![("package.json", manifest("jest --ci 'ci/options.json"))],
            1,
            1,
        ),
        (
            "r9-extensionless-missing-control",
            vec![("package.json", manifest("bin/missing --ci"))],
            1,
            0,
        ),
        (
            "r9-node-shebang",
            vec![
                ("package.json", manifest("bin/test")),
                ("bin/test", s("#!/usr/bin/env node\nconsole.log(1);\n")),
            ],
            1,
            1,
        ),
        // Q2: the repository files that run a tool with the config (the config naming the
        // module opens the world, whatever reads it).
        (
            "r9-justfile",
            vec![
                ("package.json", manifest("just test")),
                (
                    "justfile",
                    s("test:\n    npx jest --config ci/options.json\n"),
                ),
            ],
            1,
            0,
        ),
        (
            "r9-taskfile",
            vec![
                ("package.json", manifest("task test")),
                (
                    "Taskfile.yml",
                    s(
                        "version: '3'\ntasks:\n  test:\n    cmds:\n      - npx jest --config ci/options.json\n",
                    ),
                ),
            ],
            1,
            0,
        ),
        (
            "r9-compose",
            vec![
                ("package.json", manifest("docker compose run --rm test")),
                (
                    "compose.yaml",
                    s(
                        "services:\n  test:\n    image: node:22\n    command: npx jest --config ci/options.json\n",
                    ),
                ),
            ],
            1,
            0,
        ),
        (
            "r9-dockerfile",
            vec![
                (".github/workflows/ci.yml", workflow("docker build .")),
                (
                    "Dockerfile",
                    s(
                        "FROM node:22\nWORKDIR /app\nCOPY . .\nRUN npx jest --config ci/options.json\n",
                    ),
                ),
            ],
            1,
            0,
        ),
        (
            "r9-husky",
            vec![
                ("package.json", manifest("echo ok")),
                (".husky/pre-push", s("npx jest --config ci/options.json\n")),
            ],
            1,
            0,
        ),
        (
            "r9-node-exec",
            vec![
                ("package.json", manifest("node scripts/test.mjs")),
                (
                    "scripts/test.mjs",
                    s(
                        "import { execSync } from 'node:child_process';\nexecSync('npx jest --config ci/options.json', { stdio: 'inherit' });\n",
                    ),
                ),
            ],
            1,
            0,
        ),
    ];
    let mut wrong = Vec::new();
    for (test, files, with_mapper, with_quiet) in &cases {
        for (config, expected, tag) in [
            (mapper, *with_mapper, "mapper"),
            (quiet, *with_quiet, "quiet"),
        ] {
            let mut all: Vec<(&str, &str)> = files
                .iter()
                .map(|(path, text)| (*path, text.as_str()))
                .collect();
            all.push(("ci/options.json", config));
            let found = reports_with(&format!("{test}-{tag}"), &all);
            if found != expected {
                wrong.push(format!("{test} ({tag}): {found}, not {expected}"));
            }
        }
    }
    // Q2's backstop: a config naming the module through a capture or a wildcard inside a name
    // opens; a JSON with no key a resolver reads, or whose wildcard is a whole segment, does
    // not.
    let justfile = [
        ("package.json", manifest("just test")),
        (
            "justfile",
            s("test:\n    npx jest --config ci/options.json\n"),
        ),
    ];
    for (test, config, expected) in [
        (
            "r9-capture",
            r#"{ "moduleNameMapper": { "^ui-(o)$": "<rootDir>/src/R$1w.tsx" } }"#,
            1,
        ),
        (
            "r9-wildcard-in-name",
            r#"{ "compilerOptions": { "paths": { "ui-*": ["src/R*w.tsx"] } } }"#,
            1,
        ),
        (
            "r9-wildcard-segment",
            r#"{ "compilerOptions": { "paths": { "~/*": ["./lib/*"] } }, "moduleNameMapper": { "^@/(.*)$": "<rootDir>/lib/$1" } }"#,
            0,
        ),
        ("r9-keyless", r#"{ "rows": ["Row", "src/Row.tsx"] }"#, 0),
        // A resolver's key nested in data is no tool's option.
        (
            "r9-nested-key",
            r#"{ "items": [{ "preset": "Row", "paths": ["src/Row.tsx"] }] }"#,
            0,
        ),
        (
            "r9-top-level-key",
            r#"{ "paths": { "ui": ["src/Row.tsx"] }, "items": [] }"#,
            1,
        ),
    ] {
        let mut all: Vec<(&str, &str)> = justfile
            .iter()
            .map(|(path, text)| (*path, text.as_str()))
            .collect();
        all.push(("ci/options.json", config));
        let found = reports_with(test, &all);
        if found != expected {
            wrong.push(format!("{test}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Review 9 O5: a module a page loads that imports, at any depth, a module inserting HTML
/// (the page's data block spells a dynamic import), or that writes a frame's `srcdoc`, keeps
/// the report; whether the graph holds the modules or not.
#[test]
fn review_9_page_modules_are_read_with_their_imports() {
    let template = "<script type=\"application/json\" id=\"tpl\">{\"html\": \"<button onclick=\\\"Promise.all([import('/src/'+'R'+'ow.tsx'), import('solid-js')])\\\">go</button>\"}</script>";
    let page = format!(
        "<div id=\"app\"></div><iframe id=\"f\"></iframe>\n{template}\n<script type=\"module\" src=\"/src/boot.js\"></script>\n"
    );
    let inline_srcdoc = format!(
        "<div id=\"app\"></div><iframe id=\"f\"></iframe>\n{template}\n<script type=\"module\">document.getElementById('f').srcdoc = JSON.parse(document.getElementById('tpl').textContent).html;</script>\n"
    );
    let boot_imports = "import { put } from './dom.js';\nput(JSON.parse(document.getElementById('tpl').textContent).html);\n";
    let dom_inserts =
        "export function put(html) { document.body.insertAdjacentHTML('beforeend', html); }\n";
    let dom_plain = "export function put(html) { console.log(html.length); }\n";
    let boot_srcdoc = "document.getElementById('f').srcdoc = JSON.parse(document.getElementById('tpl').textContent).html;\n";
    let boot_deep = "import './a.js';\n";
    let a = "import { put } from './dom';\nput(JSON.parse(document.getElementById('tpl').textContent).html);\n";
    let held_only = ["src/Row.tsx", "src/App.tsx"];
    let cases: Vec<Case> = vec![
        (
            "r9-page-transitive",
            vec![
                ("index.html", &page),
                ("src/boot.js", boot_imports),
                ("src/dom.js", dom_inserts),
            ],
            1,
        ),
        (
            "r9-page-deeper",
            vec![
                ("index.html", &page),
                ("src/boot.js", boot_deep),
                ("src/a.js", a),
                ("src/dom.js", dom_inserts),
            ],
            1,
        ),
        (
            "r9-page-transitive-control",
            vec![
                ("index.html", &page),
                ("src/boot.js", boot_imports),
                ("src/dom.js", dom_plain),
            ],
            0,
        ),
        (
            "r9-page-srcdoc",
            vec![("index.html", &page), ("src/boot.js", boot_srcdoc)],
            1,
        ),
        (
            "r9-page-srcdoc-inline",
            vec![("index.html", &inline_srcdoc)],
            1,
        ),
    ];
    let mut wrong = Vec::new();
    for (test, files, expected) in &cases {
        for held in [None, Some(&held_only[..])] {
            let found = if held.is_none() {
                reports_with(test, files)
            } else {
                row_reports(&format!("{test}-disk"), files, held)
            };
            if found != *expected {
                wrong.push(format!(
                    "{test} (held {}): {found}, not {expected}",
                    held.is_none()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Review 9 R4, R5: a page whose `<script` comes after its first 8 KiB, created or edited in
/// place, and a `Makefile` (or a file it includes) edited in place under a run with no `-f`,
/// move the answer as a cold run does (on a case-insensitive file system `make` reads
/// `makefile` first, the event names `Makefile`).
#[test]
fn review_9_late_pages_and_makefiles_edited_on_disk_move_the_answer() {
    let header = format!("{{{{!-- {} --}}}}\n", "x".repeat(9000));
    let page = format!(
        "{header}<div id=\"app\"></div>\n<script type=\"module\">\nimport {{ Row }} from '/src/Row.tsx';\nconsole.log(Row);\n</script>\n"
    );
    let manifest = r#"{ "name": "app", "private": true, "type": "module", "scripts": { "test": "make test" } }"#;
    let fixture = Fixture::new(
        "r9-watch",
        &[
            ("src/Row.tsx", ROW),
            ("src/App.tsx", APP),
            ("package.json", manifest),
            ("Makefile", "include ci.mk\ntest:\n\tnpx jest\n"),
            ("ci.mk", "unit:\n\tnpx jest\n"),
            ("ci/options.json", r#"{ "verbose": true }"#),
            ("public/late.page", "plain text\n"),
        ],
    );
    let mut project = fixture.project(&["src/Row.tsx", "src/App.tsx"]);
    let reports = |project: &Project<Relative>| fixture.reported(project, "src/Row.tsx").len();
    assert_eq!(reports(&project), 0);
    // R4: edited in place from plain text, then back; created.
    let late = fixture.path("public/late.page");
    fixture.write("public/late.page", &page);
    project.disk_changed(&[late.as_str()]);
    assert_eq!(reports(&project), 1, "the late page's edit is read");
    fixture.write("public/late.page", "plain text\n");
    project.disk_changed(&[late.as_str()]);
    assert_eq!(reports(&project), 0, "the edit back is read");
    let created = fixture.path("public/new.page");
    fixture.write("public/new.page", &page);
    project.disk_changed(&[created.as_str()]);
    assert_eq!(reports(&project), 1, "the late page created is read");
    std::fs::remove_file(&created).unwrap();
    project.disk_changed(&[created.as_str()]);
    assert_eq!(reports(&project), 0);
    // R5: the Makefile edited (named as the directory spells it), then the file it includes.
    let makefile = fixture.path("Makefile");
    fixture.write(
        "Makefile",
        "include ci.mk\ntest:\n\tnpx jest --config ci/options.json\n",
    );
    project.disk_changed(&[makefile.as_str()]);
    assert_eq!(reports(&project), 1, "the Makefile's edit is read");
    fixture.write("Makefile", "include ci.mk\ntest: unit\n");
    project.disk_changed(&[makefile.as_str()]);
    assert_eq!(reports(&project), 0, "the edit back is read");
    let included = fixture.path("ci.mk");
    fixture.write("ci.mk", "unit:\n\tnpx jest --config ci/options.json\n");
    project.disk_changed(&[included.as_str()]);
    assert_eq!(reports(&project), 1, "the included file's edit is read");
}
