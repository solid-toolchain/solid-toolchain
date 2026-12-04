//! The project store's summaries (D8 in D10): re-export resolution through the graph (chains,
//! stars, namespaces, externals, cycles), the summary-hash cutoff, and a randomized test of
//! both against a project built from scratch.

mod walks;

use std::collections::{BTreeMap, BTreeSet};

use solid_project::{
    ExportKind, FileId, ImportKind, ImportRecord, Imported, Project, RelativeResolver, Resolved,
    Summary, Target,
};

fn project(files: &[(&str, &str)]) -> Project<RelativeResolver> {
    let mut project = Project::new(RelativeResolver::default());
    project.update_many(files.iter().copied());
    project
}

fn id(project: &Project<RelativeResolver>, path: &str) -> FileId {
    project
        .graph()
        .file(path)
        .unwrap_or_else(|| panic!("no {path}"))
}

fn export(
    project: &Project<RelativeResolver>,
    path: &str,
    name: &str,
    kind: ExportKind,
) -> Resolved {
    Resolved::Export {
        file: id(project, path),
        name: name.to_owned(),
        kind,
    }
}

#[test]
fn re_export_chains() {
    let p = project(&[
        (
            "/src/button.tsx",
            "export function Button(props) { return <button />; }\nexport default function Card() { return <div />; }\nexport const size = 1;",
        ),
        (
            "/src/named.ts",
            "export { Button } from './button';\nexport { default as Card } from './button';",
        ),
        (
            "/src/star.ts",
            "export * from './named';\nexport * from './button';",
        ),
        (
            "/src/alias.ts",
            "import { Button as B } from './star';\nimport Card from './button';\nexport { B as Btn, Card as default };",
        ),
        (
            "/src/ns.ts",
            "export * as ui from './button';\nimport * as all from './star';\nexport { all };",
        ),
        (
            "/src/external.ts",
            "export { createSignal } from 'solid-js';\nexport * from 'some-pkg';\nexport { gone } from './missing';",
        ),
    ]);
    let button = || export(&p, "/src/button.tsx", "Button", ExportKind::Component);
    let card = || export(&p, "/src/button.tsx", "default", ExportKind::Component);
    assert_eq!(
        p.resolve_export(id(&p, "/src/named.ts"), "Button"),
        button()
    );
    assert_eq!(p.resolve_export(id(&p, "/src/named.ts"), "Card"), card());
    // Through stars: both stars provide `Button` from the same declaration, so it is not
    // ambiguous; a star never forwards `default`.
    assert_eq!(p.resolve_export(id(&p, "/src/star.ts"), "Button"), button());
    assert_eq!(
        p.resolve_export(id(&p, "/src/star.ts"), "size"),
        export(&p, "/src/button.tsx", "size", ExportKind::Value)
    );
    assert_eq!(
        p.resolve_export(id(&p, "/src/star.ts"), "default"),
        Resolved::Missing
    );
    assert_eq!(
        p.resolve_export(id(&p, "/src/star.ts"), "nothing"),
        Resolved::Missing
    );
    // Imported then exported, renamed, as the default.
    assert_eq!(p.resolve_export(id(&p, "/src/alias.ts"), "Btn"), button());
    assert_eq!(p.resolve_export(id(&p, "/src/alias.ts"), "default"), card());
    // Namespaces.
    assert_eq!(
        p.resolve_export(id(&p, "/src/ns.ts"), "ui"),
        Resolved::Namespace(id(&p, "/src/button.tsx"))
    );
    assert_eq!(
        p.resolve_export(id(&p, "/src/ns.ts"), "all"),
        Resolved::Namespace(id(&p, "/src/star.ts"))
    );
    // Outside the project.
    let external = id(&p, "/src/external.ts");
    assert_eq!(
        p.resolve_export(external, "createSignal"),
        Resolved::External {
            specifier: "solid-js".into(),
            name: Some("createSignal".into())
        }
    );
    assert_eq!(
        p.resolve_export(external, "anything"),
        Resolved::External {
            specifier: "some-pkg".into(),
            name: Some("anything".into())
        }
    );
    assert_eq!(
        p.resolve_export(external, "gone"),
        Resolved::Unresolved {
            specifier: "./missing".into()
        }
    );
    // The import a check asks about.
    let alias = id(&p, "/src/alias.ts");
    assert_eq!(
        p.resolve_import(alias, "./star", &Imported::Name("Button".into())),
        button()
    );
    assert_eq!(
        p.resolve_import(alias, "./button", &Imported::Name("default".into())),
        card()
    );
    // Every export of a module, stars expanded.
    let names: Vec<String> = p.exports(id(&p, "/src/star.ts")).into_keys().collect();
    assert_eq!(names, ["Button", "Card", "size"]);
}

#[test]
fn ambiguous_stars() {
    let p = project(&[
        ("/a.ts", "export const x = 1;"),
        ("/b.ts", "export function x() {}"),
        (
            "/both.ts",
            "export * from './a';\nexport * from './b';\nexport const own = 1;",
        ),
        (
            "/explicit.ts",
            "export * from './a';\nexport * from './b';\nexport { x } from './b';",
        ),
    ]);
    assert_eq!(
        p.resolve_export(id(&p, "/both.ts"), "x"),
        Resolved::Ambiguous
    );
    assert_eq!(
        p.exports(id(&p, "/both.ts")).get("x"),
        Some(&Resolved::Ambiguous)
    );
    // An explicit export wins over the stars.
    assert_eq!(
        p.resolve_export(id(&p, "/explicit.ts"), "x"),
        export(&p, "/b.ts", "x", ExportKind::Function)
    );
}

#[test]
fn re_export_cycles() {
    let p = project(&[
        (
            "/a.ts",
            "export { x } from './b';\nexport * from './b';\nexport const fromA = 1;",
        ),
        (
            "/b.ts",
            "export { x } from './a';\nexport * from './a';\nexport const fromB = createThing();",
        ),
        ("/self.ts", "export { me } from './self';"),
    ]);
    assert_eq!(p.resolve_export(id(&p, "/a.ts"), "x"), Resolved::Cycle);
    assert_eq!(p.resolve_export(id(&p, "/self.ts"), "me"), Resolved::Cycle);
    // Stars that lead back are skipped, not looped.
    assert_eq!(
        p.resolve_export(id(&p, "/a.ts"), "fromB"),
        export(&p, "/b.ts", "fromB", ExportKind::Unknown)
    );
    assert_eq!(
        p.resolve_export(id(&p, "/b.ts"), "fromA"),
        export(&p, "/a.ts", "fromA", ExportKind::Value)
    );
    assert_eq!(
        p.resolve_export(id(&p, "/a.ts"), "nothing"),
        Resolved::Missing
    );
    let names: Vec<String> = p.exports(id(&p, "/a.ts")).into_keys().collect();
    assert_eq!(names, ["fromA", "fromB", "x"]);
}

/// A module a loader outside the store supplies (an MDX page here; a `.tsrx` file is not one
/// since D11: `tests/tsrx.rs` loads it through its front end).
#[test]
fn opaque_and_frontend_supplied_modules() {
    let mut p = project(&[("/use.ts", "export { View } from './view.mdx';")]);
    p.set_module("/view.mdx", Vec::new(), None);
    let user = id(&p, "/use.ts");
    // The importer re-resolved when the new file appeared.
    assert_eq!(
        p.resolve_export(user, "View"),
        Resolved::Opaque(id(&p, "/view.mdx"))
    );
    let summary = Summary::new(
        false,
        vec![solid_project::Export {
            name: "View".into(),
            binding: solid_project::Binding::Local(ExportKind::Component),
        }],
        Vec::new(),
    );
    let update = p.set_module(
        "/view.mdx",
        vec![ImportRecord::new("./other", ImportKind::Import)],
        Some(summary),
    );
    assert!(update.dirty.contains(user), "the supplied summary changed");
    assert_eq!(
        p.resolve_export(user, "View"),
        export(&p, "/view.mdx", "View", ExportKind::Component)
    );
}

fn dirty_paths(p: &Project<RelativeResolver>, files: &[FileId]) -> Vec<String> {
    files
        .iter()
        .map(|file| p.graph().path(*file).unwrap().to_owned())
        .collect()
}

#[test]
fn cutoff_stops_propagation() {
    let mut p = project(&[
        ("/a.tsx", "export function A() { return <div>1</div>; }"),
        (
            "/b.tsx",
            "import { A } from './a';\nexport function B() { return <A />; }",
        ),
        (
            "/c.tsx",
            "import { B } from './b';\nexport function C() { return <B />; }",
        ),
    ]);
    // A body edit: only the file.
    let update = p.update("/a.tsx", "export function A() { return <div>2</div>; }");
    assert_eq!(dirty_paths(&p, &update.dirty.files), ["/a.tsx"]);
    assert_eq!(dirty_paths(&p, &update.dirty.cut), ["/a.tsx"]);
    // The same text again: nothing re-summarized, still cut.
    let update = p.update("/a.tsx", "export function A() { return <div>2</div>; }");
    assert_eq!(dirty_paths(&p, &update.dirty.files), ["/a.tsx"]);
    // An export change: the importer is rechecked, but its own summary is the same, so its
    // importers are not.
    let update = p.update(
        "/a.tsx",
        "export function A() { return <div>2</div>; }\nexport const extra = 1;",
    );
    assert_eq!(dirty_paths(&p, &update.dirty.files), ["/a.tsx", "/b.tsx"]);
    assert_eq!(dirty_paths(&p, &update.dirty.cut), ["/b.tsx"]);
    // Without the cutoff the graph would have rechecked everything.
    let all = p
        .graph()
        .dirty(&update.change.roots, solid_project::NoCutoff);
    assert_eq!(all.files.len(), 3);
    // A text that does not parse keeps the last summary: cut, with the error recorded.
    let update = p.update("/a.tsx", "export function A( {");
    assert_eq!(dirty_paths(&p, &update.dirty.files), ["/a.tsx"]);
    assert!(p.summary_error(id(&p, "/a.tsx")).is_some());
    assert!(
        p.summary(id(&p, "/a.tsx"))
            .unwrap()
            .export("extra")
            .is_some()
    );
    let update = p.update("/a.tsx", "export function A() { return <div>2</div>; }");
    assert!(p.summary_error(id(&p, "/a.tsx")).is_none());
    assert_eq!(dirty_paths(&p, &update.dirty.files), ["/a.tsx", "/b.tsx"]);
}

#[test]
fn a_body_edit_in_an_import_cycle_rechecks_only_the_file() {
    let mut p = project(&[
        (
            "/a.tsx",
            "import { B } from './b';\nexport function A() { return <B />; }",
        ),
        (
            "/b.tsx",
            "import { A } from './a';\nexport function B() { return <div>{A.name}</div>; }",
        ),
        (
            "/c.tsx",
            "import { A } from './a';\nexport function C() { return <A />; }",
        ),
    ]);
    // No summary in the cycle changed and nothing outside it did: only the edited file.
    let update = p.update(
        "/a.tsx",
        "import { B } from './b';\nexport function A() { return <B />; } // edited",
    );
    assert_eq!(dirty_paths(&p, &update.dirty.files), ["/a.tsx"]);
    assert_eq!(dirty_paths(&p, &update.dirty.cut), ["/a.tsx"]);
    // An export change: the whole cycle counts as changed, and its importer is rechecked.
    let update = p.update(
        "/a.tsx",
        "import { B } from './b';\nexport function A() { return <B />; }\nexport const x = 1;",
    );
    assert_eq!(
        dirty_paths(&p, &update.dirty.files),
        ["/a.tsx", "/b.tsx", "/c.tsx"]
    );
}

#[test]
fn cutoff_follows_re_exports() {
    let mut p = project(&[
        ("/a.ts", "export const x = 1;"),
        ("/barrel.ts", "export * from './a';"),
        ("/named.ts", "export { x } from './barrel';"),
        (
            "/use.ts",
            "import { x } from './named';\nexport const y = x;",
        ),
        ("/other.ts", "import { y } from './use';"),
    ]);
    let x = || p.resolve_export(id(&p, "/use.ts"), "y");
    assert_eq!(x(), export(&p, "/use.ts", "y", ExportKind::Unknown));
    // `x` becomes a function: the barrel and the named re-export keep their summaries, but
    // what they forward changed, so `use.ts` is rechecked; its own summary did not change, so
    // `other.ts` is not.
    let update = p.update("/a.ts", "export function x() {}");
    assert_eq!(
        dirty_paths(&p, &update.dirty.files),
        ["/a.ts", "/barrel.ts", "/named.ts", "/use.ts"]
    );
    assert_eq!(dirty_paths(&p, &update.dirty.cut), ["/use.ts"]);
    assert_eq!(
        p.resolve_export(id(&p, "/named.ts"), "x"),
        export(&p, "/a.ts", "x", ExportKind::Function)
    );
    // A body edit stops at the file even behind barrels.
    let update = p.update("/a.ts", "export function x() { return 1; }");
    assert_eq!(dirty_paths(&p, &update.dirty.files), ["/a.ts"]);
    // Removing the forwarded file: the barrel's edges change, so what it forwards did.
    let update = p.remove("/a.ts").unwrap();
    assert_eq!(
        dirty_paths(&p, &update.dirty.files),
        ["/barrel.ts", "/named.ts", "/use.ts"]
    );
    assert_eq!(
        p.resolve_export(id(&p, "/named.ts"), "x"),
        Resolved::Missing
    );
    // A plain import's edge change does not reach the importer's importers.
    let update = p.update("/a.ts", "export const x = 1;");
    assert!(update.dirty.contains(id(&p, "/use.ts")));
    assert!(!update.dirty.contains(id(&p, "/other.ts")));
}

#[test]
fn cutoff_through_a_cycle_of_forwarding_files() {
    // `a` and `b` import each other (one unit); `a` forwards `b`'s star; `c` re-exports from `a`.
    let mut p = project(&[
        ("/a.ts", "export * from './b';\nexport const fromA = 1;"),
        (
            "/b.ts",
            "import { fromA } from './a';\nexport * from './leaf';",
        ),
        ("/leaf.ts", "export const leaf = 1;"),
        ("/c.ts", "export { leaf } from './a';"),
        ("/d.ts", "import { leaf } from './c';"),
    ]);
    let update = p.update("/leaf.ts", "export function leaf() {}");
    let files = dirty_paths(&p, &update.dirty.files);
    for path in ["/leaf.ts", "/a.ts", "/b.ts", "/c.ts", "/d.ts"] {
        assert!(files.contains(&path.to_owned()), "{path} in {files:?}");
    }
    assert_eq!(
        p.resolve_export(id(&p, "/c.ts"), "leaf"),
        export(&p, "/leaf.ts", "leaf", ExportKind::Function)
    );
}

#[test]
fn rename_resummarizes_under_the_new_dialect() {
    let mut p = project(&[
        ("/a.ts", "export const A = 1;"),
        ("/use.ts", "import { A } from './a';"),
    ]);
    let update = p.rename("/a.ts", "/b.ts").unwrap();
    assert!(update.dirty.contains(id(&p, "/use.ts")));
    assert_eq!(
        p.resolve_export(id(&p, "/b.ts"), "A"),
        export(&p, "/b.ts", "A", ExportKind::Value)
    );
}

// --- Randomized ------------------------------------------------------------------------------

const NAMES: [&str; 5] = ["A", "B", "c", "d", "e"];

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

fn random_module(rng: &mut Rng, specifiers: &[&str], jsx: bool) -> String {
    let mut out = String::from("import { createSignal, createStore } from 'solid-js';\n");
    let mut used = BTreeSet::new();
    for index in 0..rng.below(5) {
        let name = NAMES[rng.below(NAMES.len())];
        let specifier = specifiers[rng.below(specifiers.len())];
        let salt = rng.below(100);
        let statement = match rng.below(9) {
            0 | 1 => {
                if !used.insert(name) {
                    continue;
                }
                let body = if jsx {
                    format!("<div>{salt}</div>")
                } else {
                    format!("{salt}")
                };
                format!("export function {name}(props) {{ return {body}; }}\n")
            }
            2 => {
                if !used.insert(name) {
                    continue;
                }
                match rng.below(6) {
                    0 => format!("export const {name} = createSignal({salt});\n"),
                    // Exported primitives: a `const` is D8's `const` line, a `let` none (its
                    // digits follow a letter, so a body edit keeps them: the summary stays).
                    3 => format!("export const {name} = \"v{salt}\";\n"),
                    4 => format!("export let {name} = \"v{salt}\";\n"),
                    1 => format!("export const [{name}] = createStore({{ v: {salt} }});\n"),
                    // An array: a value whose numbers a body edit may change (a number literal would be
                    // an exported constant, D8's `const` line: part of the summary).
                    2 => format!("export const {name} = [{salt}];\n"),
                    _ => {
                        format!("export function {name}(a, b) {{ return createSignal({salt}); }}\n")
                    }
                }
            }
            3 | 4 => {
                let imported = NAMES[rng.below(NAMES.len())];
                if !used.insert(name) {
                    continue;
                }
                format!("export {{ {imported} as {name} }} from '{specifier}';\n")
            }
            5 => format!("export * from '{specifier}';\n"),
            6 => {
                if !used.insert(name) {
                    continue;
                }
                format!("export * as {name} from '{specifier}';\n")
            }
            7 => {
                let imported = NAMES[rng.below(NAMES.len())];
                format!("import {{ {imported} as local_{index} }} from '{specifier}';\n")
            }
            _ => {
                if !used.insert("default") {
                    continue;
                }
                format!("import def from '{specifier}';\nexport default def;\n")
            }
        };
        out.push_str(&statement);
    }
    out
}

/// A body edit: every number changes, no export or kind does.
fn body_edit(source: &str, rng: &mut Rng) -> String {
    let salt = rng.below(1000).to_string();
    let mut out = String::new();
    let mut previous = ' ';
    let mut in_number = false;
    for char in source.chars() {
        if char.is_ascii_digit() && (in_number || !(previous.is_alphanumeric() || previous == '_'))
        {
            if !in_number {
                out.push_str(&salt);
            }
            in_number = true;
        } else {
            in_number = false;
            out.push(char);
        }
        previous = char;
    }
    out
}

type View = BTreeMap<String, (String, Option<BTreeMap<String, String>>)>;

/// What a file can read of other files: for each specifier, its target and that target's
/// resolved exports (by path, so two projects compare).
fn view(p: &Project<RelativeResolver>, file: FileId) -> View {
    p.graph()
        .imports(file)
        .map(|(record, target)| {
            let resolved = match target {
                Target::File(target) => (
                    p.graph().path(target).unwrap().to_owned(),
                    Some(exports_by_path(p, target)),
                ),
                other => (format!("{other:?}"), None),
            };
            (format!("{}:{:?}", record.specifier, record.kind), resolved)
        })
        .collect()
}

fn exports_by_path(p: &Project<RelativeResolver>, file: FileId) -> BTreeMap<String, String> {
    p.exports(file)
        .into_iter()
        .map(|(name, resolved)| (name, describe(p, &resolved)))
        .collect()
}

fn describe(p: &Project<RelativeResolver>, resolved: &Resolved) -> String {
    let path = |file: &FileId| p.graph().path(*file).unwrap().to_owned();
    match resolved {
        Resolved::Export { file, name, kind } => format!("{}#{name}:{kind:?}", path(file)),
        Resolved::Namespace(file) => format!("ns {}", path(file)),
        Resolved::Opaque(file) => format!("opaque {}", path(file)),
        other => format!("{other:?}"),
    }
}

#[test]
fn incremental_summaries_equal_from_scratch_and_the_cutoff_is_sound() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let paths: Vec<String> = ["/src", "/src/ui", "/lib"]
        .iter()
        .flat_map(|dir| ["a.ts", "b.tsx", "index.ts", "c.tsx"].map(|file| format!("{dir}/{file}")))
        .collect();
    let specifiers = [
        "./a",
        "./b",
        "./c",
        ".",
        "./ui",
        "../lib/a",
        "../src/b",
        "..",
        "../ui/c",
        "/lib",
        "/src/ui/b",
        "pkg",
    ];
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    let mut p = Project::new(RelativeResolver::default());
    let (mut cut_total, mut uncut_total) = (0, 0);
    for step in 0..2_000 {
        let before: BTreeMap<String, View> = sources
            .keys()
            .map(|path| (path.clone(), view(&p, p.graph().file(path).unwrap())))
            .collect();
        let mut edited: Option<String> = None;
        let mut body_only = false;
        let update = match rng.below(12) {
            0 if !sources.is_empty() => {
                let path = sources
                    .keys()
                    .nth(rng.below(sources.len()))
                    .unwrap()
                    .clone();
                sources.remove(&path);
                p.remove(&path).unwrap()
            }
            1 if !sources.is_empty() => {
                let from = sources
                    .keys()
                    .nth(rng.below(sources.len()))
                    .unwrap()
                    .clone();
                let to = paths[rng.below(paths.len())].clone();
                if from == to || from.ends_with(".tsx") != to.ends_with(".tsx") {
                    continue;
                }
                let source = sources.remove(&from).unwrap();
                sources.insert(to.clone(), source);
                edited = Some(to.clone());
                p.rename(&from, &to).unwrap()
            }
            2..=6 if !sources.is_empty() => {
                let path = sources
                    .keys()
                    .nth(rng.below(sources.len()))
                    .unwrap()
                    .clone();
                let source = body_edit(&sources[&path], &mut rng);
                body_only = true;
                let update = p.update(&path, &source);
                sources.insert(path.clone(), source);
                edited = Some(path);
                update
            }
            _ => {
                let path = paths[rng.below(paths.len())].clone();
                let source = random_module(&mut rng, &specifiers, path.ends_with(".tsx"));
                let update = p.update(&path, &source);
                sources.insert(path.clone(), source);
                edited = Some(path);
                update
            }
        };
        let full = p
            .graph()
            .dirty(&update.change.roots, solid_project::NoCutoff);
        if body_only {
            // A body edit stops at the file (with its import cycle, decided as one unit),
            // however many files import it.
            assert_eq!(update.dirty.cut, update.dirty.files, "step {step}");
            cut_total += update.dirty.files.len();
            uncut_total += full.files.len();
        }
        let dirty: BTreeSet<FileId> = update.dirty.files.iter().copied().collect();
        assert!(dirty.iter().all(|file| full.contains(*file)), "step {step}");
        // The eager walk, given the answers the store's cutoff gave (a file changed when it is
        // dirty and not cut), makes the same files dirty and cut; the store's order is
        // dependencies first.
        let cut: BTreeSet<FileId> = update.dirty.cut.iter().copied().collect();
        let eager = p.graph().dirty_eager(&update.change.roots, |file: FileId| {
            dirty.contains(&file) && !cut.contains(&file)
        });
        assert_eq!(
            eager.files.iter().copied().collect::<BTreeSet<_>>(),
            dirty,
            "step {step}"
        );
        assert_eq!(
            eager.cut.iter().copied().collect::<BTreeSet<_>>(),
            cut,
            "step {step}"
        );
        assert_eq!(update.dirty.files.len(), dirty.len(), "step {step}");
        walks::dependencies_first(p.graph(), &update.dirty.files, &format!("step {step}"));

        // The store equals a project built from scratch.
        let fresh = project(
            &sources
                .iter()
                .map(|(path, source)| (path.as_str(), source.as_str()))
                .collect::<Vec<_>>(),
        );
        for (path, source) in &sources {
            let file = p.graph().file(path).unwrap();
            let fresh_file = fresh.graph().file(path).unwrap();
            let summary = p.summary(file).unwrap();
            assert_eq!(
                summary,
                &solid_summary::summarize(source, path).unwrap(),
                "step {step} {path}"
            );
            assert_eq!(summary, fresh.summary(fresh_file).unwrap());
            assert_eq!(
                exports_by_path(&p, file),
                exports_by_path(&fresh, fresh_file),
                "step {step} {path}"
            );
            // Soundness of the cutoff: a file whose view of other files changed is dirty
            // (an edited file is a root).
            if Some(path) != edited.as_ref()
                && let Some(old) = before.get(path)
                && *old != view(&p, file)
            {
                assert!(
                    dirty.contains(&file),
                    "step {step}: {path}'s view changed but it is not dirty\n{source}"
                );
            }
        }
    }
    // The body edits had importers to skip (cycles in this small, dense graph keep many).
    assert!(
        cut_total < uncut_total,
        "{cut_total} dirty with the cutoff, {uncut_total} without"
    );
}

/// The walk the query replaced (sol-pr34 3), kept as the reference for what it answers: it
/// follows every path, keeping only the path it is on, so it answers a module once per path to
/// it (2^n times through n levels of two stars).
fn resolve_by_path(
    p: &Project<RelativeResolver>,
    file: FileId,
    name: &str,
    stack: &mut Vec<(FileId, String)>,
) -> Resolved {
    use solid_project::Binding;
    let target =
        |file: FileId, specifier: &str| solid_project::query::target(p.graph(), file, specifier);
    if stack.iter().any(|(f, n)| *f == file && n == name) {
        return Resolved::Cycle;
    }
    let Some(summary) = p.summary(file) else {
        return Resolved::Opaque(file);
    };
    if let Some(export) = summary.export(name) {
        return match &export.binding {
            Binding::Local(kind) => Resolved::Export {
                file,
                name: name.to_owned(),
                kind: *kind,
            },
            Binding::ReExport {
                specifier,
                imported,
            } => match (target(file, specifier), imported) {
                (Target::File(next), Imported::Namespace) => Resolved::Namespace(next),
                (Target::File(next), Imported::Name(imported)) => {
                    stack.push((file, name.to_owned()));
                    let resolved = resolve_by_path(p, next, imported, stack);
                    stack.pop();
                    resolved
                }
                (Target::External, imported) => Resolved::External {
                    specifier: specifier.clone(),
                    name: match imported {
                        Imported::Name(name) => Some(name.clone()),
                        Imported::Namespace => None,
                    },
                },
                (Target::Unresolved, _) => Resolved::Unresolved {
                    specifier: specifier.clone(),
                },
            },
        };
    }
    if name == "default" || summary.stars().is_empty() {
        return Resolved::Missing;
    }
    stack.push((file, name.to_owned()));
    let mut found: Option<Resolved> = None;
    let mut ambiguous = false;
    let mut external: Option<&str> = None;
    let mut opaque: Option<FileId> = None;
    for star in summary.stars() {
        match target(file, star) {
            Target::File(next) => {
                if stack.iter().any(|(f, n)| *f == next && n == name) {
                    continue;
                }
                match resolve_by_path(p, next, name, stack) {
                    Resolved::Missing | Resolved::Cycle => {}
                    Resolved::Opaque(file) => {
                        opaque.get_or_insert(file);
                    }
                    Resolved::Ambiguous => ambiguous = true,
                    resolved => match &found {
                        Some(previous) if *previous != resolved => ambiguous = true,
                        Some(_) => {}
                        None => found = Some(resolved),
                    },
                }
            }
            Target::External => {
                external.get_or_insert(star);
            }
            Target::Unresolved => {}
        }
    }
    stack.pop();
    if ambiguous {
        return Resolved::Ambiguous;
    }
    if let Some(found) = found {
        return found;
    }
    if let Some(file) = opaque {
        return Resolved::Opaque(file);
    }
    match external {
        Some(specifier) => Resolved::External {
            specifier: specifier.to_owned(),
            name: Some(name.to_owned()),
        },
        None => Resolved::Missing,
    }
}

/// The query answers what the path walk answers, on random graphs with no cycle (re-exports
/// only to later modules): declarations, re-exports by name and renamed, namespaces, stars
/// (shared, ambiguous, to external and missing modules, to a module with no summary), for every
/// module and name, and for `exports`.
#[test]
fn the_query_answers_what_the_path_walk_answers() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % bound as u64) as usize
    };
    const NAMES: [&str; 5] = ["a", "b", "c", "d", "default"];
    for round in 0..300 {
        let modules = 2 + random(9);
        let mut files: Vec<(String, String)> = Vec::new();
        for module in 0..modules {
            let mut text = String::new();
            let mut taken: Vec<&str> = Vec::new();
            for _ in 0..random(5) {
                let later = module + 1 + random(modules - module);
                let target = match random(8) {
                    0 => "solid-js".to_owned(),
                    1 => "./missing".to_owned(),
                    _ if later < modules => format!("./m{later}"),
                    _ => continue,
                };
                let name = NAMES[random(NAMES.len())];
                match random(6) {
                    0 | 1 => text.push_str(&format!("export * from \"{target}\";\n")),
                    2 if !taken.contains(&name) && name != "default" => {
                        taken.push(name);
                        text.push_str(&format!("export const {name} = {module};\n"));
                    }
                    3 if !taken.contains(&name) => {
                        taken.push(name);
                        let from = NAMES[random(NAMES.len())];
                        text.push_str(&format!(
                            "export {{ {from} as {name} }} from \"{target}\";\n"
                        ));
                    }
                    4 if !taken.contains(&name) && name != "default" => {
                        taken.push(name);
                        text.push_str(&format!("export * as {name} from \"{target}\";\n"));
                    }
                    _ => {}
                }
            }
            files.push((format!("/m{module}.ts"), text));
        }
        let mut p = Project::new(RelativeResolver::default());
        p.update_many(
            files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        // One module some stars lead to has no summary.
        if round % 4 == 0 {
            let opaque = format!("/m{}.ts", modules - 1);
            p.set_module(&opaque, Vec::new(), None);
        }
        for module in 0..modules {
            let file = id(&p, &format!("/m{module}.ts"));
            let mut listed = BTreeMap::new();
            for name in NAMES {
                let expected = resolve_by_path(&p, file, name, &mut Vec::new());
                assert_eq!(
                    p.resolve_export(file, name),
                    expected,
                    "round {round}, m{module}.{name}\n{files:#?}"
                );
                if expected != Resolved::Missing
                    && (p.summary(file).is_some_and(|s| s.export(name).is_some())
                        || name != "default")
                {
                    listed.insert(name.to_owned(), expected);
                }
            }
            // `exports` lists the names a module or its stars declare; each as the query
            // answers it.
            for (name, resolved) in p.exports(file) {
                assert_eq!(
                    listed.get(&name),
                    Some(&resolved),
                    "round {round}, m{module}.{name}"
                );
            }
        }
    }
}

/// sol-pr34 3: each (module, name) is answered once. Two modules per level, each with a star to
/// both of the next (2^levels paths: the path walk above would not finish 64 levels), and a
/// chain deeper than any stack a recursive walk could use; with cycles too (every level also
/// stars the first).
#[test]
fn the_query_is_linear_in_the_modules_it_reaches() {
    let ladder = |levels: usize, cyclic: bool| {
        let mut files: Vec<(String, String)> = Vec::new();
        for level in 0..levels {
            let mut text = format!(
                "export * from './a{}';\nexport * from './b{}';\n",
                level + 1,
                level + 1
            );
            if cyclic {
                text.push_str("export * from './a0';\n");
            }
            files.push((format!("/a{level}.ts"), text.clone()));
            files.push((format!("/b{level}.ts"), text));
        }
        files.push((
            format!("/a{levels}.ts"),
            "export const deep = 1;".to_owned(),
        ));
        files.push((
            format!("/b{levels}.ts"),
            "export const other = 1;".to_owned(),
        ));
        let mut p = Project::new(RelativeResolver::default());
        p.update_many(
            files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        p
    };
    for cyclic in [false, true] {
        let p = ladder(64, cyclic);
        assert_eq!(
            p.resolve_export(id(&p, "/a0.ts"), "deep"),
            export(&p, "/a64.ts", "deep", ExportKind::Value),
            "cyclic: {cyclic}"
        );
        assert_eq!(
            p.resolve_export(id(&p, "/a0.ts"), "nothing"),
            Resolved::Missing
        );
        assert_eq!(p.exports(id(&p, "/b0.ts")).len(), 2);
    }
    // 20,000 modules deep, by star and by name.
    const DEPTH: usize = 20_000;
    let mut files: Vec<(String, String)> = (0..DEPTH)
        .map(|level| {
            (
                format!("/c{level}.ts"),
                format!(
                    "export * from './c{}';\nexport {{ n{} as n{level} }} from './c{}';\n",
                    level + 1,
                    level + 1,
                    level + 1
                ),
            )
        })
        .collect();
    files.push((
        format!("/c{DEPTH}.ts"),
        format!("export const deep = 1;\nexport const n{DEPTH} = 2;"),
    ));
    let mut p = Project::new(RelativeResolver::default());
    p.update_many(
        files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let leaf = format!("/c{DEPTH}.ts");
    assert_eq!(
        p.resolve_export(id(&p, "/c0.ts"), "deep"),
        export(&p, &leaf, "deep", ExportKind::Value)
    );
    assert_eq!(
        p.resolve_export(id(&p, "/c0.ts"), "n0"),
        export(&p, &leaf, &format!("n{DEPTH}"), ExportKind::Value)
    );
}
