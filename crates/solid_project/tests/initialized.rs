//! Whether an import's binding is initialized where the importer reads it (research F1,
//! `query::ConstantQuery::initialized`): `hoisted` (a function declaration's, through ES modules
//! alone, even inside an import cycle), `evaluated` (the importer in no import cycle over a
//! complete closure), or nothing. `solid_equiv`'s `imports_initialized` runs the shapes under
//! Vite and Node.

use solid_project::query::{ConstantQuery, initialized_key};
use solid_project::{Project, RelativeResolver};
use solid_summary::Fact;

fn answer(files: &[(&str, &str)], specifier: &str, name: &str) -> Option<&'static str> {
    let mut project = Project::new(RelativeResolver::default());
    project.update_many(files.iter().copied());
    let importer = project.graph().file("/p/i.js").expect("an importer");
    let fact = ConstantQuery::new(project.graph(), &project).fact(
        importer,
        specifier,
        &initialized_key(name),
    );
    match fact {
        Some(Fact::Hoisted) => Some("hoisted"),
        Some(Fact::Evaluated) => Some("evaluated"),
        None => None,
        Some(other) => panic!("{other:?}"),
    }
}

const IMPORTER: &str = "import { C } from \"./t.js\";\nexport function App() { return C; }\n";

#[test]
fn acyclic_and_cyclic_bindings() {
    // An acyclic `const`: its module finishes first.
    assert_eq!(
        answer(
            &[("/p/i.js", IMPORTER), ("/p/t.js", "export const C = 1;\n")],
            "./t.js",
            "C"
        ),
        Some("evaluated")
    );
    // The same in a cycle: the importer's function may run while `t` runs (`render` before
    // the `const`).
    let cyclic_t = "import { App } from \"./i.js\";\nApp();\nexport const C = 1;\nexport function f() {}\nexport default function () {}\nfunction g() {}\nexport { g as h };\n";
    let cycle = [("/p/i.js", IMPORTER), ("/p/t.js", cyclic_t)];
    assert_eq!(answer(&cycle, "./t.js", "C"), None);
    // A function declaration, in the cycle too: instantiated before anything runs.
    assert_eq!(answer(&cycle, "./t.js", "f"), Some("hoisted"));
    assert_eq!(answer(&cycle, "./t.js", "default"), Some("hoisted"));
    assert_eq!(answer(&cycle, "./t.js", "h"), Some("hoisted"));
    // `export default f` is the module's own binding, set when the statement runs.
    let snapshot = "import { App } from \"./i.js\";\nfunction f() {}\nexport default f;\n";
    assert_eq!(
        answer(
            &[("/p/i.js", IMPORTER), ("/p/t.js", snapshot)],
            "./t.js",
            "default"
        ),
        None
    );
    // A declared function with no body (an overload, `declare`) is no binding.
    let declared = "import { App } from \"./i.js\";\nexport declare function f(): void;\n";
    assert_eq!(
        answer(
            &[("/p/i.js", IMPORTER), ("/p/t.ts", declared)],
            "./t.js",
            "f"
        ),
        None
    );
}

#[test]
fn re_export_chains() {
    let barrel_importer = IMPORTER.replace("./t.js", "./barrel.js");
    let files = [
        ("/p/i.js", barrel_importer.as_str()),
        (
            "/p/barrel.js",
            "export * from \"./t.js\";\nexport { C as D } from \"./t.js\";\n",
        ),
        ("/p/t.js", "export const C = 1;\nexport function f() {}\n"),
    ];
    assert_eq!(answer(&files, "./barrel.js", "C"), Some("evaluated"));
    assert_eq!(answer(&files, "./barrel.js", "D"), Some("evaluated"));
    assert_eq!(answer(&files, "./barrel.js", "f"), Some("hoisted"));
    assert_eq!(answer(&files, "./barrel.js", "missing"), None);
    // In a cycle: the function through the chain stays hoisted, the `const` does not.
    let cyclic = [
        ("/p/i.js", barrel_importer.as_str()),
        ("/p/barrel.js", "export * from \"./t.js\";\n"),
        (
            "/p/t.js",
            "import \"./i.js\";\nexport const C = 1;\nexport function f() {}\n",
        ),
    ];
    assert_eq!(answer(&cyclic, "./barrel.js", "C"), None);
    assert_eq!(answer(&cyclic, "./barrel.js", "f"), Some("hoisted"));
    // `import { f } …; export default f`: a snapshot in a cycle.
    let snapshot = [
        ("/p/i.js", barrel_importer.as_str()),
        (
            "/p/barrel.js",
            "import { f } from \"./t.js\";\nexport default f;\n",
        ),
        ("/p/t.js", "import \"./i.js\";\nexport function f() {}\n"),
    ];
    assert_eq!(answer(&snapshot, "./barrel.js", "default"), None);
}

#[test]
fn commonjs_and_namespaces() {
    // A CommonJS module (by extension, or by `module.exports`): no answer.
    for (path, text) in [
        ("/p/t.cjs", "exports.C = 1;\n"),
        ("/p/t.js", "export const C = 1;\nmodule.exports.D = 2;\n"),
    ] {
        let specifier = if path.ends_with("cjs") {
            "./t.cjs"
        } else {
            "./t.js"
        };
        assert_eq!(
            answer(
                &[
                    ("/p/i.js", &IMPORTER.replace("./t.js", specifier)),
                    (path, text)
                ],
                specifier,
                "C"
            ),
            None,
            "{path}"
        );
    }
    // A namespace of ES modules, acyclic: every member initialized.
    let namespace = "import * as ns from \"./t.js\";\nexport function App() { return ns.C; }\n";
    assert_eq!(
        answer(
            &[
                ("/p/i.js", namespace),
                (
                    "/p/t.js",
                    "export const C = 1;\nexport * from \"./u.js\";\n"
                ),
                ("/p/u.js", "export const D = 1;\n"),
            ],
            "./t.js",
            "*"
        ),
        Some("evaluated")
    );
    // One of its stars CommonJS: a member may be a getter.
    assert_eq!(
        answer(
            &[
                ("/p/i.js", namespace),
                (
                    "/p/t.js",
                    "export const C = 1;\nexport * from \"./u.cjs\";\n"
                ),
                ("/p/u.cjs", "exports.D = 1;\n"),
            ],
            "./t.js",
            "*"
        ),
        None
    );
}

#[test]
fn the_importer_in_a_cycle_of_its_own() {
    // `x` runs before `t` and may call the importer's hoisted function, which reads `t`'s
    // `const` in its temporal dead zone: the target outside the cycle is not enough.
    let files = [
        (
            "/p/i.js",
            "import \"./x.js\";\nimport { C, f } from \"./t.js\";\nexport function App() { return [C, f]; }\n",
        ),
        ("/p/x.js", "import { App } from \"./i.js\";\nApp();\n"),
        ("/p/t.js", "export const C = 1;\nexport function f() {}\n"),
    ];
    assert_eq!(answer(&files, "./t.js", "C"), None);
    assert_eq!(answer(&files, "./t.js", "f"), Some("hoisted"));
    // A cycle the importer is not in: fine.
    let elsewhere = [
        ("/p/i.js", IMPORTER),
        ("/p/t.js", "import \"./u.js\";\nexport const C = 1;\n"),
        ("/p/u.js", "import \"./t.js\";\n"),
    ];
    assert_eq!(answer(&elsewhere, "./t.js", "C"), Some("evaluated"));
    // The importer importing itself.
    let own = [
        ("/p/i.js", &format!("import \"./i.js\";\n{IMPORTER}")[..]),
        ("/p/t.js", "export const C = 1;\n"),
    ];
    assert_eq!(answer(&own, "./t.js", "C"), None);
}

#[test]
fn edges_the_graph_may_not_see() {
    let with_t = |t: &str| answer(&[("/p/i.js", IMPORTER), ("/p/t.ts", t)], "./t.js", "C");
    // Solid's packages import nothing of the project; a type-only import is erased.
    assert_eq!(
        with_t(
            "import { createSignal } from \"solid-js\";\nimport type { X } from \"./i.js\";\nexport const C = 1;\n"
        ),
        Some("evaluated")
    );
    // A dynamic import back is an edge (Vite's module runner hands a module on the stack its
    // importer's partial exports).
    assert_eq!(
        with_t("export const C = 1;\nexport const load = () => import(\"./i.js\");\n"),
        None
    );
    // The same, a comment before its parenthesis.
    assert_eq!(
        with_t("export const C = 1;\nexport const load = () => import /* c */ (\"./i.js\");\n"),
        None
    );
    // Imports the list does not name: a glob, a computed `import()`, `require`.
    for hidden in [
        "const pages = import.meta.glob(\"./*.js\");\n",
        "export const load = (name) => import(name);\n",
        "const x = require(\"./i.js\");\n",
    ] {
        assert_eq!(
            with_t(&format!("export const C = 1;\n{hidden}")),
            None,
            "{hidden}"
        );
    }
    // A module that resolves to nothing, a virtual module.
    assert_eq!(
        with_t("import \"./missing.js\";\nexport const C = 1;\n"),
        None
    );
    assert_eq!(
        with_t("import \"virtual:routes\";\nexport const C = 1;\n"),
        None
    );
    // The importer's own: the same.
    assert_eq!(
        answer(
            &[
                (
                    "/p/i.js",
                    &format!("import.meta.glob(\"./*.js\");\n{IMPORTER}")[..]
                ),
                ("/p/t.js", "export const C = 1;\n")
            ],
            "./t.js",
            "C"
        ),
        None
    );
}

#[test]
fn other_targets() {
    // A declaration file, a `"use server"` module.
    let typed = "import { C } from \"./t\";\nexport function App() { return C; }\n";
    assert_eq!(
        answer(
            &[
                ("/p/i.js", typed),
                ("/p/t.d.ts", "export declare const C: number;\n")
            ],
            "./t",
            "C"
        ),
        None
    );
    assert_eq!(
        answer(
            &[
                ("/p/i.js", IMPORTER),
                ("/p/t.js", "\"use server\";\nexport async function C() {}\n")
            ],
            "./t.js",
            "C"
        ),
        None
    );
    // A CommonJS importer.
    assert_eq!(
        answer(
            &[
                ("/p/i.js", &format!("{IMPORTER}module.exports.x = 1;\n")[..]),
                ("/p/t.js", "export function C() {}\n")
            ],
            "./t.js",
            "C"
        ),
        None
    );
}
