//! Exported constants in the module summaries (ARCHITECTURE.md D8's `const` lines) as the
//! project store hands them to an importer's checks: an imported constant is as known as a
//! local one (`components-return-once`, `jsx-no-script-url`, `no-innerhtml`), and nothing else
//! is (`export let`, `declare const`, a declaration file, a cycle, an `export *` collision, a
//! step the graph may resolve otherwise than a loader). An edit of the exporter reaches the
//! importer (its checks are processed again), on a load, an edit, and through the cache.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use std::sync::Arc;

use solid_project::cache::{MemoryStore, Store};
use solid_project::{Checks, Project, RelativeResolver};

/// Relative imports; JavaScript is checked by no TypeScript program, so the gated rules report
/// in `.jsx` files.
struct NoChecking;

impl solid_project::Resolver for NoChecking {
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

const RULES: [&str; 3] = [
    "solid/components-return-once",
    "solid/jsx-no-script-url",
    "solid/no-innerhtml",
];

fn checks() -> Checks {
    Checks {
        rules: RULES
            .iter()
            .map(|id| {
                solid_compile::RuleSetting::new(
                    solid_compile::check::rule(id).unwrap(),
                    solid_kernel::Severity::Warning,
                )
            })
            .collect(),
        ..Checks::default()
    }
}

fn project(files: &[(&str, &str)]) -> Project<NoChecking> {
    let mut project = Project::with_checks(NoChecking, checks());
    project.update_many(files.iter().copied());
    project
}

/// The rules `path` reports, as `rule: covered text`: the file's own, and those settled with
/// the cross-module results (an exported component's props, PR2 X1: none of these fixtures
/// sits in a repository, so the project host proves no importer's sites, and they stand).
fn reported<R: solid_project::Resolver>(project: &Project<R>, path: &str) -> Vec<String> {
    let file = project.graph().file(path).unwrap();
    let text = project.text(file).unwrap();
    project
        .local_diagnostics(file)
        .iter()
        .chain(project.cross_diagnostics(file))
        .map(|diagnostic| {
            format!(
                "{}: {}",
                diagnostic.code,
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize]
            )
        })
        .collect()
}

/// The probe: `components-return-once` reports the guard only where a prop decides it (a
/// condition proven able to change), and `props.on` is read only when `!FEATURE` is known
/// true. So the report says the importer reads `FEATURE` as the constant `false`
/// ([`PROVEN`]); where the summaries prove nothing, the condition is unknown and silent
/// ([`UNPROVEN`]).
const APP: &str = "import { FEATURE } from './flags.js';
export function App(props) {
  if (!FEATURE && props.on) return null;
  return <div />;
}
";

const RETURN: &str = "solid/components-return-once: return null;";
/// `FEATURE` read as the constant `false`.
const PROVEN: [&str; 1] = [RETURN];
/// `FEATURE` not known.
const UNPROVEN: [&str; 0] = [];

#[test]
fn an_imported_false_flag_is_constant() {
    let p = project(&[
        ("/src/flags.js", "export const FEATURE = false;\n"),
        ("/src/app.jsx", APP),
    ]);
    assert_eq!(reported(&p, "/src/app.jsx"), PROVEN);
    // A local `const` of the same value: the same answer.
    let local = project(&[(
        "/src/app.jsx",
        "const FEATURE = false;\nexport function App(props) {\n  if (!FEATURE && props.on) return null;\n  return <div />;\n}\n",
    )]);
    assert_eq!(reported(&local, "/src/app.jsx"), PROVEN);
}

#[test]
fn what_the_summaries_do_not_prove_stays_opaque() {
    let opaque = |files: &[(&str, &str)]| {
        let p = project(files);
        assert_eq!(reported(&p, "/src/app.jsx"), UNPROVEN, "{files:?}");
    };
    // A live binding, an ambient one, a value no fold knows.
    opaque(&[
        ("/src/flags.js", "export let FEATURE = false;\n"),
        ("/src/app.jsx", APP),
    ]);
    opaque(&[
        ("/src/flags.js", "export var FEATURE = false;\n"),
        ("/src/app.jsx", APP),
    ]);
    opaque(&[
        ("/src/flags.ts", "export declare const FEATURE: false;\n"),
        ("/src/app.jsx", &APP.replace("'./flags.js'", "'./flags.ts'")),
    ]);
    opaque(&[
        ("/src/flags.js", "export const FEATURE = globalThis.flag;\n"),
        ("/src/app.jsx", APP),
    ]);
    // A declaration file's `const` is ambient, however it is written.
    opaque(&[
        ("/src/flags.d.ts", "export const FEATURE = false;\n"),
        (
            "/src/app.jsx",
            &APP.replace("'./flags.js'", "'./flags.d.ts'"),
        ),
    ]);
    // A cycle of re-exports.
    opaque(&[
        ("/src/a.js", "export { FEATURE } from './b.js';\n"),
        ("/src/b.js", "export { FEATURE } from './a.js';\n"),
        ("/src/app.jsx", &APP.replace("'./flags.js'", "'./a.js'")),
    ]);
    // Two `export *` providing the name from different places: exported by neither.
    opaque(&[
        ("/src/one.js", "export const FEATURE = false;\n"),
        ("/src/two.js", "export const FEATURE = false;\n"),
        (
            "/src/flags.js",
            "export * from './one.js';\nexport * from './two.js';\n",
        ),
        ("/src/app.jsx", APP),
    ]);
    // An import the graph does not resolve, and one that is no relative path (a loader may
    // resolve it to another file than the graph's).
    opaque(&[("/src/app.jsx", APP)]);
    opaque(&[
        ("/src/flags.js", "export const FEATURE = false;\n"),
        (
            "/src/app.jsx",
            &APP.replace("'./flags.js'", "'/src/flags.js'"),
        ),
    ]);
    // A namespace import's member is a member read, not a binding.
    opaque(&[
        ("/src/flags.js", "export const FEATURE = false;\n"),
        (
            "/src/app.jsx",
            "import * as flags from './flags.js';\nexport function App(props) {\n  if (!flags.FEATURE && props.on) return null;\n  return <div />;\n}\n",
        ),
    ]);
}

#[test]
fn re_exports_and_renames_reach_the_declaration() {
    for barrel in [
        "export * from './flags.js';\n",
        "export { FEATURE } from './flags.js';\n",
        "import { FEATURE } from './flags.js';\nexport { FEATURE };\n",
        "export { OFF as FEATURE } from './flags.js';\n",
    ] {
        let p = project(&[
            (
                "/src/flags.js",
                "export const FEATURE = false;\nexport const OFF = FEATURE;\n",
            ),
            ("/src/index.js", barrel),
            ("/src/app.jsx", &APP.replace("'./flags.js'", "'./index.js'")),
        ]);
        assert_eq!(reported(&p, "/src/app.jsx"), PROVEN, "{barrel}");
    }
    // A default export, renamed on import.
    let p = project(&[
        (
            "/src/flags.js",
            "const FEATURE = false;\nexport default FEATURE;\n",
        ),
        ("/src/app.jsx", &APP.replace("{ FEATURE }", "FEATURE")),
    ]);
    assert_eq!(reported(&p, "/src/app.jsx"), PROVEN);
}

/// #141 B2 (a bug since #115): a type-only re-export provides no value. It holds the name in
/// TypeScript's view, shadowing the star that provides it, but TypeScript erases it, so at run
/// time the star's `FEATURE` (unknown here) is the one read: no answer, never `a`'s `false`.
#[test]
fn a_type_only_re_export_is_no_constant() {
    for reexport in [
        "export type { FEATURE } from './a.js';\n",
        "export { type FEATURE } from './a.js';\n",
    ] {
        let p = project(&[
            ("/src/a.js", "export const FEATURE = false;\n"),
            ("/src/b.js", "export const FEATURE = globalThis.flag;\n"),
            (
                "/src/index.ts",
                &format!("{reexport}export * from './b.js';\n"),
            ),
            ("/src/app.jsx", &APP.replace("'./flags.js'", "'./index.ts'")),
        ]);
        assert_eq!(reported(&p, "/src/app.jsx"), UNPROVEN, "{reexport}");
        // Alone, too: the import fails to link (no value named so), never `false`.
        let p = project(&[
            ("/src/a.js", "export const FEATURE = false;\n"),
            ("/src/index.ts", reexport),
            ("/src/app.jsx", &APP.replace("'./flags.js'", "'./index.ts'")),
        ]);
        assert_eq!(reported(&p, "/src/app.jsx"), UNPROVEN, "{reexport} alone");
    }
}

/// #107's treatment of a read of the build's environment, through an import: one value per
/// build, never a change, so nothing is reported (no condition proven able to change).
#[test]
fn an_imported_environment_read_is_constant_per_build() {
    let p = project(&[
        ("/src/env.js", "export const DEV = import.meta.env.DEV;\n"),
        (
            "/src/app.jsx",
            "import { DEV } from './env.js';\nexport function App() {\n  if (DEV) return null;\n  return <div />;\n}\n",
        ),
    ]);
    assert_eq!(reported(&p, "/src/app.jsx"), Vec::<String>::new());
}

/// C3 (b): `isServer` of `@solidjs/web` re-exported by named re-exports, renamed or not, reads
/// as the import itself (per build); a star, a declaration file, a `"use server"` module, a
/// local `const` of it or another package's `isServer` proves nothing.
#[test]
fn a_reexported_is_server_reads_as_the_import() {
    use solid_semantic::values::Exported;
    let imported = |files: &[(&str, &str)], name: &str| {
        let p = project(files);
        let app = p.graph().file("/src/app.jsx").expect("the app");
        p.imported(app, "./env.js", name)
    };
    let app = (
        "/src/app.jsx",
        "import { onServer } from './env.js';\nexport const x = onServer;\n",
    );
    for env in [
        "export { isServer as onServer } from '@solidjs/web';\n",
        "import { isServer } from '@solidjs/web';\nexport { isServer as onServer };\n",
        "export { onServer } from './inner.js';\n",
    ] {
        let found = imported(
            &[
                ("/src/env.js", env),
                (
                    "/src/inner.js",
                    "export { isServer as onServer } from '@solidjs/web';\n",
                ),
                app,
            ],
            "onServer",
        );
        assert_eq!(found, Some(Exported::IsServer), "{env}");
    }
    for env in [
        "export * from '@solidjs/web';\nexport const onServer = 1;\n",
        "import { isServer } from '@solidjs/web';\nexport const onServer = isServer;\n",
        "export { isServer as onServer } from 'solid-js';\n",
        "export { isDev as onServer } from '@solidjs/web';\n",
        "'use server';\nexport { isServer as onServer } from '@solidjs/web';\n",
        "export { onServer } from './cycle.js';\n",
    ] {
        let found = imported(
            &[
                ("/src/env.js", env),
                ("/src/cycle.js", "export { onServer } from './env.js';\n"),
                app,
            ],
            "onServer",
        );
        assert_ne!(found, Some(Exported::IsServer), "{env}");
    }
    // A star alone: not followed.
    let found = imported(
        &[("/src/env.js", "export * from '@solidjs/web';\n"), app],
        "isServer",
    );
    assert_eq!(found, None);
}

const LINK: &str = "import { HREF } from './links.js';
export const Link = () => <a href={HREF}>go</a>;
";

#[test]
fn an_imported_script_url_is_reported() {
    let p = project(&[
        (
            "/src/links.js",
            "export const HREF = 'javascript:void(0)';\n",
        ),
        ("/src/link.jsx", LINK),
    ]);
    assert_eq!(
        reported(&p, "/src/link.jsx"),
        ["solid/jsx-no-script-url: href={HREF}"]
    );
    // Not proven: no report (a missed report, never a false one).
    let p = project(&[
        ("/src/links.js", "export let HREF = 'javascript:void(0)';\n"),
        ("/src/link.jsx", LINK),
    ]);
    assert_eq!(reported(&p, "/src/link.jsx"), Vec::<String>::new());
}

const ICON: &str = "import { ICON } from './icons.js';
export const Icon = () => <i innerHTML={ICON} />;
";

#[test]
fn an_imported_constant_string_is_static_markup() {
    let p = project(&[
        (
            "/src/icons.js",
            "export const ICON = '<svg viewBox=\"0 0 1 1\"></svg>';\n",
        ),
        ("/src/icon.jsx", ICON),
    ]);
    assert_eq!(reported(&p, "/src/icon.jsx"), Vec::<String>::new());
    let p = project(&[
        ("/src/icons.js", "export let ICON = '<svg></svg>';\n"),
        ("/src/icon.jsx", ICON),
    ]);
    assert_eq!(reported(&p, "/src/icon.jsx").len(), 1);
}

/// The exporter's edit reaches the importer: its checks are processed again when the answer
/// it read moved (the D8 cutoff made it dirty), and only then.
#[test]
fn an_edit_of_the_exporter_reaches_the_importer() {
    let mut p = project(&[
        ("/src/flags.js", "export const FEATURE = false;\n"),
        ("/src/app.jsx", APP),
        (
            "/src/links.js",
            "export const HREF = 'https://example.com';\n",
        ),
        ("/src/link.jsx", LINK),
    ]);
    assert_eq!(reported(&p, "/src/app.jsx"), PROVEN);
    assert_eq!(reported(&p, "/src/link.jsx"), Vec::<String>::new());
    p.update("/src/flags.js", "export let FEATURE = false;\n");
    assert_eq!(reported(&p, "/src/app.jsx"), UNPROVEN);
    p.update("/src/flags.js", "export const FEATURE = false;\n");
    assert_eq!(reported(&p, "/src/app.jsx"), PROVEN);
    // A value edit alone.
    p.update(
        "/src/links.js",
        "export const HREF = 'javascript:alert(1)';\n",
    );
    assert_eq!(
        reported(&p, "/src/link.jsx"),
        ["solid/jsx-no-script-url: href={HREF}"]
    );
    p.update("/src/links.js", "export const HREF = '#top';\n");
    assert_eq!(reported(&p, "/src/link.jsx"), Vec::<String>::new());
    // The exporter removed, then back.
    p.remove("/src/flags.js");
    assert_eq!(reported(&p, "/src/app.jsx"), UNPROVEN);
    p.update("/src/flags.js", "export const FEATURE = false;\n");
    assert_eq!(reported(&p, "/src/app.jsx"), PROVEN);
    // The importer's own edit reads the summaries the store holds.
    p.update("/src/app.jsx", &APP.replace("<div />", "<span />"));
    assert_eq!(reported(&p, "/src/app.jsx"), PROVEN);
}

/// A warm load from the cache keeps what the cold load found, and a cached result recorded
/// under other answers is not taken for the current ones.
#[test]
fn cached_results_hold_only_under_their_answers() {
    let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
    let load = |flags: &str| {
        let mut project = Project::with_checks(NoChecking, checks());
        project.set_store(Some(store.clone()));
        project.update_many([("/src/flags.js", flags), ("/src/app.jsx", APP)]);
        reported(&project, "/src/app.jsx")
    };
    assert_eq!(load("export const FEATURE = false;\n"), PROVEN);
    assert_eq!(load("export const FEATURE = false;\n"), PROVEN);
    // The importer's entry is the same text: its answer moved.
    assert_eq!(load("export let FEATURE = false;\n"), UNPROVEN);
    assert_eq!(load("export const FEATURE = false;\n"), PROVEN);
}

/// n modules exporting a constant each, and n importers of one barrel: each answer costs a
/// lookup in the declaring module's summary, never a pass over the others (counted work,
/// `solid_kernel::work`).
#[test]
fn answers_are_linear_in_exports_and_importers() {
    let files = |n: usize| {
        let mut files = Vec::new();
        let mut constants = String::new();
        for index in 0..n {
            constants.push_str(&format!("export const F{index} = {};\n", index % 2 == 0));
        }
        files.push(("/src/flags.js".to_owned(), constants));
        for index in 0..n {
            files.push((
                format!("/src/app{index}.jsx"),
                format!(
                    "import {{ F{index} }} from './flags.js';\nexport function App{index}() {{\n  if (!F{index}) return null;\n  return <div />;\n}}\n"
                ),
            ));
        }
        files
    };
    scaling::assert_linear(
        "project, n exported constants and n importers",
        16,
        files,
        |files| {
            let mut project = Project::with_checks(NoChecking, checks());
            project.update_many(
                files
                    .iter()
                    .map(|(path, text)| (path.as_str(), text.as_str())),
            );
            let first = project.graph().file("/src/app0.jsx").unwrap();
            project.local_diagnostics(first).len()
        },
    );
}

/// A host with files on disk the project does not hold (a gitignored emit, a `.mjs`, a
/// `package.json`): `Resolver::exists_beyond_project`.
struct Disk(&'static [&'static str]);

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
        self.0.contains(&path)
    }
}

const SCRIPT: &str = "import { U } from './flags';
export const A = () => <a href={'' + U}>x</a>;
";

/// #115 B1: where two files could answer one specifier, the hosts disagree (Vite takes
/// `flags.js` before `flags.ts` and reads a directory's `package.json`; TypeScript and esbuild
/// do neither): no answer, so no report from the file the graph picked.
#[test]
fn a_specifier_two_files_could_answer_is_opaque() {
    let silent = |files: &[(&str, &str)], disk: &'static [&'static str]| {
        let mut project = Project::with_checks(Disk(disk), checks());
        project.update_many(files.iter().copied());
        assert_eq!(
            reported(&project, "/src/App.jsx"),
            Vec::<String>::new(),
            "{files:?} {disk:?}"
        );
    };
    let script = "export const U = 'javascript:alert(1)';\n";
    let safe = "export const U = '/safe';\n";
    silent(
        &[
            ("/src/flags.ts", script),
            ("/src/flags.js", safe),
            ("/src/App.jsx", SCRIPT),
        ],
        &[],
    );
    silent(
        &[
            ("/src/flags.ts", safe),
            ("/src/flags.tsx", script),
            ("/src/App.jsx", SCRIPT),
        ],
        &[],
    );
    // A directory whose `package.json` points away from `index.ts`.
    silent(
        &[
            ("/src/flags/index.ts", script),
            ("/src/flags/real.js", safe),
            ("/src/App.jsx", SCRIPT),
        ],
        &["/src/flags/package.json"],
    );
    // A file the project does not hold: a gitignored emit, a `.mjs`.
    silent(
        &[("/src/flags.ts", script), ("/src/App.jsx", SCRIPT)],
        &["/src/flags.js"],
    );
    silent(
        &[("/src/flags.ts", script), ("/src/App.jsx", SCRIPT)],
        &["/src/flags.mjs"],
    );
    // A file beside a directory with an `index`: hosts differ on it too (no answer).
    silent(
        &[
            ("/src/flags.ts", script),
            ("/src/flags/index.ts", safe),
            ("/src/App.jsx", SCRIPT),
        ],
        &[],
    );
    // An extension written: `./flags.js` is `flags.ts` for TypeScript, `flags.js` for a host
    // that takes the path as written.
    silent(
        &[
            ("/src/flags.ts", script),
            ("/src/flags.js", safe),
            ("/src/App.jsx", &SCRIPT.replace("'./flags'", "'./flags.js'")),
        ],
        &[],
    );
    // Through a re-export whose specifier two files could answer.
    silent(
        &[
            ("/src/flags.ts", script),
            ("/src/flags.js", safe),
            ("/src/index.ts", "export { U } from './flags';\n"),
            ("/src/App.jsx", &SCRIPT.replace("'./flags'", "'./index'")),
        ],
        &[],
    );
    // One candidate each: answered.
    let reported_one = |files: &[(&str, &str)], disk: &'static [&'static str]| {
        let mut project = Project::with_checks(Disk(disk), checks());
        project.update_many(files.iter().copied());
        assert_eq!(reported(&project, "/src/App.jsx").len(), 1, "{files:?}");
    };
    reported_one(&[("/src/flags.ts", script), ("/src/App.jsx", SCRIPT)], &[]);
    reported_one(
        &[("/src/flags/index.ts", script), ("/src/App.jsx", SCRIPT)],
        &[],
    );
    reported_one(
        &[
            ("/src/flags.ts", script),
            ("/src/App.jsx", &SCRIPT.replace("'./flags'", "'./flags.js'")),
        ],
        &[],
    );
}

/// #115 B2: a module-level `"use server"` file's exports are server references on the client.
#[test]
fn a_use_server_modules_exports_are_no_constants() {
    let p = project(&[
        (
            "/src/server.ts",
            "\"use server\";\nexport const U = 'javascript:alert(1)';\n",
        ),
        ("/src/App.jsx", &SCRIPT.replace("'./flags'", "'./server'")),
    ]);
    assert_eq!(reported(&p, "/src/App.jsx"), Vec::<String>::new());
}

/// Near misses that hold: a local `const` beside a re-export of the same name is the
/// re-export's (the summary keeps declared names only), and a hoisted `var` read before its
/// assignment is no constant.
#[test]
fn near_misses_read_the_runtime_binding() {
    let p = project(&[
        ("/src/f.js", "export const U = '/safe';\n"),
        (
            "/src/flags.js",
            "const U = 'javascript:alert(1)';\nexport { U } from './f.js';\n",
        ),
        ("/src/App.jsx", SCRIPT),
    ]);
    assert_eq!(reported(&p, "/src/App.jsx"), Vec::<String>::new());
    let p = project(&[
        (
            "/src/flags.js",
            "export const U = 'javascript:' + v;\nvar v = 'x';\n",
        ),
        ("/src/App.jsx", SCRIPT),
    ]);
    assert_eq!(reported(&p, "/src/App.jsx"), Vec::<String>::new());
}

/// A host whose aliases are given (`Resolver::alias_targets`): each maps its specifier to the
/// targets listed, and the graph resolves it to the first file that exists under the first.
struct Aliases(&'static [(&'static str, &'static [&'static str])]);

impl solid_project::Resolver for Aliases {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        match self.0.iter().find(|(alias, _)| *alias == specifier) {
            Some((_, targets)) => {
                RelativeResolver::default().resolve("/x", &format!(".{}", targets[0]), files)
            }
            None => RelativeResolver::default().resolve(importer, specifier, files),
        }
    }

    fn js_programs(&self, _: &str) -> solid_project::JsPrograms {
        solid_project::JsPrograms::Unchecked
    }

    fn alias_targets(&self, _: &str, specifier: &str) -> Option<Vec<String>> {
        self.0
            .iter()
            .find(|(alias, _)| *alias == specifier)
            .map(|(_, targets)| targets.iter().map(|target| (*target).to_owned()).collect())
    }
}

/// An alias is followed where every target names one file, the graph's target among them,
/// and (for the import itself) every one holds the same constant; a re-export hop only where
/// it names one file. A non-relative specifier no alias proves stays opaque.
#[test]
fn an_alias_reads_a_constant_every_host_agrees_on() {
    let check = |aliases: &'static [(&'static str, &'static [&'static str])],
                 files: &[(&str, &str)],
                 expected: &[&str]| {
        let mut project = Project::with_checks(Aliases(aliases), checks());
        project.update_many(files.iter().copied());
        assert_eq!(
            reported(&project, "/src/app.jsx"),
            expected,
            "{aliases:?} {files:?}"
        );
    };
    let app = |specifier: &str| APP.replace("'./flags.js'", &format!("'{specifier}'"));
    let off = "export const FEATURE = false;\n";
    let on = "export const FEATURE = true;\n";
    // One target; two of the same value; an extension's TypeScript sibling.
    check(
        &[("#f", &["/src/flags.js"])],
        &[("/src/flags.js", off), ("/src/app.jsx", &app("#f"))],
        &PROVEN,
    );
    check(
        &[("#f", &["/src/flags.js", "/src/node.js"])],
        &[
            ("/src/flags.js", off),
            ("/src/node.js", off),
            ("/src/app.jsx", &app("#f")),
        ],
        &PROVEN,
    );
    check(
        &[("@/flags", &["/src/flags.js"])],
        &[("/src/flags.ts", off), ("/src/app.jsx", &app("@/flags"))],
        &PROVEN,
    );
    // Two targets of different values; one target that names two files; one the project does
    // not hold; no alias proven (a bare package).
    check(
        &[("#f", &["/src/flags.js", "/src/node.js"])],
        &[
            ("/src/flags.js", off),
            ("/src/node.js", on),
            ("/src/app.jsx", &app("#f")),
        ],
        &UNPROVEN,
    );
    check(
        &[("#f", &["/src/flags"])],
        &[
            ("/src/flags.js", off),
            ("/src/flags.ts", off),
            ("/src/app.jsx", &app("#f")),
        ],
        &UNPROVEN,
    );
    check(
        &[("#f", &["/src/flags.js", "/src/gone.js"])],
        &[("/src/flags.js", off), ("/src/app.jsx", &app("#f"))],
        &UNPROVEN,
    );
    check(
        &[],
        &[("/src/flags.js", off), ("/src/app.jsx", &app("flags"))],
        &UNPROVEN,
    );
    // Re-export hops: through one target; not through two, even of the same value.
    check(
        &[("#f", &["/src/flags.js"])],
        &[
            ("/src/flags.js", off),
            ("/src/mid.js", "export { FEATURE } from '#f';\n"),
            ("/src/app.jsx", &app("./mid.js")),
        ],
        &PROVEN,
    );
    check(
        &[("#f", &["/src/flags.js", "/src/node.js"])],
        &[
            ("/src/flags.js", off),
            ("/src/node.js", off),
            ("/src/mid.js", "export * from '#f';\n"),
            ("/src/app.jsx", &app("./mid.js")),
        ],
        &UNPROVEN,
    );
}
