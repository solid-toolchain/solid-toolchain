//! Components that insert props in place, across modules (#134): the module summaries' `inplace`
//! lines as the project store hands them to an importer's checks. `solid/prefer-for` offers its
//! `<For>` fix inside an imported component's children only when the exporting module proves
//! that component inserts them in place (#118's rule, `solid_semantic::in_place`) and the
//! import resolves to it as an exported constant's does (#115/#125: relative or proven alias,
//! one candidate file, re-exports and stars followed). An edit of the exporter reaches the
//! importer, on a load, an edit, and through the cache.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use std::sync::Arc;

use solid_project::cache::{MemoryStore, Store};
use solid_project::{Checks, Project, RelativeResolver};

/// Relative imports, and the aliases listed (each proven for every host, as
/// `Resolver::alias_targets` says), with files on disk the project does not hold.
struct Hosts {
    aliases: &'static [(&'static str, &'static [&'static str])],
    disk: &'static [&'static str],
}

const RELATIVE: Hosts = Hosts {
    aliases: &[],
    disk: &[],
};

impl solid_project::Resolver for Hosts {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        match self.aliases.iter().find(|(alias, _)| *alias == specifier) {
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
        self.aliases
            .iter()
            .find(|(alias, _)| *alias == specifier)
            .map(|(_, targets)| targets.iter().map(|target| (*target).to_owned()).collect())
    }

    fn exists_beyond_project(&self, path: &str) -> bool {
        self.disk.contains(&path)
    }
}

/// `solid/prefer-for` alone, in a build attested not to hydrate: a list read from props may be
/// another list on the server, so under hydration not attested off the fix is withheld (#232,
/// `a_list_from_props_is_withheld_under_unknown_hydration`). The rows show no item: one not
/// proven a primitive withholds the fix too (`rows_showing_an_item_not_proven_primitive_are_withheld`).
/// The in-place proofs are what these tests are about.
fn checks() -> Checks {
    checks_under(solid_semantic::host::Known::Known(false))
}

fn checks_under(hydratable: solid_semantic::host::Known<bool>) -> Checks {
    let checks = Checks::default();
    Checks {
        rules: vec![solid_compile::RuleSetting::new(
            solid_compile::check::rule("solid/prefer-for").unwrap(),
            solid_kernel::Severity::Warning,
        )],
        render: solid_semantic::host::RenderConfig {
            hydratable,
            ..checks.render.clone()
        },
        ..checks
    }
}

fn project(hosts: Hosts, files: &[(&str, &str)]) -> Project<Hosts> {
    let mut project = Project::with_checks(hosts, checks());
    project.update_many(files.iter().copied());
    project
}

/// Each `.map` `path` reports, as `covered text: fix offered`.
fn offered<R: solid_project::Resolver>(project: &Project<R>, path: &str) -> Vec<String> {
    let file = project.graph().file(path).unwrap();
    let text = project.text(file).unwrap();
    project
        .local_diagnostics(file)
        .iter()
        .map(|diagnostic| {
            format!(
                "{}: {}",
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize],
                !project.fixes(file, diagnostic).is_empty()
            )
        })
        .collect()
}

/// The importer: one list in `<Box>`'s children (imported from `./ui.jsx`).
const APP: &str = "import { Box } from './ui.jsx';
export function App(props) {
  return <main><Box>{Array.from(props.list).map((item) => <b>-</b>)}</Box></main>;
}
";

const FIXED: &str = "Array.from(props.list).map((item) => <b>-</b>): true";
const WITHHELD: &str = "Array.from(props.list).map((item) => <b>-</b>): false";

const IN_PLACE: &str =
    "export function Box(props) { return <div class=\"box\">{props.children}</div>; }\n";
const PRINTS: &str =
    "export function Box(props) { return <div title={String(props.children)} />; }\n";

/// With hydration not attested, the same proven component's list gets no fix: the server's
/// `props.list` may be another list than the client's (#232).
#[test]
fn a_list_from_props_is_withheld_under_unknown_hydration() {
    let mut p = Project::with_checks(RELATIVE, checks_under(solid_semantic::host::Known::Unknown));
    p.update_many([("/src/ui.jsx", IN_PLACE), ("/src/app.jsx", APP)]);
    assert_eq!(offered(&p, "/src/app.jsx"), [WITHHELD]);
}

/// Rows that show the item of a list not proven to hold primitives get no fix, hydration off:
/// converting an object to text may run its code, once per row `.map` makes again (#232 (b)).
#[test]
fn rows_showing_an_item_not_proven_primitive_are_withheld() {
    let app = APP.replace("<b>-</b>", "<b>{item}</b>");
    let p = project(
        RELATIVE,
        &[("/src/ui.jsx", IN_PLACE), ("/src/app.jsx", &app)],
    );
    assert_eq!(
        offered(&p, "/src/app.jsx"),
        [WITHHELD.replace("<b>-</b>", "<b>{item}</b>")]
    );
}

#[test]
fn an_imported_component_that_inserts_in_place_gets_the_fix() {
    let fixed = |files: &[(&str, &str)]| {
        let p = project(RELATIVE, files);
        assert_eq!(offered(&p, "/src/app.jsx"), [FIXED], "{files:?}");
    };
    fixed(&[("/src/ui.jsx", IN_PLACE), ("/src/app.jsx", APP)]);
    // An arrow; through a chain of local components and in-place built-ins.
    fixed(&[
        (
            "/src/ui.jsx",
            "export const Box = (props) => <section>{props.children}</section>;\n",
        ),
        ("/src/app.jsx", APP),
    ]);
    fixed(&[
        (
            "/src/ui.jsx",
            "import { Show } from 'solid-js';\nfunction Inner(props) { return <p>{props.children}</p>; }\nexport const Box = (props) => <Inner><Show when={props.on}>{props.children}</Show></Inner>;\n",
        ),
        ("/src/app.jsx", APP),
    ]);
    // Through `export *`, a renaming re-export, a local `export { … as … }`, a default.
    fixed(&[
        ("/src/primitives.jsx", IN_PLACE),
        ("/src/ui.jsx", "export * from './primitives.jsx';\n"),
        ("/src/app.jsx", APP),
    ]);
    fixed(&[
        (
            "/src/primitives.jsx",
            "export const Container = (props) => <div>{props.children}</div>;\n",
        ),
        (
            "/src/ui.jsx",
            "export { Container as Box } from './primitives.jsx';\n",
        ),
        ("/src/app.jsx", APP),
    ]);
    fixed(&[
        (
            "/src/ui.jsx",
            "function Card(props) { return <article>{props.children}</article>; }\nexport { Card as Box };\n",
        ),
        ("/src/app.jsx", APP),
    ]);
    fixed(&[
        (
            "/src/ui.jsx",
            "export default function (props) { return <div>{props.children}</div>; }\n",
        ),
        ("/src/app.jsx", &APP.replace("{ Box }", "Box")),
    ]);
    // An attribute prop.
    let p = project(
        RELATIVE,
        &[
            (
                "/src/ui.jsx",
                "export const Box = (props) => <article><header>{props.header}</header></article>;\n",
            ),
            (
                "/src/app.jsx",
                "import { Box } from './ui.jsx';\nexport const App = (props) => <Box header={<ul>{Array.from(props.list).map((item) => <li>-</li>)}</ul>} />;\n",
            ),
        ],
    );
    assert_eq!(
        offered(&p, "/src/app.jsx"),
        ["Array.from(props.list).map((item) => <li>-</li>): true"]
    );
    // An importer's own component inserting in place through the imported one.
    let p = project(
        RELATIVE,
        &[
            ("/src/ui.jsx", IN_PLACE),
            (
                "/src/app.jsx",
                "import { Box } from './ui.jsx';\nfunction Wrap(props) { return <Box>{props.children}</Box>; }\nexport const App = (props) => <Wrap>{Array.from(props.list).map((item) => <b>-</b>)}</Wrap>;\n",
            ),
        ],
    );
    assert_eq!(offered(&p, "/src/app.jsx"), [FIXED]);
}

#[test]
fn what_the_summaries_do_not_prove_stays_withheld() {
    let withheld = |hosts: Hosts, files: &[(&str, &str)]| {
        let p = project(hosts, files);
        assert_eq!(offered(&p, "/src/app.jsx"), [WITHHELD], "{files:?}");
    };
    let box_ = |source: &'static str| [("/src/ui.jsx", source), ("/src/app.jsx", APP)];
    // Reads its children without inserting them, or not only there.
    withheld(RELATIVE, &box_(PRINTS));
    withheld(
        RELATIVE,
        &box_(
            "export function Box(props) { return <div>{props.children}{props.children}</div>; }\n",
        ),
    );
    withheld(
        RELATIVE,
        &box_(
            "import { children } from 'solid-js';\nexport function Box(props) { const c = children(() => props.children); return <div>{c()}</div>; }\n",
        ),
    );
    withheld(
        RELATIVE,
        &box_(
            "export function Box(props) { return <div>{props.children}{String(arguments[0].children)}</div>; }\n",
        ),
    );
    withheld(
        RELATIVE,
        &box_(
            "export function Box(props) { const p = arguments[0]; return <div title={String(p.children)}>{props.children}</div>; }\n",
        ),
    );
    withheld(
        RELATIVE,
        &box_("export function Box({ children }) { return <div>{children}</div>; }\n"),
    );
    withheld(
        RELATIVE,
        &box_("export function Box(props) { return <div {...props}>{props.children}</div>; }\n"),
    );
    withheld(
        RELATIVE,
        &box_("export function Box(props) { return <>{props.children}</>; }\n"),
    );
    withheld(
        RELATIVE,
        &box_("export async function Box(props) { return <div>{props.children}</div>; }\n"),
    );
    // Rebound: the binding written, or redeclared.
    withheld(
        RELATIVE,
        &box_(
            "export function Box(props) { return <div>{props.children}</div>; }\nBox = (props) => <div title={String(props.children)} />;\n",
        ),
    );
    // #141 B2: a type-only re-export holds the name (in TypeScript's view it shadows the
    // star), but erased at run time, the star's printing `Box` is the value.
    for reexport in [
        "export type { Box } from './a.jsx';\n",
        "export { type Box } from './a.jsx';\n",
    ] {
        withheld(
            RELATIVE,
            &[
                ("/src/a.jsx", IN_PLACE),
                ("/src/b.jsx", PRINTS),
                (
                    "/src/ui.ts",
                    format!("{reexport}export * from './b.jsx';\n").leak(),
                ),
                (
                    "/src/app.jsx",
                    APP.replace("'./ui.jsx'", "'./ui.ts'").leak(),
                ),
            ],
        );
    }
    // #141 B1: a named default function, rebound, reached through `export { default as Box }`.
    withheld(
        RELATIVE,
        &[
            (
                "/src/d.jsx",
                "export default function Box(props) { return <div>{props.children}</div>; }\nBox = (props) => <div title={String(props.children)} />;\n",
            ),
            ("/src/ui.jsx", "export { default as Box } from './d.jsx';\n"),
            ("/src/app.jsx", APP),
        ],
    );
    // Local transitivity only: an import the exporter renders proves nothing there.
    withheld(
        RELATIVE,
        &[
            ("/src/inner.jsx", IN_PLACE.replace("Box", "Inner").leak()),
            (
                "/src/ui.jsx",
                "import { Inner } from './inner.jsx';\nexport const Box = (props) => <Inner>{props.children}</Inner>;\n",
            ),
            ("/src/app.jsx", APP),
        ],
    );
    // Another JSX transform; `eval`; a `"use server"` module.
    withheld(
        RELATIVE,
        &box_(
            "/** @jsxImportSource preact */\nexport function Box(props) { return <div>{props.children}</div>; }\n",
        ),
    );
    withheld(
        RELATIVE,
        &box_(
            "export function Box(props) { eval('props.children'); return <div>{props.children}</div>; }\n",
        ),
    );
    withheld(
        RELATIVE,
        &box_(
            "'use server';\nexport function Box(props) { return <div>{props.children}</div>; }\n",
        ),
    );
    // The importer's side: a spread on the tag; a namespace import (a member tag); a bare
    // package; a specifier two files could answer.
    withheld(
        RELATIVE,
        &[
            ("/src/ui.jsx", IN_PLACE),
            (
                "/src/app.jsx",
                "import { Box } from './ui.jsx';\nexport const App = (props) => <Box {...props}>{Array.from(props.list).map((item) => <b>-</b>)}</Box>;\n",
            ),
        ],
    );
    withheld(
        RELATIVE,
        &[
            ("/src/ui.jsx", IN_PLACE),
            (
                "/src/app.jsx",
                "import * as ui from './ui.jsx';\nexport const App = (props) => <ui.Box>{Array.from(props.list).map((item) => <b>-</b>)}</ui.Box>;\n",
            ),
        ],
    );
    withheld(
        RELATIVE,
        &[
            ("/node_modules/ui/index.jsx", IN_PLACE),
            ("/src/app.jsx", &APP.replace("'./ui.jsx'", "'ui'")),
        ],
    );
    withheld(
        Hosts {
            aliases: &[],
            disk: &["/src/ui.js"],
        },
        &[
            ("/src/ui.jsx", IN_PLACE),
            ("/src/app.jsx", &APP.replace("'./ui.jsx'", "'./ui'")),
        ],
    );
}

#[test]
fn an_alias_every_host_agrees_on_is_followed() {
    let check = |aliases: &'static [(&'static str, &'static [&'static str])],
                 files: &[(&str, &str)],
                 expected: &str| {
        let p = project(Hosts { aliases, disk: &[] }, files);
        assert_eq!(offered(&p, "/src/app.jsx"), [expected], "{aliases:?}");
    };
    let app = APP.replace("'./ui.jsx'", "'#ui'");
    check(
        &[("#ui", &["/src/ui.jsx"])],
        &[("/src/ui.jsx", IN_PLACE), ("/src/app.jsx", &app)],
        FIXED,
    );
    // Conditions that pick files proving different things.
    check(
        &[("#ui", &["/src/ui.jsx", "/src/node.jsx"])],
        &[
            ("/src/ui.jsx", IN_PLACE),
            ("/src/node.jsx", PRINTS),
            ("/src/app.jsx", &app),
        ],
        WITHHELD,
    );
    check(
        &[("#ui", &["/src/ui.jsx", "/src/node.jsx"])],
        &[
            ("/src/ui.jsx", IN_PLACE),
            ("/src/node.jsx", IN_PLACE),
            ("/src/app.jsx", &app),
        ],
        FIXED,
    );
    // The importer has no edge to the target its graph did not pick: an edit there reaches
    // it through the by-name index (#125 B1).
    let mut p = project(
        Hosts {
            aliases: &[("#ui", &["/src/ui.jsx", "/src/node.jsx"])],
            disk: &[],
        },
        &[
            ("/src/ui.jsx", IN_PLACE),
            ("/src/node.jsx", PRINTS),
            ("/src/app.jsx", &app),
        ],
    );
    assert_eq!(offered(&p, "/src/app.jsx"), [WITHHELD]);
    p.update("/src/node.jsx", IN_PLACE);
    assert_eq!(offered(&p, "/src/app.jsx"), [FIXED]);
    p.update("/src/node.jsx", PRINTS);
    assert_eq!(offered(&p, "/src/app.jsx"), [WITHHELD]);
}

#[test]
fn an_edit_of_the_exporter_reaches_the_importer() {
    let mut p = project(
        RELATIVE,
        &[
            ("/src/primitives.jsx", IN_PLACE),
            ("/src/ui.jsx", "export * from './primitives.jsx';\n"),
            ("/src/app.jsx", APP),
        ],
    );
    assert_eq!(offered(&p, "/src/app.jsx"), [FIXED]);
    p.update("/src/primitives.jsx", PRINTS);
    assert_eq!(offered(&p, "/src/app.jsx"), [WITHHELD]);
    p.update("/src/primitives.jsx", IN_PLACE);
    assert_eq!(offered(&p, "/src/app.jsx"), [FIXED]);
    // The barrel loses the star, then gets it back.
    p.update("/src/ui.jsx", "export const Box = () => null;\n");
    assert_eq!(offered(&p, "/src/app.jsx"), [WITHHELD]);
    p.update("/src/ui.jsx", "export * from './primitives.jsx';\n");
    assert_eq!(offered(&p, "/src/app.jsx"), [FIXED]);
    // The exporter removed, then back.
    p.remove("/src/primitives.jsx");
    assert_eq!(offered(&p, "/src/app.jsx"), [WITHHELD]);
    p.update("/src/primitives.jsx", IN_PLACE);
    assert_eq!(offered(&p, "/src/app.jsx"), [FIXED]);
    // A body edit that keeps the proof keeps the summary.
    p.update(
        "/src/primitives.jsx",
        &IN_PLACE.replace("class=\"box\"", "class=\"other\""),
    );
    assert_eq!(offered(&p, "/src/app.jsx"), [FIXED]);
}

/// A warm load from the cache keeps what the cold load found, and a cached result recorded
/// under other answers is not taken for the current ones.
#[test]
fn cached_results_hold_only_under_their_answers() {
    let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
    let load = |ui: &str| {
        let mut project = Project::with_checks(RELATIVE, checks());
        project.set_store(Some(store.clone()));
        project.update_many([("/src/ui.jsx", ui), ("/src/app.jsx", APP)]);
        offered(&project, "/src/app.jsx")
    };
    assert_eq!(load(IN_PLACE), [FIXED]);
    assert_eq!(load(IN_PLACE), [FIXED]);
    assert_eq!(load(PRINTS), [WITHHELD]);
    assert_eq!(load(IN_PLACE), [FIXED]);
}

/// n modules exporting a component each, and n importers of one barrel: each answer costs a
/// lookup in the declaring module's summary, never a pass over the others (counted work).
#[test]
fn answers_are_linear_in_exports_and_importers() {
    let files = |n: usize| {
        let mut files = Vec::new();
        let mut barrel = String::new();
        for index in 0..n {
            files.push((
                format!("/src/ui{index}.jsx"),
                format!("export const Box{index} = (props) => <div>{{props.children}}</div>;\n"),
            ));
            barrel.push_str(&format!("export * from './ui{index}.jsx';\n"));
        }
        files.push(("/src/ui.js".to_owned(), barrel));
        for index in 0..n {
            files.push((
                format!("/src/app{index}.jsx"),
                format!(
                    "import {{ Box{index} }} from './ui.js';\nexport const App{index} = (props) => <Box{index}>{{Array.from(props.list).map((item) => <b>{{item}}</b>)}}</Box{index}>;\n"
                ),
            ));
        }
        files
    };
    scaling::assert_linear(
        "project, n exported components and n importers",
        16,
        files,
        |files| {
            let mut project = Project::with_checks(RELATIVE, checks());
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
