//! Ruling UC's project side (`query::ConstantQuery::provided_hook`): an import of a context
//! hook the host summarizes, whose contexts some module of the project provides, answers
//! `Fact::Hook`; and `solid/no-single-arg-create-effect`, which opts in, reports a call after
//! the hook's on an exported component's render path. An edit that adds or removes the provider
//! anywhere re-asks the importers that asked (`Project::propagate`'s `hook_readers`).
//! `solid_equiv`'s `context_hooks` runs the shapes under Vite.

use std::collections::BTreeMap;

use solid_project::query::{ConstantQuery, hook_key};
use solid_project::{Checks, FileId, Project, RelativeResolver};
use solid_summary::Fact;

/// Relative imports, JavaScript no program checks, and the files the project does not hold
/// (`package.json`, `index.html`), by path.
struct Disk(BTreeMap<String, String>);

impl solid_project::Resolver for Disk {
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

    fn exists_beyond_project(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }

    fn read_beyond_project(&self, path: &str) -> Option<String> {
        self.0.get(path).cloned()
    }

    /// A minimal reading of the scripts (the real one is `solid_resolve`'s, tested there and
    /// through the command line): Vite runs here when some script's words hold `vite` and none
    /// moves it (`cd`, `--root`, `--config`).
    fn vite_runs(&self, directory: &str) -> solid_project::ViteRuns {
        let Some(manifest) = self.0.get(&format!("{directory}/package.json")) else {
            return solid_project::ViteRuns::Unknown;
        };
        let manifest: serde_json::Value = serde_json::from_str(manifest).unwrap();
        let scripts: Vec<&str> = manifest["scripts"]
            .as_object()
            .map(|scripts| {
                scripts
                    .values()
                    .filter_map(|script| script.as_str())
                    .collect()
            })
            .unwrap_or_default();
        if scripts.iter().any(|script| {
            script.contains("cd ") || script.contains("--root") || script.contains("--config")
        }) || !scripts
            .iter()
            .any(|script| script.split_whitespace().any(|word| word == "vite"))
        {
            return solid_project::ViteRuns::Unknown;
        }
        solid_project::ViteRuns::Here {
            ssr: scripts.iter().any(|script| script.contains("--ssr")),
        }
    }
}

const EFFECT: &str = "solid/no-single-arg-create-effect";

const SPA_CONFIG: &str =
    "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };\n";
const SPA_PACKAGE: &str = r#"{ "scripts": { "dev": "vite", "build": "vite build" }, "dependencies": { "solid-js": "2.0.4" } }"#;
const HTML: &str = r#"<!doctype html><html><body><div id="app"></div>
<script type="module" src="/src/index.jsx"></script></body></html>"#;

const HOOK: &str = "// @ts-nocheck
import { createContext, useContext } from 'solid-js';
export const DialogContext = createContext();
export function useDialog() {
  const context = useContext(DialogContext);
  if (context === undefined) throw new Error('useDialog outside <Dialog>');
  return context;
}
export function useNever() { return useContext(OtherContext); }
const OtherContext = createContext();";
const PROVIDER: &str = "// @ts-nocheck
import { DialogContext } from './dialog.jsx';
export function Dialog(props) { return <DialogContext value={{ open: true }}>{props.children}</DialogContext>; }";
const CONTENT: &str = "// @ts-nocheck
import { createEffect } from 'solid-js';
import { useDialog } from './dialog.jsx';
export function Content() { useDialog(); createEffect(() => 1); return <p />; }";
const INDEX: &str = "// @ts-nocheck
import { render } from '@solidjs/web';
import { Dialog } from './Dialog.jsx';
import { Content } from './Content.jsx';
render(() => <Dialog><Content /></Dialog>, document.getElementById('app'));";

fn files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("/spa/vite.config.js", SPA_CONFIG),
        ("/spa/src/dialog.jsx", HOOK),
        ("/spa/src/Dialog.jsx", PROVIDER),
        ("/spa/src/Content.jsx", CONTENT),
        ("/spa/src/index.jsx", INDEX),
    ]
}

fn spa(files: &[(&str, &str)]) -> Project<Disk> {
    let disk = Disk(
        [
            ("/spa/package.json", SPA_PACKAGE),
            ("/spa/index.html", HTML),
        ]
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect(),
    );
    // The compile Vite's config makes (`RenderConfig::vite_env` among it).
    let read = solid_project::builds::compile::compile("/spa/vite.config.js", SPA_CONFIG)
        .expect("a config the reader reads");
    let checks = Checks {
        render: read.render,
        ..Checks::default()
    };
    let mut project = Project::with_checks(disk, checks);
    project.update_many(files.iter().copied());
    project
}

fn id(project: &Project<Disk>, path: &str) -> FileId {
    project
        .graph()
        .file(path)
        .unwrap_or_else(|| panic!("no {path}"))
}

fn reported(project: &Project<Disk>, path: &str) -> Vec<String> {
    let file = id(project, path);
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .into_iter()
        .filter(|diagnostic| diagnostic.code == EFFECT)
        .map(|diagnostic| {
            text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
        })
        .collect()
}

fn hook(project: &Project<Disk>, importer: &str, specifier: &str, name: &str) -> bool {
    let importer = id(project, importer);
    match ConstantQuery::new(project.graph(), project).fact(importer, specifier, &hook_key(name)) {
        Some(Fact::Hook) => true,
        None => false,
        Some(other) => panic!("{other:?}"),
    }
}

#[test]
fn the_query() {
    let project = spa(&files());
    let content = "/spa/src/Content.jsx";
    assert!(hook(&project, content, "./dialog.jsx", "useDialog"));
    // A context no module provides; a name that is no hook; a missing export.
    assert!(!hook(&project, content, "./dialog.jsx", "useNever"));
    assert!(!hook(&project, content, "./dialog.jsx", "DialogContext"));
    assert!(!hook(&project, content, "./dialog.jsx", "missing"));
    // Through a barrel, and renamed there.
    let mut barrel = files();
    barrel.push((
        "/spa/src/barrel.js",
        "export * from './dialog.jsx';\nexport { useDialog as useIt } from './dialog.jsx';",
    ));
    let through_barrel = CONTENT.replace("./dialog.jsx", "./barrel.js");
    barrel[3] = ("/spa/src/Content.jsx", &through_barrel);
    let project = spa(&barrel);
    assert!(hook(&project, content, "./barrel.js", "useDialog"));
    assert!(hook(&project, content, "./barrel.js", "useIt"));
    // The importer in a cycle with the hook's module: no answer.
    let mut cycle = files();
    cycle[1] = ("/spa/src/dialog.jsx", "// @ts-nocheck
import './Content.jsx';
import { createContext, useContext } from 'solid-js';
export const DialogContext = createContext();
export function useDialog() { const c = useContext(DialogContext); if (c === undefined) throw new Error('x'); return c; }");
    assert!(!hook(&spa(&cycle), content, "./dialog.jsx", "useDialog"));
    // A CommonJS hook module: no answer.
    let mut cjs = files();
    cjs[1] = ("/spa/src/dialog.jsx", "// @ts-nocheck
import { createContext, useContext } from 'solid-js';
export const DialogContext = createContext();
export function useDialog() { const c = useContext(DialogContext); if (c === undefined) throw new Error('x'); return c; }
module.exports.x = 1;");
    assert!(!hook(&spa(&cjs), content, "./dialog.jsx", "useDialog"));
    // The provider given `undefined`: no provider.
    let mut undefined = files();
    undefined[2] = ("/spa/src/Dialog.jsx", "// @ts-nocheck
import { DialogContext } from './dialog.jsx';
export function Dialog(props) { return <DialogContext value={undefined}>{props.children}</DialogContext>; }");
    assert!(!hook(
        &spa(&undefined),
        content,
        "./dialog.jsx",
        "useDialog"
    ));
    // A provider through a barrel's re-export.
    let mut through = files();
    through.push(("/spa/src/barrel.js", "export * from './dialog.jsx';"));
    through[2] = ("/spa/src/Dialog.jsx", "// @ts-nocheck
import { DialogContext } from './barrel.js';
export function Dialog(props) { return <DialogContext value={1}>{props.children}</DialogContext>; }");
    assert!(hook(&spa(&through), content, "./dialog.jsx", "useDialog"));
}

#[test]
fn the_reader_and_edits_elsewhere() {
    let mut project = spa(&files());
    let content = "/spa/src/Content.jsx";
    assert_eq!(reported(&project, content), ["createEffect(() => 1)"]);
    // The provider removed in another module: the importer is asked again.
    project.update(
        "/spa/src/Dialog.jsx",
        "// @ts-nocheck\nexport function Dialog(props) { return props.children; }",
    );
    assert!(reported(&project, content).is_empty());
    // Back, in a new module.
    project.update(
        "/spa/src/Other.jsx",
        "// @ts-nocheck\nimport { DialogContext } from './dialog.jsx';\nexport const P = () => <DialogContext value={2}><i /></DialogContext>;",
    );
    assert_eq!(reported(&project, content), ["createEffect(() => 1)"]);
    // And gone again with the module.
    project.remove("/spa/src/Other.jsx");
    assert!(reported(&project, content).is_empty());
    // The hook's own module edited to a hook that reads a getter first: no longer one.
    let mut project = spa(&files());
    project.update(
        "/spa/src/dialog.jsx",
        "// @ts-nocheck
import { createContext, useContext } from 'solid-js';
export const DialogContext = createContext();
export function useDialog() { const c = useContext(DialogContext); if (c === undefined) throw new Error('x'); return c.value; }",
    );
    assert!(reported(&project, content).is_empty());
}
