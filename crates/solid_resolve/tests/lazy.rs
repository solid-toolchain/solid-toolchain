//! A lazy resolver (`ResolveOptions::lazy`: non-relative imports worked out when a question
//! needs them) with packages loaded on demand (`Packages::load_lazy`, `load_demanded`,
//! `resolve_import`) gives the same answers as resolving every import and loading every package
//! module project files import (`Packages::load`): the same diagnostics and the same
//! resolutions, through re-export chains, stars, namespaces, packages re-exporting other
//! packages and `paths` aliases, after any sequence of edits and config changes; while
//! resolving and reading only what a question steps through.

mod support;

use solid_project::config::Config;
use solid_project::{FileId, Imported, Project, Resolved};
use solid_resolve::{NodeResolver, Packages, ResolveOptions, Source};
use support::Fixture;

/// Every package module project files import loaded, every import resolved up front: the
/// behavior before packages and resolutions were deferred.
fn eager(sources: &[(String, String)]) -> (Project<NodeResolver>, Packages) {
    let mut project = Project::with_checks(NodeResolver::default(), Config::default().checks());
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut packages = Packages::new();
    let files: Vec<_> = project.graph().files().collect();
    packages.load(&mut project, files, |_| Source::Library);
    (project, packages)
}

/// A lazy resolver: non-relative imports worked out when a question needs them.
fn lazy_resolver() -> NodeResolver {
    NodeResolver::new(ResolveOptions {
        lazy: true,
        ..ResolveOptions::default()
    })
}

fn lazy(sources: &[(String, String)]) -> (Project<NodeResolver>, Packages) {
    let mut project = Project::with_checks(lazy_resolver(), Config::default().checks());
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut packages = Packages::new();
    let files: Vec<_> = project.graph().files().collect();
    packages.load_lazy(&mut project, files, |_| Source::Library);
    (project, packages)
}

/// Every diagnostic of the project's own files, by path.
fn diagnostics(project: &Project<NodeResolver>, packages: &Packages) -> Vec<String> {
    let graph = project.graph();
    let mut all: Vec<String> = graph
        .files()
        .filter(|&file| !packages.is_library(graph.path(file).unwrap()))
        .flat_map(|file| {
            let path = graph.path(file).unwrap().to_owned();
            project
                .diagnostics(file)
                .into_iter()
                .map(move |diagnostic| format!("{path}: {diagnostic:?}"))
        })
        .collect();
    all.sort();
    all
}

/// A resolution with paths for file ids (two projects number files differently).
fn show(project: &Project<NodeResolver>, resolved: &Resolved) -> String {
    let path = |file: FileId| project.graph().path(file).unwrap_or("?").to_owned();
    match resolved {
        Resolved::Export { file, name, kind } => format!("export {} {name} {kind:?}", path(*file)),
        Resolved::Namespace(file) => format!("namespace {}", path(*file)),
        Resolved::Opaque(file) => format!("opaque {}", path(*file)),
        other => format!("{other:?}"),
    }
}

fn package_fixture() -> Fixture {
    Fixture::new(&[
        (
            "src/app.tsx",
            r#"import { count, Button } from "sig"; import * as ns from "sig";
               export const App = () => <div data-class={count} data-title={ns.total}><Button /></div>;"#,
        ),
        ("node_modules/sig", "@link .pnpm/sig@1.0.0/node_modules/sig"),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/package.json",
            r#"{ "name": "sig", "version": "1.0.0", "exports": { ".": { "solid": "./src/index.js", "default": "./dist/index.js" } } }"#,
        ),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/index.js",
            r#"export { count } from "./state.js"; export * from "./ui.jsx"; export * from "./more.js";"#,
        ),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/state.js",
            r#"import { createSignal } from "solid-js"; export const [count, setCount] = createSignal(0);"#,
        ),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/ui.jsx",
            r#"export const Button = (props) => <button>{props.children}</button>;"#,
        ),
        (
            "node_modules/.pnpm/sig@1.0.0/node_modules/sig/src/more.js",
            r#"import { createMemo } from "solid-js"; export const total = createMemo(() => 1);"#,
        ),
    ])
}

#[test]
fn lazy_reads_only_what_the_rules_ask_and_answers_the_same() {
    let fixture = package_fixture();
    let sources = fixture.sources();
    let (eager_project, eager_packages) = eager(&sources);
    let (mut project, mut packages) = lazy(&sources);
    assert_eq!(
        diagnostics(&project, &packages),
        diagnostics(&eager_project, &eager_packages)
    );
    // `count` (an explicit re-export) needs the entry and `state.js`; `ns.total` the entry's
    // stars, `ui.jsx` and `more.js`, since a star's name is found by asking each.
    assert_eq!(eager_packages.len(), 4);
    assert_eq!(packages.len(), 4);
    assert_eq!(diagnostics(&project, &packages).len(), 2);

    // Without the namespace use, the stars are never read.
    let app = fixture.path("src/app.tsx");
    let only_count = r#"import { count, Button } from "sig";
        export const App = () => <div data-class={count}><Button /></div>;"#;
    let (mut fresh, mut fresh_packages) = lazy(&[(app.clone(), only_count.to_owned())]);
    let mut loaded: Vec<String> = fresh
        .graph()
        .files()
        .filter_map(|file| fresh.graph().path(file))
        .filter(|path| fresh_packages.is_library(path))
        .map(|path| path.rsplit('/').next().unwrap().to_owned())
        .collect();
    loaded.sort();
    assert_eq!(loaded, ["index.js", "state.js"]);
    // A hover on `Button` loads what its answer needs, and gets the eager answer.
    let file = fresh.graph().file(&app).unwrap();
    let (resolved, updates) = fresh_packages.resolve_import(
        &mut fresh,
        file,
        "sig",
        &Imported::Name("Button".to_owned()),
        |_| Source::Library,
    );
    assert!(!updates.is_empty());
    let eager_file = eager_project.graph().file(&app).unwrap();
    assert_eq!(
        show(&fresh, &resolved),
        show(
            &eager_project,
            &eager_project.resolve_import(eager_file, "sig", &Imported::Name("Button".to_owned()))
        )
    );

    // An edit dropping every use loads nothing more; pruning then drops what nothing imports.
    let update = project.update(&app, "export const App = () => <div />;");
    let roots = update.change.roots.clone();
    assert!(
        packages
            .load_lazy(&mut project, roots, |_| Source::Library)
            .is_empty()
    );
    packages.prune(&mut project);
    assert_eq!(packages.len(), 0);
    // And a use added back loads again.
    let update = project.update(
        &app,
        r#"import { count } from "sig"; export const A = () => <a data-href={count} />;"#,
    );
    let roots = update.change.roots.clone();
    packages.load_lazy(&mut project, roots, |_| Source::Library);
    assert_eq!(packages.len(), 2);
    assert_eq!(diagnostics(&project, &packages).len(), 1);
}

#[test]
fn a_rule_turned_off_reads_no_package() {
    let fixture = package_fixture();
    let mut config = Config::default();
    config
        .set_rule_flag("solid/no-accessor-as-prop=off")
        .unwrap();
    let mut project = Project::with_checks(lazy_resolver(), config.checks());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut packages = Packages::new();
    let files: Vec<_> = project.graph().files().collect();
    packages.load_lazy(&mut project, files, |_| Source::Library);
    assert!(packages.is_empty());
    // Turned on again (the checks change): the rule's resolutions want them.
    project.set_checks(Some(Config::default().checks()));
    packages.load_demanded(&mut project, |_| Source::Library);
    assert_eq!(packages.len(), 4);
    assert_eq!(diagnostics(&project, &packages).len(), 2);
}

/// A small deterministic generator (xorshift).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const NAMES: [&str; 6] = ["a", "b", "c", "d", "e", "f"];
const PACKAGES: [&str; 3] = ["pa", "pb", "@scope/pc"];

/// A package module: signals, values, components, re-exports and stars inside the package and
/// to other packages.
fn package_module(rng: &mut Rng, modules: usize) -> String {
    let mut text = String::from(
        "import { createSignal, createMemo } from \"solid-js\";\nimport { other } from \"./m0.js\";\n",
    );
    let mut used: Vec<&str> = Vec::new();
    for _ in 0..1 + rng.below(4) {
        let name = rng.pick(&NAMES);
        if used.contains(&name) {
            continue;
        }
        let line = match rng.below(7) {
            0 => format!("export const [{name}] = createSignal(0);\n"),
            1 => format!("export const {name} = createMemo(() => 1);\n"),
            2 => format!("export const {name} = 1;\n"),
            3 => format!(
                "export {{ {} as {name} }} from \"./m{}.js\";\n",
                rng.pick(&NAMES),
                rng.below(modules)
            ),
            4 => format!(
                "export {{ {} as {name} }} from \"{}\";\n",
                rng.pick(&NAMES),
                rng.pick(&PACKAGES)
            ),
            5 => {
                text.push_str(&format!(
                    "export * from \"./m{}.js\";\n",
                    rng.below(modules)
                ));
                continue;
            }
            _ => {
                text.push_str(&format!("export * from \"{}\";\n", rng.pick(&PACKAGES)));
                continue;
            }
        };
        used.push(name);
        text.push_str(&line);
    }
    text
}

/// A project file: imports from packages and other project files, uses as attribute values,
/// and some re-exports (a project barrel over packages).
fn project_file(rng: &mut Rng, files: usize) -> String {
    let mut text = String::new();
    let mut uses = Vec::new();
    for index in 0..1 + rng.below(3) {
        let from = if rng.below(3) == 0 {
            format!("./f{}", rng.below(files))
        } else {
            let package = rng.pick(&PACKAGES).to_owned();
            if rng.below(3) == 0 {
                format!("{package}/m{}.js", rng.below(3))
            } else {
                package
            }
        };
        match rng.below(5) {
            0 => {
                text.push_str(&format!("import * as ns{index} from \"{from}\";\n"));
                uses.push(format!("ns{index}.{}", rng.pick(&NAMES)));
            }
            1 => text.push_str(&format!("export * from \"{from}\";\n")),
            2 => {
                let name = rng.pick(&NAMES);
                text.push_str(&format!(
                    "export {{ {name} as {name}{index} }} from \"{from}\";\n"
                ));
            }
            _ => {
                let name = rng.pick(&NAMES);
                text.push_str(&format!(
                    "import {{ {name} as {name}{index} }} from \"{from}\";\n"
                ));
                uses.push(format!("{name}{index}"));
            }
        }
    }
    text.push_str("export const View = () => <div");
    for (index, used) in uses.iter().enumerate() {
        text.push_str(&format!(" data-{index}={{{used}}}"));
    }
    text.push_str(" />;\n");
    text
}

/// Configs that change what a package's name resolves to: a `paths` alias onto a project
/// file, `baseUrl`, the project's own package name (self-reference), a `browser` alias.
const CONFIGS: [(&str, &str); 6] = [
    (
        "tsconfig.json",
        r#"{ "compilerOptions": { "jsx": "preserve", "paths": { "pa": ["./src/f0.tsx"] } } }"#,
    ),
    (
        "tsconfig.json",
        r#"{ "compilerOptions": { "jsx": "preserve", "paths": { "@scope/*": ["./src/f1.tsx"] } } }"#,
    ),
    (
        "tsconfig.json",
        r#"{ "compilerOptions": { "jsx": "preserve", "baseUrl": "." } }"#,
    ),
    (
        "package.json",
        r#"{ "name": "pb", "module": "./src/f2.tsx" }"#,
    ),
    (
        "package.json",
        r#"{ "name": "app", "browser": { "pa": "./src/f3.tsx" } }"#,
    ),
    ("package.json", r#"{ "name": "app" }"#),
];

/// Random packages and project files, random edits of the project files and of the configs
/// that decide what a package name resolves to: after each, the lazy project (kept
/// incrementally, configs applied as the hosts apply them) has the diagnostics and resolutions
/// of an eager project built from scratch.
#[test]
fn lazy_equals_eager_after_random_edits() {
    let (mut reported, mut lazily, mut eagerly) = (0, 0, 0);
    for seed in 1..=6u64 {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ seed.wrapping_mul(0x1000_0000_01b3));
        let modules = 4;
        let mut files: Vec<(String, String)> = Vec::new();
        for package in PACKAGES {
            files.push((
                format!("node_modules/{package}/package.json"),
                format!(r#"{{ "name": "{package}", "version": "1.0.{seed}", "main": "./m0.js" }}"#),
            ));
            for module in 0..modules {
                files.push((
                    format!("node_modules/{package}/m{module}.js"),
                    package_module(&mut rng, modules),
                ));
            }
        }
        let count = 6;
        for file in 0..count {
            files.push((format!("src/f{file}.tsx"), project_file(&mut rng, count)));
        }
        let borrowed: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let fixture = Fixture::new(&borrowed);
        let mut sources = fixture.sources();
        let (mut project, mut packages) = lazy(&sources);
        for step in 0..40 {
            let (reference, reference_packages) = eager(&sources);
            assert_eq!(
                diagnostics(&project, &packages),
                diagnostics(&reference, &reference_packages),
                "seed {seed}, step {step}"
            );
            assert!(packages.len() <= reference_packages.len());
            reported += diagnostics(&project, &packages).len();
            lazily += packages.len();
            eagerly += reference_packages.len();
            // Every import of every project file resolves the same, a hover's way.
            for (path, _) in &sources {
                let file = project.graph().file(path).unwrap();
                let reference_file = reference.graph().file(path).unwrap();
                let imports: Vec<(String, Imported)> = project
                    .graph()
                    .imports(file)
                    .map(|(record, _)| record.specifier.clone())
                    .flat_map(|specifier| {
                        NAMES
                            .iter()
                            .map(|name| Imported::Name((*name).to_owned()))
                            .chain([Imported::Namespace])
                            .map(move |imported| (specifier.clone(), imported))
                    })
                    .collect();
                for (specifier, imported) in imports {
                    let (resolved, _) =
                        packages.resolve_import(&mut project, file, &specifier, &imported, |_| {
                            Source::Library
                        });
                    let expected = reference.resolve_import(reference_file, &specifier, &imported);
                    assert_eq!(
                        show(&project, &resolved),
                        show(&reference, &expected),
                        "seed {seed}, step {step}: {path} {specifier} {imported:?}"
                    );
                }
            }
            let root = format!("{}/", fixture.root.to_string_lossy().replace('\\', "/"));
            if rng.below(4) == 0 {
                // A config written, edited or removed, as a host's watcher reports it.
                let (name, text) = CONFIGS[rng.below(CONFIGS.len())];
                let path = format!("{root}{name}");
                let existed = std::path::Path::new(&path).exists();
                let remove = existed && rng.below(3) == 0;
                if remove {
                    fixture.remove(name);
                } else {
                    fixture.write(name, text);
                }
                let update = if remove || !existed {
                    project.resolve_all()
                } else {
                    project.invalidate(&[path.as_str()])
                };
                let mut from = update.change.roots.clone();
                from.extend(update.change.edges.iter().map(|diff| diff.importer));
                packages.load_lazy(&mut project, from, |_| Source::Library);
                packages.prune(&mut project);
                continue;
            }
            // Edit a random project file.
            let index = rng.below(sources.len());
            let text = project_file(&mut rng, count);
            let path = sources[index].0.clone();
            fixture.write(path.strip_prefix(&root).unwrap(), &text);
            sources[index].1 = text.clone();
            let update = project.update(&path, &text);
            let mut from = update.change.roots.clone();
            from.extend(update.change.edges.iter().map(|diff| diff.importer));
            packages.load_lazy(&mut project, from, |_| Source::Library);
            packages.prune(&mut project);
        }
    }
    // The generator reaches the rule and leaves modules unread.
    assert!(reported > 50, "{reported}");
    assert!(lazily < eagerly, "{lazily} {eagerly}");
    eprintln!("{reported} diagnostics; libraries loaded: {lazily} lazily, {eagerly} eagerly");
}
