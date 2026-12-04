//! Exported constants read through an alias (`Resolver::alias_targets`): a `package.json`
//! `imports` key (`#c`) or a tsconfig `paths` pattern (`@/*`) is as known as a relative import
//! where every host that may build the importer looks for the same file (Node, Vite, esbuild
//! and tsc for `imports`; tsc, esbuild, `vite-tsconfig-paths` and Vite 8's own tsconfig
//! reading for `paths`, a host that applies none finding no other module), and stays opaque
//! where a host may load another module:
//! conditions that pick files with different values, fallback targets, a package of the
//! alias's name installed, two configs that map it differently. An edit of the `imports` or
//! the `paths` reaches the importer.

mod support;

use solid_project::config::Config;
use solid_project::{Checks, FileId, Project};
use solid_resolve::{NodeResolver, Packages, ResolveOptions, Source};
use support::Fixture;

/// The rules that read the constants; the preset's others are left out of what is compared.
const RULES: [&str; 2] = ["solid/components-return-once", "solid/no-innerhtml"];

fn checks() -> Checks {
    Config::default().checks()
}

/// A host as `solid-check` runs it: a lazy resolver, packages loaded on demand, the fixture
/// the workspace (so a JavaScript file no program checks is known unchecked).
fn load(fixture: &Fixture) -> (Project<NodeResolver>, Packages) {
    load_with(fixture, true)
}

/// [`load`], or with every import resolved up front (`lazy: false`).
fn load_with(fixture: &Fixture, lazy: bool) -> (Project<NodeResolver>, Packages) {
    let resolver = NodeResolver::new(ResolveOptions {
        lazy,
        ..ResolveOptions::default()
    })
    .with_workspace(vec![fixture.root.clone()]);
    let mut project = Project::with_checks(resolver, checks());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let mut packages = Packages::new();
    let files: Vec<FileId> = project.graph().files().collect();
    if lazy {
        packages.load_lazy(&mut project, files, |_| Source::Library);
    } else {
        packages.load(&mut project, files, |_| Source::Library);
    }
    (project, packages)
}

/// What `path` reports, as `rule: covered text`.
fn reported(project: &Project<NodeResolver>, fixture: &Fixture, path: &str) -> Vec<String> {
    let file = project.graph().file(&fixture.path(path)).unwrap();
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .iter()
        .filter(|diagnostic| RULES.contains(&diagnostic.code))
        .map(|diagnostic| {
            format!(
                "{}: {}",
                diagnostic.code,
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize]
            )
        })
        .collect()
}

/// The importer: an `innerHTML` and an early return, through `specifier`. The return is
/// reported only where a prop decides it, and `props.on` is read only where `typeof FLAG` is
/// known (`FLAG` read as a constant): the report shows the constant reached the importer
/// ([`KNOWN`]); an opaque import leaves the condition unknown, and silent ([`OPAQUE`]).
fn app(specifier: &str) -> String {
    format!(
        r#"import {{ HTML, FLAG }} from "{specifier}";
export const A = () => <div innerHTML={{HTML}} />;
export function B(props) {{
  if (typeof FLAG === "boolean" && props.on) return null;
  return <b>x</b>;
}}
"#
    )
}

const C: &str = "export const HTML = \"<b>smail_inbox</b>\";\nexport const FLAG = false;\n";
const OTHER: &str = "export const HTML = \"<i>other</i>\";\nexport const FLAG = true;\n";

/// A constant read: the early return, decided by the prop the constant lets run (in a `.tsx`
/// file `no-innerhtml` leaves an unknown value to TypeScript, D12, and a constant's markup is
/// static: [`package_imports_read_a_constant_in_javascript`] has both rules).
const KNOWN: [&str; 1] = ["solid/components-return-once: return null;"];

/// An opaque import: nothing (the condition is unknown).
const OPAQUE: [&str; 0] = [];

fn known(files: &[(&str, &str)]) {
    let fixture = Fixture::new(files);
    let (project, _) = load(&fixture);
    assert_eq!(
        reported(&project, &fixture, "src/a.tsx"),
        KNOWN,
        "{files:#?}"
    );
}

fn opaque(files: &[(&str, &str)]) {
    let fixture = Fixture::new(files);
    let (project, _) = load(&fixture);
    assert_eq!(
        reported(&project, &fixture, "src/a.tsx"),
        OPAQUE,
        "{files:#?}"
    );
}

/// The audit's reproducer (eslint-audit-2 (d)1, smail `app/document.tsx:39`): the same
/// constant read through `./c.js` and through `#c` is known both ways.
#[test]
fn package_imports_read_a_constant() {
    let package = r##"{ "type": "module", "imports": { "#c": "./src/c.js" } }"##;
    known(&[
        ("package.json", package),
        ("src/c.js", C),
        ("src/a.tsx", &app("./c.js")),
    ]);
    known(&[
        ("package.json", package),
        ("src/c.js", C),
        ("src/a.tsx", &app("#c")),
    ]);
    // A pattern; and `./c.js` naming `c.ts`, as a relative import does.
    known(&[
        (
            "package.json",
            r##"{ "imports": { "#lib/*": "./src/*" } }"##,
        ),
        ("src/c.ts", C),
        ("src/a.tsx", &app("#lib/c.js")),
    ]);
    // Conditions that pick files of the same value.
    known(&[
        (
            "package.json",
            r##"{ "imports": { "#c": { "browser": "./src/c.js", "node": "./src/d.js", "default": "./src/c.js" } } }"##,
        ),
        ("src/c.js", C),
        ("src/d.js", C),
        ("src/a.tsx", &app("#c")),
    ]);
    // A `types` condition names no value.
    known(&[
        (
            "package.json",
            r##"{ "imports": { "#c": { "types": "./src/c.d.ts", "default": "./src/c.js" } } }"##,
        ),
        ("src/c.js", C),
        (
            "src/c.d.ts",
            "export declare const HTML: string;\nexport declare const FLAG: boolean;\n",
        ),
        ("src/a.tsx", &app("#c")),
    ]);
}

/// The audit's reproducer as written, in JavaScript: both rules read the constant.
#[test]
fn package_imports_read_a_constant_in_javascript() {
    let fixture = Fixture::new(&[
        // A repository: its configs are all read, so no program checks the `.jsx` files.
        (".git/HEAD", "ref: refs/heads/main\n"),
        (
            "package.json",
            r##"{ "type": "module", "imports": { "#c": "./src/c.js" } }"##,
        ),
        ("src/c.js", C),
        (
            "src/a.jsx",
            &format!(
                "{}{}",
                app("./c.js"),
                app("#c")
                    .replace("HTML, FLAG", "HTML as D, FLAG as F2")
                    .replace("{HTML}", "{D}")
                    .replace("typeof FLAG", "typeof F2")
                    .replace("const A", "const A2")
                    .replace("function B", "function B2")
            ),
        ),
        ("src/d.js", OTHER),
        ("src/b.jsx", &app("#d").replace("const A", "const A3")),
    ]);
    fixture.write(
        "package.json",
        r##"{ "type": "module", "imports": { "#c": "./src/c.js", "#d": { "node": "./src/d.js", "default": "./src/c.js" } } }"##,
    );
    let (project, _) = load(&fixture);
    assert_eq!(
        reported(&project, &fixture, "src/a.jsx"),
        [
            "solid/components-return-once: return null;",
            "solid/components-return-once: return null;"
        ]
    );
    assert_eq!(
        reported(&project, &fixture, "src/b.jsx"),
        ["solid/no-innerhtml: innerHTML={HTML}"]
    );
}

#[test]
fn package_imports_a_host_may_read_otherwise_stay_opaque() {
    // Conditions that pick files of different values: a browser build reads one, Node the other.
    opaque(&[
        (
            "package.json",
            r##"{ "imports": { "#c": { "node": "./src/d.js", "default": "./src/c.js" } } }"##,
        ),
        ("src/c.js", C),
        ("src/d.js", OTHER),
        ("src/a.tsx", &app("#c")),
    ]);
    // Nested conditions alike.
    opaque(&[
        (
            "package.json",
            r##"{ "imports": { "#c": { "import": { "development": "./src/d.js", "default": "./src/c.js" } } } }"##,
        ),
        ("src/c.js", C),
        ("src/d.js", OTHER),
        ("src/a.tsx", &app("#c")),
    ]);
    // A fallback array, a package as the target.
    opaque(&[
        (
            "package.json",
            r##"{ "imports": { "#c": ["./src/c.js", "./src/d.js"] } }"##,
        ),
        ("src/c.js", C),
        ("src/d.js", C),
        ("src/a.tsx", &app("#c")),
    ]);
    // Two candidates for the target (`c.js` and `c.ts`: Vite and tsc differ).
    opaque(&[
        ("package.json", r##"{ "imports": { "#c": "./src/c.js" } }"##),
        ("src/c.js", C),
        ("src/c.ts", OTHER),
        ("src/a.tsx", &app("#c")),
    ]);
    // Two patterns that match: a host's order may differ.
    opaque(&[
        (
            "package.json",
            r##"{ "imports": { "#l/*": "./src/*", "#l/c*": "./src/c*" } }"##,
        ),
        ("src/c.js", C),
        ("src/a.tsx", &app("#l/c.js")),
    ]);
    // A tsconfig `paths` that maps `#c` too (TypeScript's answer, not Node's).
    opaque(&[
        ("package.json", r##"{ "imports": { "#c": "./src/c.js" } }"##),
        (
            "tsconfig.json",
            r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "#c": ["./src/c.js"] } } }"##,
        ),
        ("src/c.js", C),
        ("src/a.tsx", &app("#c")),
    ]);
    // A nearer `package.json` without `imports` is the scope: Node never reaches the outer one.
    opaque(&[
        ("package.json", r##"{ "imports": { "#c": "./src/c.js" } }"##),
        ("src/package.json", r##"{ "type": "module" }"##),
        ("src/c.js", C),
        ("src/a.tsx", &app("#c")),
    ]);
}

const PATHS: &str =
    r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "@/*": ["./src/*"] } } }"##;

#[test]
fn tsconfig_paths_read_a_constant() {
    // A wildcard.
    known(&[
        ("tsconfig.json", PATHS),
        ("src/c.ts", C),
        ("src/a.tsx", &app("@/c")),
    ]);
    // A directory's `index`, under a `baseUrl`.
    known(&[
        (
            "tsconfig.json",
            r##"{ "compilerOptions": { "jsx": "preserve", "baseUrl": "./src", "paths": { "~/*": ["./*"] } } }"##,
        ),
        ("src/flags/index.ts", C),
        ("src/a.tsx", &app("~/flags")),
    ]);
    // An exact key.
    known(&[
        (
            "tsconfig.json",
            r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "flags": ["./src/c.ts"] } } }"##,
        ),
        ("src/c.ts", C),
        ("src/a.tsx", &app("flags")),
    ]);
}

#[test]
fn tsconfig_paths_a_host_may_read_otherwise_stay_opaque() {
    // Two targets: the first that exists, for each host.
    opaque(&[
        (
            "tsconfig.json",
            r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "@/*": ["./gen/*", "./src/*"] } } }"##,
        ),
        ("src/c.ts", C),
        ("src/a.tsx", &app("@/c")),
    ]);
    // An alias shadowing an installed package: a build without the mapping loads the package.
    opaque(&[
        (
            "tsconfig.json",
            r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "flags": ["./src/c.ts"] } } }"##,
        ),
        (
            "node_modules/flags/package.json",
            r#"{ "name": "flags", "main": "index.js" }"#,
        ),
        ("node_modules/flags/index.js", OTHER),
        ("src/c.ts", C),
        ("src/a.tsx", &app("flags")),
    ]);
    // A Node builtin's name; the package's own name (a self-reference).
    opaque(&[
        (
            "tsconfig.json",
            r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "events": ["./src/c.ts"] } } }"##,
        ),
        ("src/c.ts", C),
        ("src/a.tsx", &app("events")),
    ]);
    opaque(&[
        (
            "package.json",
            r#"{ "name": "app", "exports": { "./*": "./src/*" } }"#,
        ),
        (
            "tsconfig.json",
            r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "app/*": ["./src/*"] } } }"##,
        ),
        ("src/c.ts", C),
        ("src/a.tsx", &app("app/c")),
    ]);
    // Two candidates for the target.
    opaque(&[
        ("tsconfig.json", PATHS),
        ("src/c.ts", C),
        ("src/c.js", OTHER),
        ("src/a.tsx", &app("@/c")),
    ]);
    // Another config above maps it elsewhere (a plugin may read that one).
    opaque(&[
        (
            "tsconfig.json",
            r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "@/*": ["./other/*"] } } }"##,
        ),
        (
            "src/tsconfig.json",
            PATHS.replace("./src/*", "./*").as_str(),
        ),
        ("src/c.ts", C),
        ("other/c.ts", OTHER),
        ("src/a.tsx", &app("@/c")),
    ]);
}

#[test]
fn a_re_export_chain_through_aliases() {
    known(&[
        ("package.json", r##"{ "imports": { "#c": "./src/c.js" } }"##),
        ("tsconfig.json", PATHS),
        ("src/c.js", C),
        (
            "src/mid.ts",
            "export { HTML } from \"#c\";\nexport * from \"#c\";\n",
        ),
        ("src/barrel.ts", "export * from \"@/mid\";\n"),
        ("src/a.tsx", &app("@/barrel")),
    ]);
    // A hop whose conditions may pick another file is not followed, even with equal values.
    opaque(&[
        (
            "package.json",
            r##"{ "imports": { "#c": { "node": "./src/d.js", "default": "./src/c.js" } } }"##,
        ),
        ("src/c.js", C),
        ("src/d.js", C),
        ("src/mid.ts", "export { HTML, FLAG } from \"#c\";\n"),
        ("src/a.tsx", &app("./mid")),
    ]);
}

/// The watch and language server hosts invalidate a config they see edited
/// (`Project::invalidate`): the importer is asked again, and processed again where its answer
/// moved, even where the graph's target stays the same file.
#[test]
fn an_edit_of_the_imports_or_the_paths_reaches_the_importer() {
    let fixture = Fixture::new(&[
        ("package.json", r##"{ "imports": { "#c": "./src/c.js" } }"##),
        ("tsconfig.json", PATHS),
        ("src/c.js", C),
        ("src/d.js", OTHER),
        ("src/b.ts", C),
        ("src/a.tsx", &app("#c")),
        ("src/e.tsx", &app("@/b")),
    ]);
    let (mut project, mut packages) = load(&fixture);
    let quiet = KNOWN;
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), quiet);
    assert_eq!(reported(&project, &fixture, "src/e.tsx"), quiet);
    let mut edit = |project: &mut Project<NodeResolver>, path: &str, text: &str| {
        fixture.write(path, text);
        let update = project.invalidate(&[&fixture.path(path)]);
        packages.load_demanded(project, |_| Source::Library);
        update
    };

    // A `node` condition to a file of another value: the graph's target (browser) is the same.
    let update = edit(
        &mut project,
        "package.json",
        r##"{ "imports": { "#c": { "node": "./src/d.js", "default": "./src/c.js" } } }"##,
    );
    let a = project.graph().file(&fixture.path("src/a.tsx")).unwrap();
    assert!(update.dirty.files.contains(&a));
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
    edit(
        &mut project,
        "package.json",
        r##"{ "imports": { "#c": "./src/c.js" } }"##,
    );
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), quiet);
    // The target itself moved.
    edit(
        &mut project,
        "package.json",
        r##"{ "imports": { "#c": "./src/b.ts" } }"##,
    );
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), quiet);

    // A fallback added to the `paths`, then removed.
    edit(
        &mut project,
        "tsconfig.json",
        r##"{ "compilerOptions": { "jsx": "preserve", "paths": { "@/*": ["./gen/*", "./src/*"] } } }"##,
    );
    assert_eq!(reported(&project, &fixture, "src/e.tsx"), OPAQUE);
    edit(&mut project, "tsconfig.json", PATHS);
    assert_eq!(reported(&project, &fixture, "src/e.tsx"), quiet);

    // A config created or removed (a watcher may report an edit as one: `Project::resolve_all`).
    fixture.write(
        "package.json",
        r##"{ "imports": { "#c": { "node": "./src/d.js", "default": "./src/c.js" } } }"##,
    );
    let update = project.resolve_all();
    packages.load_demanded(&mut project, |_| Source::Library);
    assert!(update.dirty.files.contains(&a));
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
}

/// A config created or removed (a watcher may report an edit as one) re-resolves every import
/// (`Project::resolve_all`): with every import resolved up front, the graph's target stays
/// the same file, and the importer is asked again all the same.
#[test]
fn every_import_resolved_again_reaches_the_importer() {
    let fixture = Fixture::new(&[
        ("package.json", r##"{ "imports": { "#c": "./src/c.js" } }"##),
        ("src/c.js", C),
        ("src/d.js", OTHER),
        ("src/a.tsx", &app("#c")),
    ]);
    let (mut project, _) = load_with(&fixture, false);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), KNOWN);
    fixture.write(
        "package.json",
        r##"{ "imports": { "#c": { "node": "./src/d.js", "default": "./src/c.js" } } }"##,
    );
    let update = project.resolve_all();
    let a = project.graph().file(&fixture.path("src/a.tsx")).unwrap();
    assert!(update.dirty.files.contains(&a));
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
}

/// Edits a file the project holds, as a watch or a language server does, then loads what
/// the questions want.
fn edit(
    project: &mut Project<NodeResolver>,
    packages: &mut Packages,
    fixture: &Fixture,
    path: &str,
    text: &str,
) {
    fixture.write(path, text);
    project.update(&fixture.path(path), text);
    packages.load_demanded(project, |_| Source::Library);
}

/// #125 review B1: an import whose conditions name two files is answered from both, but the
/// graph has an edge to one (`browser` → `b.js`). An edit of the other (`n.js`) reaches the
/// importer through the names it reads by alias (`Project::alias_readers`).
#[test]
fn an_edit_of_a_condition_target_the_graph_did_not_pick_reaches_the_importer() {
    let fixture = Fixture::new(&[
        (
            "package.json",
            r##"{ "type": "module", "imports": { "#c": { "browser": "./src/b.js", "default": "./src/n.js" } } }"##,
        ),
        ("src/b.js", C),
        ("src/n.js", C),
        ("src/a.tsx", &app("#c")),
    ]);
    let (mut project, mut packages) = load(&fixture);
    let quiet = KNOWN;
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), quiet);
    edit(&mut project, &mut packages, &fixture, "src/n.js", OTHER);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
    edit(&mut project, &mut packages, &fixture, "src/n.js", C);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), quiet);
    // The name removed from the other file (only the old summary had it), then restored.
    edit(
        &mut project,
        &mut packages,
        &fixture,
        "src/n.js",
        "export const HTML = \"<b>smail_inbox</b>\";\n",
    );
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
    edit(&mut project, &mut packages, &fixture, "src/n.js", C);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), quiet);
}

/// A name no summary holds as a constant is not resolved through its alias (the name filter);
/// once a summary holds it, the readers are asked again and the alias worked out.
#[test]
fn a_name_that_becomes_a_constant_is_asked_again() {
    let fixture = Fixture::new(&[
        ("package.json", r##"{ "imports": { "#c": "./src/c.js" } }"##),
        (
            "src/c.js",
            "export let FLAG = false;\nexport let HTML = \"\";\n",
        ),
        ("src/a.tsx", &app("#c")),
    ]);
    let (mut project, mut packages) = load(&fixture);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
    edit(&mut project, &mut packages, &fixture, "src/c.js", C);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), KNOWN);
    edit(
        &mut project,
        &mut packages,
        &fixture,
        "src/c.js",
        "export let FLAG = false;\nexport let HTML = \"\";\n",
    );
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
}

/// A file created beside the one a constant is read through (#115's one-file rule: `c.js`
/// beside `c.ts`, which Vite takes first) makes the import opaque, and removing it makes it
/// known again: for a project file (`Project::update`, `remove`) and for one the project does
/// not hold (`c.mjs`, `Project::disk_changed`), through a relative import and an alias.
#[test]
fn a_sibling_created_or_removed_reaches_the_importer() {
    for specifier in ["./c", "#c"] {
        let fixture = Fixture::new(&[
            ("package.json", r##"{ "imports": { "#c": "./src/c.ts" } }"##),
            ("src/c.ts", C),
            ("src/a.tsx", &app(specifier)),
        ]);
        let (mut project, mut packages) = load(&fixture);
        let quiet = KNOWN;
        assert_eq!(
            reported(&project, &fixture, "src/a.tsx"),
            quiet,
            "{specifier}"
        );
        // `#c` names `./src/c.ts` with its extension: only `./c` has `c.js` as a candidate.
        if specifier == "./c" {
            edit(&mut project, &mut packages, &fixture, "src/c.js", OTHER);
            assert_eq!(
                reported(&project, &fixture, "src/a.tsx"),
                OPAQUE,
                "{specifier}"
            );
            fixture.remove("src/c.js");
            project.remove(&fixture.path("src/c.js"));
            assert_eq!(
                reported(&project, &fixture, "src/a.tsx"),
                quiet,
                "{specifier}"
            );
            fixture.write("src/c.mjs", OTHER);
            let update = project.disk_changed(&[&fixture.path("src/c.mjs")]);
            let a = project.graph().file(&fixture.path("src/a.tsx")).unwrap();
            assert!(update.dirty.files.contains(&a));
            assert_eq!(
                reported(&project, &fixture, "src/a.tsx"),
                OPAQUE,
                "{specifier}"
            );
            fixture.remove("src/c.mjs");
            project.disk_changed(&[&fixture.path("src/c.mjs")]);
            assert_eq!(
                reported(&project, &fixture, "src/a.tsx"),
                quiet,
                "{specifier}"
            );
        }
    }
    // An extensionless alias target: `c.js` and `c.mjs` are candidates.
    let fixture = Fixture::new(&[
        ("package.json", r##"{ "imports": { "#c": "./src/c" } }"##),
        ("src/c.ts", C),
        ("src/a.tsx", &app("#c")),
    ]);
    let (mut project, mut packages) = load(&fixture);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), KNOWN);
    edit(&mut project, &mut packages, &fixture, "src/c.js", OTHER);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
    fixture.remove("src/c.js");
    project.remove(&fixture.path("src/c.js"));
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), KNOWN);
    fixture.write("src/c.mjs", OTHER);
    project.disk_changed(&[&fixture.path("src/c.mjs")]);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
}

/// A name a constant is read under only through a re-export rename (`export { FLAG as ON }`):
/// the rename appearing makes the name one, and the reader is asked again.
#[test]
fn a_rename_that_makes_a_name_a_constant_is_asked_again() {
    let reader = "import { ON } from \"#m\";\nexport function B(props) {\n  if (typeof ON === \"boolean\" && props.on) return null;\n  return <b>x</b>;\n}\n";
    let fixture = Fixture::new(&[
        ("package.json", r##"{ "imports": { "#m": "./src/m.js" } }"##),
        ("src/c.js", C),
        ("src/m.js", "export let ON = false;\n"),
        ("src/a.tsx", reader),
    ]);
    let (mut project, mut packages) = load(&fixture);
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), OPAQUE);
    edit(
        &mut project,
        &mut packages,
        &fixture,
        "src/m.js",
        "export { FLAG as ON } from \"./c.js\";\n",
    );
    assert_eq!(reported(&project, &fixture, "src/a.tsx"), KNOWN);
}
