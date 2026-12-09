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
    fn reported(&self, project: &Project<Relative>, relative: &str) -> Vec<String> {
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
                "import { join } from 'node:path';\nexport const load = (n: string) => import(join('/m', n, `${n}.contract.ts`));\n",
            )],
        ),
        (
            "named-const",
            vec![(
                "src/load.ts",
                "const url = '/src/state.ts';\nexport const load = () => import(url);\n",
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
