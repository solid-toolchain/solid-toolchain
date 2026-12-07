//! The module graph: scanning, resolution, edge diffs, cycles, deletion, rename, the dirty
//! set and its cutoff hook.

mod walks;

use solid_project::{
    Change, EdgeDiff, FileId, ImportKind, ImportRecord, Lookup, ModuleGraph, NoCutoff,
    RelativeResolver, Resolution, Target, scan_imports,
};

fn graph() -> ModuleGraph<RelativeResolver> {
    ModuleGraph::new(RelativeResolver::default())
}

fn id(graph: &ModuleGraph<impl solid_project::Resolver>, path: &str) -> FileId {
    graph.file(path).unwrap_or_else(|| panic!("no file {path}"))
}

fn ids(graph: &ModuleGraph<impl solid_project::Resolver>, paths: &[&str]) -> Vec<FileId> {
    let mut ids: Vec<FileId> = paths.iter().map(|path| id(graph, path)).collect();
    ids.sort_unstable();
    ids
}

fn sorted(mut files: Vec<FileId>) -> Vec<FileId> {
    files.sort_unstable();
    files
}

fn dirty_of(graph: &ModuleGraph<RelativeResolver>, change: &Change) -> Vec<FileId> {
    sorted(graph.dirty(&change.roots, NoCutoff).files)
}

#[test]
fn scans_every_specifier_kind() {
    let allocator = oxc_allocator::Allocator::default();
    let source = r#"
        import a from "./a";
        import "./side";
        import type { T } from "./types";
        import { type U, v } from "./mixed";
        export { b } from "./b";
        export * from "./c";
        export * as d from "./d";
        export type { E } from "./e";
        import fs = require("node:fs");
        export const lazy = () => import("./lazy");
        const page = import(`./page`);
        const dynamic = import(name);
        const element = <div>{import("./in-jsx")}</div>;
    "#;
    let records = scan_imports(&allocator, "/src/x.tsx", source).unwrap();
    let got: Vec<(&str, ImportKind)> = records
        .iter()
        .map(|record| (record.specifier.as_str(), record.kind))
        .collect();
    assert_eq!(
        got,
        vec![
            ("./a", ImportKind::Import),
            ("./side", ImportKind::Import),
            ("./types", ImportKind::TypeOnly),
            ("./mixed", ImportKind::Import),
            ("./b", ImportKind::ReExport),
            ("./c", ImportKind::ReExport),
            ("./d", ImportKind::ReExport),
            ("./e", ImportKind::TypeOnly),
            ("node:fs", ImportKind::Import),
            ("./lazy", ImportKind::Dynamic),
            ("./page", ImportKind::Dynamic),
            ("./in-jsx", ImportKind::Dynamic),
        ]
    );
    let first = &records[0];
    assert_eq!(
        &source[first.span.start as usize..first.span.end as usize],
        "\"./a\""
    );
    assert!(scan_imports(&allocator, "/src/x.tsrx", "").is_err());
}

/// The byte scan gating the walk for dynamic imports skips the top-level import declarations
/// (no `import(…)` sits in one): a dynamic import before, between or after them is found, a
/// comment or a line break before its parenthesis too; a comment in a declaration is no gate.
#[test]
fn finds_dynamic_imports_around_declarations() {
    let allocator = oxc_allocator::Allocator::default();
    let dynamic = |source: &str| -> Vec<String> {
        scan_imports(&allocator, "/src/x.tsx", source)
            .unwrap()
            .into_iter()
            .filter(|record| record.kind == ImportKind::Dynamic)
            .map(|record| record.specifier)
            .collect()
    };
    for (source, found) in [
        (
            "const a = import(\"./a\");\nimport b from \"./b\";\n",
            &["./a"][..],
        ),
        (
            "import a from \"./a\";\nconst b = import(\"./b\");\nimport c from \"./c\";\n",
            &["./b"],
        ),
        (
            "import a from \"./a\";\nimport c from \"./c\";\nconst b = import(\"./b\");\n",
            &["./b"],
        ),
        (
            "import a from \"./a\";\nconst b = import /* c */ (\"./b\");\n",
            &["./b"],
        ),
        (
            "import a from \"./a\";\nconst b = import\n  (\"./b\");\n",
            &["./b"],
        ),
        (
            "import a from \"./a\"; const b = import(\"./b\"); import c from \"./c\";",
            &["./b"],
        ),
        (
            "import /* c */ a from \"./a\";\nimport(\"./b\");\n",
            &["./b"],
        ),
        (
            "import /* c */ a from \"./a\";\nimport \"./import(\";\n",
            &[],
        ),
        ("import a from \"./a\";\n", &[]),
    ] {
        assert_eq!(dynamic(source), found, "{source}");
    }
}

#[test]
fn resolves_relative_specifiers() {
    let mut graph = graph();
    for path in [
        "/src/a.tsx",
        "/src/b.ts",
        "/src/dir/index.ts",
        "/src/js.ts",
        "/src/exact.css",
        "/lib/up.js",
    ] {
        graph.update(path, "");
    }
    graph.update(
        "/src/main.tsx",
        r#"
        import "./a"; import "./b.ts"; import "./dir"; import "./js.js"; import "./exact.css";
        import "../lib/up"; import "/src/a"; import "solid-js"; import "./missing";
        "#,
    );
    let main = id(&graph, "/src/main.tsx");
    let targets: Vec<(String, Target)> = graph
        .imports(main)
        .map(|(record, target)| (record.specifier.clone(), target))
        .collect();
    let file = |path| Target::File(id(&graph, path));
    assert_eq!(
        targets,
        vec![
            ("./a".into(), file("/src/a.tsx")),
            ("./b.ts".into(), file("/src/b.ts")),
            ("./dir".into(), file("/src/dir/index.ts")),
            ("./js.js".into(), file("/src/js.ts")),
            ("./exact.css".into(), file("/src/exact.css")),
            ("../lib/up".into(), file("/lib/up.js")),
            ("/src/a".into(), file("/src/a.tsx")),
            ("solid-js".into(), Target::External),
            ("./missing".into(), Target::Unresolved),
        ]
    );
    assert_eq!(
        graph.dependencies(main),
        ids(
            &graph,
            &[
                "/src/a.tsx",
                "/src/b.ts",
                "/src/dir/index.ts",
                "/src/js.ts",
                "/src/exact.css",
                "/lib/up.js"
            ]
        )
    );
    assert_eq!(graph.importers(id(&graph, "/src/a.tsx")), &[main]);
}

#[test]
fn diffs_edges_on_edit() {
    let mut graph = graph();
    graph.update("/a.ts", "");
    graph.update("/b.ts", "");
    graph.update("/c.ts", "");
    let (a, b, c) = (
        id(&graph, "/a.ts"),
        id(&graph, "/b.ts"),
        id(&graph, "/c.ts"),
    );

    let change = graph.update("/main.ts", "import './a'; import './b';");
    let main = id(&graph, "/main.ts");
    assert_eq!(change.roots, vec![main]);
    assert_eq!(
        change.edges,
        vec![EdgeDiff {
            importer: main,
            added: vec![a, b],
            removed: vec![],
        }]
    );

    // A body edit (and moved spans) changes no edge and resolves nothing.
    let change = graph.update("/main.ts", "\n\nimport './a'; import './b'; let x = 1;");
    assert_eq!(change.roots, vec![main]);
    assert!(change.edges.is_empty());

    // Replace b with c, import a twice: one edge.
    let change = graph.update("/main.ts", "import './a'; import './c'; import('./a.ts');");
    assert_eq!(
        change.edges,
        vec![EdgeDiff {
            importer: main,
            added: vec![c],
            removed: vec![b],
        }]
    );
    assert_eq!(graph.dependencies(main), &[a, c]);
    assert!(graph.importers(b).is_empty());
    assert_eq!(graph.importers(c), &[main]);

    // A specifier change that resolves to the same file: no edge change.
    let change = graph.update("/main.ts", "import './a.ts'; import './c';");
    assert!(change.edges.is_empty());
}

#[test]
fn keeps_edges_when_a_file_stops_parsing() {
    let mut graph = graph();
    graph.update("/a.ts", "");
    graph.update("/main.ts", "import './a';");
    let main = id(&graph, "/main.ts");
    let change = graph.update("/main.ts", "import './a'; const = ;");
    assert_eq!(change.roots, vec![main]);
    assert!(change.edges.is_empty());
    assert!(graph.error(main).is_some());
    assert_eq!(graph.dependencies(main), &[id(&graph, "/a.ts")]);
    graph.update("/main.ts", "import './a';");
    assert!(graph.error(main).is_none());
}

#[test]
fn a_new_file_resolves_its_waiting_importers() {
    let mut graph = graph();
    graph.update("/main.ts", "import './util'; import './dir';");
    let main = id(&graph, "/main.ts");
    assert!(graph.dependencies(main).is_empty());

    let change = graph.update("/util.ts", "");
    let util = id(&graph, "/util.ts");
    assert_eq!(change.roots, vec![util, main]);
    assert_eq!(
        change.edges,
        vec![EdgeDiff {
            importer: main,
            added: vec![util],
            removed: vec![],
        }]
    );

    // A file earlier in the resolution order (`.tsx` before `.ts`) takes over the import.
    let change = graph.update("/util.tsx", "");
    let util_tsx = id(&graph, "/util.tsx");
    assert_eq!(change.roots, vec![util_tsx, main]);
    assert_eq!(
        change.edges,
        vec![EdgeDiff {
            importer: main,
            added: vec![util_tsx],
            removed: vec![util],
        }]
    );
    assert_eq!(graph.dependencies(main), &[util_tsx]);
    // One later in the order does not.
    let change = graph.update("/util.js", "");
    assert!(change.edges.is_empty());

    // An unrelated new file touches nobody.
    let change = graph.update("/other.ts", "");
    assert_eq!(change.roots, vec![id(&graph, "/other.ts")]);
    assert!(change.edges.is_empty());

    graph.update("/dir/index.jsx", "");
    assert_eq!(graph.dependencies(main).len(), 2);
}

#[test]
fn deletion_reresolves_importers() {
    let mut graph = graph();
    graph.update("/util.ts", "import './leaf';");
    graph.update("/util.js", "");
    graph.update("/leaf.ts", "");
    graph.update("/main.ts", "import './util';");
    graph.update("/other.ts", "import './util.ts';");
    let (util, util_js, leaf, main, other) = (
        id(&graph, "/util.ts"),
        id(&graph, "/util.js"),
        id(&graph, "/leaf.ts"),
        id(&graph, "/main.ts"),
        id(&graph, "/other.ts"),
    );
    assert_eq!(graph.importers(util), &[main, other]);

    let change = graph.remove("/util.ts").unwrap();
    assert_eq!(change.removed, Some(util));
    // `./util` falls through to util.js; `./util.ts` resolves to nothing.
    assert_eq!(change.roots, vec![main, other]);
    assert_eq!(
        change.edges,
        vec![
            EdgeDiff {
                importer: util,
                added: vec![],
                removed: vec![leaf],
            },
            EdgeDiff {
                importer: main,
                added: vec![util_js],
                removed: vec![util],
            },
            EdgeDiff {
                importer: other,
                added: vec![],
                removed: vec![util],
            },
        ]
    );
    assert!(graph.importers(leaf).is_empty());
    assert!(graph.importers(util).is_empty());
    assert!(graph.file("/util.ts").is_none());
    assert!(graph.path(util).is_none());
    assert_eq!(graph.len(), 4);
    assert!(graph.remove("/util.ts").is_none());

    // Re-adding gets a new id; both importers find it again.
    let change = graph.update("/util.ts", "");
    let again = id(&graph, "/util.ts");
    assert_ne!(again, util);
    assert_eq!(change.roots, vec![again, main, other]);
    assert_eq!(graph.importers(again), &[main, other]);
    assert!(graph.importers(util_js).is_empty());
}

#[test]
fn rename_keeps_the_id_and_moves_edges() {
    let mut graph = graph();
    graph.update("/src/a.ts", "import './b';");
    graph.update("/src/b.ts", "");
    graph.update("/lib/b.ts", "");
    graph.update("/src/main.ts", "import './a';");
    graph.update("/src/later.ts", "import '../lib/a';");
    let (a, b, lib_b, main, later) = (
        id(&graph, "/src/a.ts"),
        id(&graph, "/src/b.ts"),
        id(&graph, "/lib/b.ts"),
        id(&graph, "/src/main.ts"),
        id(&graph, "/src/later.ts"),
    );

    let change = graph.rename("/src/a.ts", "/lib/a.ts").unwrap();
    assert_eq!(graph.file("/lib/a.ts"), Some(a));
    assert!(graph.file("/src/a.ts").is_none());
    assert_eq!(graph.path(a), Some("/lib/a.ts"));
    // Its `./b` now means /lib/b.ts; main lost it; later found it.
    assert_eq!(graph.dependencies(a), &[lib_b]);
    assert!(graph.dependencies(main).is_empty());
    assert_eq!(graph.dependencies(later), &[a]);
    assert_eq!(sorted(change.roots.clone()), sorted(vec![a, main, later]));
    assert_eq!(
        change.edges,
        vec![
            EdgeDiff {
                importer: a,
                added: vec![lib_b],
                removed: vec![b],
            },
            EdgeDiff {
                importer: main,
                added: vec![],
                removed: vec![a],
            },
            EdgeDiff {
                importer: later,
                added: vec![a],
                removed: vec![],
            },
        ]
    );

    // Renaming over an existing file replaces it.
    let change = graph.rename("/lib/a.ts", "/lib/b.ts").unwrap();
    assert_eq!(change.roots[0], a);
    assert_eq!(change.removed, Some(lib_b));
    assert_eq!(graph.file("/lib/b.ts"), Some(a));
    // Its `./b` is now itself.
    assert_eq!(graph.dependencies(a), &[a]);
    assert_eq!(graph.importers(a), &[a]);
    assert!(change.roots.contains(&later));
    assert!(graph.dependencies(later).is_empty());
    assert!(graph.rename("/nope.ts", "/x.ts").is_none());
}

#[test]
fn cycles() {
    let mut graph = graph();
    graph.update("/a.ts", "import './b';");
    graph.update("/b.ts", "import './c';");
    graph.update("/c.ts", "import './a';");
    graph.update("/main.ts", "import './a';");
    graph.update("/self.ts", "import './self';");
    let (a, b, c, main, own) = (
        id(&graph, "/a.ts"),
        id(&graph, "/b.ts"),
        id(&graph, "/c.ts"),
        id(&graph, "/main.ts"),
        id(&graph, "/self.ts"),
    );
    assert_eq!(graph.importers(a), &[c, main]);

    let dirty = graph.dirty(&[b], NoCutoff);
    // The cycle (by id) before its importer.
    assert_eq!(dirty.files, vec![a, b, c, main]);
    assert!(dirty.cut.is_empty());

    let dirty = graph.dirty(&[own], NoCutoff);
    assert_eq!(dirty.files, vec![own]);
    assert_eq!(graph.importers(own), &[own]);

    // Breaking the cycle.
    graph.update("/c.ts", "");
    assert_eq!(graph.dirty(&[b], NoCutoff).files, vec![b, a, main]);
    assert!(graph.dirty(&[c], NoCutoff).contains(main));
}

#[test]
fn dirty_set_is_the_file_and_its_transitive_importers() {
    let mut graph = graph();
    // leaf ← mid1 ← top, leaf ← mid2 ← top, mid2 ← side; unrelated.
    graph.update("/leaf.ts", "");
    graph.update("/mid1.ts", "import './leaf';");
    graph.update("/mid2.ts", "export * from './leaf';");
    graph.update("/top.ts", "import './mid1'; import './mid2';");
    graph.update("/side.ts", "import('./mid2');");
    graph.update("/unrelated.ts", "import './top';");
    let [leaf, mid1, mid2, top, side, unrelated] = [
        "/leaf.ts",
        "/mid1.ts",
        "/mid2.ts",
        "/top.ts",
        "/side.ts",
        "/unrelated.ts",
    ]
    .map(|path| id(&graph, path));

    let dirty = graph.dirty(&[leaf], NoCutoff);
    assert_eq!(
        sorted(dirty.files.clone()),
        vec![leaf, mid1, mid2, top, side, unrelated]
    );
    // Dependencies first.
    let at = |file| dirty.files.iter().position(|&f| f == file).unwrap();
    assert!(at(leaf) < at(mid1) && at(leaf) < at(mid2));
    assert!(at(mid1) < at(top) && at(mid2) < at(top) && at(mid2) < at(side));
    assert!(at(top) < at(unrelated));

    let change = graph.update("/mid1.ts", "import './leaf'; let x;");
    assert_eq!(dirty_of(&graph, &change), vec![mid1, top, unrelated]);
    let change = graph.update("/unrelated.ts", "import './top'; let y;");
    assert_eq!(dirty_of(&graph, &change), vec![unrelated]);
    // A removed root is skipped; its importers come through the change's roots.
    let change = graph.remove("/mid2.ts").unwrap();
    assert_eq!(change.roots, vec![top, side]);
    assert_eq!(dirty_of(&graph, &change), vec![top, side, unrelated]);
    assert!(graph.dirty(&[mid2], NoCutoff).files.is_empty());
}

#[test]
fn cutoff_stops_at_an_unchanged_summary() {
    let mut graph = graph();
    graph.update("/leaf.ts", "");
    graph.update("/mid.ts", "import './leaf';");
    graph.update("/other.ts", "import './leaf';");
    graph.update("/top.ts", "import './mid'; import './other';");
    let [leaf, mid, other, top] =
        ["/leaf.ts", "/mid.ts", "/other.ts", "/top.ts"].map(|path| id(&graph, path));

    // The leaf's summary did not change: only it is rechecked.
    let mut asked = Vec::new();
    let dirty = graph.dirty(&[leaf], |file| {
        asked.push(file);
        false
    });
    assert_eq!(dirty.files, vec![leaf]);
    assert_eq!(dirty.cut, vec![leaf]);
    assert_eq!(asked, vec![leaf]);

    // The leaf changed, mid did not, other did: top is still reached through other.
    let dirty = graph.dirty(&[leaf], |file| file != mid);
    assert_eq!(sorted(dirty.files.clone()), vec![leaf, mid, other, top]);
    assert_eq!(dirty.cut, vec![mid]);

    // Both cut: top is not dirty.
    let dirty = graph.dirty(&[leaf], |file| file == leaf);
    assert_eq!(sorted(dirty.files), vec![leaf, mid, other]);
    assert_eq!(sorted(dirty.cut), vec![mid, other]);

    // A cycle counts as changed when any member's summary changed.
    graph.update("/a.ts", "import './b';");
    graph.update("/b.ts", "import './a'; import './leaf';");
    graph.update("/user.ts", "import './a';");
    let [a, b, user] = ["/a.ts", "/b.ts", "/user.ts"].map(|path| id(&graph, path));
    let dirty = graph.dirty(&[leaf], |file| file == leaf || file == b);
    assert!(dirty.contains(a) && dirty.contains(b) && dirty.contains(user));
    let dirty = graph.dirty(&[leaf], |file| file == leaf);
    assert!(dirty.contains(a) && dirty.contains(b) && !dirty.contains(user));
}

#[test]
fn custom_resolver_and_frontend_records() {
    // An alias resolver: `@/x` is `/src/x.ts`; everything else external.
    let resolver = |_: &str, specifier: &str, files: &Lookup<'_>| match specifier.strip_prefix("@/")
    {
        Some(rest) => {
            let path = format!("/src/{rest}.ts");
            if files.exists(&path) {
                Resolution::File(path)
            } else {
                Resolution::Unresolved
            }
        }
        None => Resolution::External,
    };
    let mut graph = ModuleGraph::new(resolver);
    graph.set_imports(
        "/src/App.tsrx",
        vec![ImportRecord::new("@/store", ImportKind::Import)],
    );
    let app = id(&graph, "/src/App.tsrx");
    assert!(graph.dependencies(app).is_empty());
    graph.update("/src/store.ts", "");
    assert_eq!(graph.dependencies(app), &[id(&graph, "/src/store.ts")]);
    graph.remove("/src/store.ts");
    assert!(graph.dependencies(app).is_empty());
    assert_eq!(graph.watch_count(), 1);
}

/// A resolver that reads a configuration (here a cell standing for a `tsconfig.json`), reports
/// it through `Lookup::exists`, and answers paths the project may not hold yet.
struct Configured {
    target: std::sync::Mutex<String>,
    invalidated: std::sync::Mutex<Vec<String>>,
}

impl solid_project::Resolver for Configured {
    fn resolve(&self, _: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        files.exists("/tsconfig.json");
        match specifier {
            "@alias" => Resolution::File(self.target.lock().unwrap().clone()),
            _ => Resolution::External,
        }
    }

    fn invalidate(&self, paths: &[&str]) {
        self.invalidated
            .lock()
            .unwrap()
            .extend(paths.iter().map(|path| (*path).to_owned()));
    }
}

#[test]
fn unloaded_answers_and_invalidation() {
    let mut graph = ModuleGraph::new(Configured {
        target: std::sync::Mutex::new("/lib/a.ts".to_owned()),
        invalidated: std::sync::Mutex::default(),
    });
    graph.update("/main.ts", "import '@alias'; import 'pkg';");
    graph.update("/other.ts", "import 'pkg';");
    let main = id(&graph, "/main.ts");
    // The answer is a file the project does not hold: listed, unresolved until added.
    let unloaded: Vec<(&str, &str)> = graph
        .unloaded(main)
        .map(|(record, path)| (record.specifier.as_str(), path))
        .collect();
    assert_eq!(unloaded, [("@alias", "/lib/a.ts")]);
    assert_eq!(graph.imports(main).next().unwrap().1, Target::Unresolved);
    let change = graph.update("/lib/a.ts", "");
    let a = id(&graph, "/lib/a.ts");
    assert_eq!(graph.dependencies(main), &[a]);
    assert!(change.roots.contains(&main));
    assert_eq!(graph.unloaded(main).count(), 0);
    // Adding a file told the resolver first.
    assert!(
        graph
            .resolver()
            .invalidated
            .lock()
            .unwrap()
            .contains(&"/lib/a.ts".to_owned())
    );

    // The configuration changes: the imports that read it resolve again, and the importers
    // whose edges moved are the roots.
    *graph.resolver().target.lock().unwrap() = "/lib/b.ts".to_owned();
    let change = graph.invalidate(&["/tsconfig.json"]);
    assert_eq!(change.roots, vec![main]);
    assert_eq!(change.edges.len(), 1);
    assert!(graph.dependencies(main).is_empty());
    assert_eq!(graph.unloaded(main).next().unwrap().1, "/lib/b.ts");
    // A path nothing asked about changes nothing.
    assert_eq!(graph.invalidate(&["/unrelated.json"]), Change::default());
    assert_eq!(
        graph
            .resolver()
            .invalidated
            .lock()
            .unwrap()
            .last()
            .map(String::as_str),
        Some("/unrelated.json")
    );
}

#[test]
fn watches_are_released() {
    let mut graph = graph();
    graph.update("/main.ts", "import './a'; import 'pkg';");
    assert!(graph.watch_count() > 0);
    graph.update("/main.ts", "import 'pkg';");
    assert_eq!(graph.watch_count(), 0);
    graph.update("/main.ts", "import './a';");
    graph.remove("/main.ts");
    assert_eq!(graph.watch_count(), 0);
    assert!(graph.is_empty());
}

#[test]
fn paths_are_normalized() {
    let mut graph = graph();
    graph.update("\\src\\a.ts", "");
    graph.update("/src/x/../main.ts", "import './a';");
    let main = id(&graph, "/src/main.ts");
    assert_eq!(graph.path(main), Some("/src/main.ts"));
    assert_eq!(graph.dependencies(main), &[id(&graph, "/src/a.ts")]);
}

/// Random edits, removals and renames over a small directory tree: after each, the
/// incremental graph equals one built from scratch from the same files, the reverse graph
/// mirrors the forward one, and the dirty set is the brute-force reverse closure.
#[test]
fn incremental_equals_from_scratch() {
    use std::collections::{BTreeMap, BTreeSet};

    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    let paths: Vec<String> = ["/src", "/src/ui", "/lib"]
        .iter()
        .flat_map(|dir| {
            ["a.ts", "b.tsx", "c.js", "index.ts", "d.ts"].map(|file| format!("{dir}/{file}"))
        })
        .collect();
    let specifiers = [
        "./a",
        "./b",
        "./c",
        "./c.js",
        "./d.ts",
        ".",
        "./ui",
        "../lib/a",
        "../src/b",
        "..",
        "../ui/d",
        "/lib",
        "/src/ui/c",
        "pkg",
    ];
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    let mut graph = graph();
    let view = |graph: &ModuleGraph<RelativeResolver>, path: &str| {
        let file = graph.file(path).unwrap();
        let names = |files: &[FileId]| -> BTreeSet<String> {
            files
                .iter()
                .map(|f| graph.path(*f).unwrap().to_owned())
                .collect()
        };
        (
            names(graph.dependencies(file)),
            names(graph.importers(file)),
        )
    };
    for step in 0..3_000 {
        match next(10) {
            0 | 1 if !sources.is_empty() => {
                let path = sources.keys().nth(next(sources.len())).unwrap().clone();
                sources.remove(&path);
                graph.remove(&path).unwrap();
            }
            2 if !sources.is_empty() => {
                let from = sources.keys().nth(next(sources.len())).unwrap().clone();
                let to = paths[next(paths.len())].clone();
                let source = sources.remove(&from).unwrap();
                sources.insert(to.clone(), source);
                graph.rename(&from, &to).unwrap();
            }
            _ => {
                let path = paths[next(paths.len())].clone();
                let source: String = (0..next(4))
                    .map(|_| format!("import '{}';\n", specifiers[next(specifiers.len())]))
                    .collect();
                graph.update(&path, &source);
                sources.insert(path, source);
            }
        }
        let mut fresh = self::graph();
        for (path, source) in &sources {
            fresh.update(path, source);
        }
        // And all at once, importers first.
        let mut bulk = self::graph();
        let change = bulk.update_many(
            sources
                .iter()
                .rev()
                .map(|(path, source)| (path.as_str(), source.as_str())),
        );
        assert_eq!(change.roots.len(), sources.len());
        assert_eq!(graph.len(), sources.len());
        for path in sources.keys() {
            assert_eq!(
                view(&graph, path),
                view(&fresh, path),
                "step {step}, {path}"
            );
            assert_eq!(
                view(&bulk, path),
                view(&fresh, path),
                "step {step}, {path} (bulk)"
            );
        }
        // The lazy walk against the eager one, from one to three roots (a removed file's id
        // among them sometimes), each file's summary changed or not by a hash of the step.
        if !sources.is_empty() {
            let live: Vec<FileId> = graph.files().collect();
            let mut roots: Vec<FileId> = (0..1 + next(3)).map(|_| live[next(live.len())]).collect();
            if next(8) == 0 {
                roots.push(FileId(next(graph.len() + 8) as u32));
            }
            let salt = step as u64;
            let answer = |file: FileId| {
                let mut hash =
                    (u64::from(file.0) ^ salt.rotate_left(17)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                hash ^= hash >> 29;
                hash % 5 < 2
            };
            walks::compare(&graph, &roots, answer, &format!("step {step}"));
            walks::compare(&graph, &roots, |_| true, &format!("step {step}, no cutoff"));
            walks::compare(&graph, &roots, |_| false, &format!("step {step}, all cut"));
        }
        if step % 10 == 0 && !sources.is_empty() {
            let root = graph
                .file(sources.keys().nth(next(sources.len())).unwrap())
                .unwrap();
            let mut closure = BTreeSet::from([root]);
            let mut queue = vec![root];
            while let Some(file) = queue.pop() {
                for &importer in graph.importers(file) {
                    if closure.insert(importer) {
                        queue.push(importer);
                    }
                }
            }
            let dirty = graph.dirty(&[root], NoCutoff);
            assert_eq!(
                dirty.files.iter().copied().collect::<BTreeSet<_>>(),
                closure
            );
            assert_eq!(dirty.files.len(), closure.len());
        }
    }
}

#[test]
fn update_many_mixes_new_and_existing_files() {
    let mut graph = graph();
    graph.update("/main.ts", "import './a'; import './b';");
    graph.update("/b.ts", "");
    let main = id(&graph, "/main.ts");
    let change = graph.update_many([
        ("/a.ts", "import './c';"),
        ("/b.ts", "import './a';"),
        ("/c.ts", ""),
    ]);
    let [a, b, c] = ["/a.ts", "/b.ts", "/c.ts"].map(|path| id(&graph, path));
    assert_eq!(graph.dependencies(main), sorted(vec![a, b]).as_slice());
    assert_eq!(graph.dependencies(a), &[c]);
    assert_eq!(graph.dependencies(b), &[a]);
    assert_eq!(sorted(change.roots), sorted(vec![a, b, c, main]));
}
