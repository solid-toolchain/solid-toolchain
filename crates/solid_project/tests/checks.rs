//! The project store's checks (D10): each file's analysis and diagnostics equal the compiler's
//! own `analyze` and `check` from one parse; the cross-module rule `solid/no-accessor-as-prop`
//! reported and not reported (re-export chains, namespaces, shadowing, attribute kinds); the
//! split between single-file results (never recomputed for a dependency's edit) and
//! cross-module ones; and a randomized test of the incremental store against a project built
//! from scratch.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use std::collections::BTreeMap;
use std::sync::Arc;

use solid_compile::{AnalyzeOptions, CheckAnalysis, CheckOptions, Session};
use solid_project::solid_summary::summarize;
use solid_project::{Checks, FileId, Project, RelativeResolver};

/// Relative imports, and a workspace whose configs check no JavaScript: a JavaScript file with
/// no pragma is known unchecked (the coverage fact; `RelativeResolver` alone cannot tell).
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

/// The default checks, with the program scan of a root holding nothing but the project's
/// modules: what code outside an element may write is theirs (`solid_check::Outside`; with no
/// program read, anything).
fn bare_checks() -> Checks {
    // Its page holds `#root`: a `render` into it is a mount point ([`mounted`]).
    let mut program = solid_semantic::program::ProgramScan::bare("/");
    program.page_ids = vec!["root".into()];
    Checks {
        program: Some(program),
        ..Checks::default()
    }
}

/// `source` with its last `let el = <… />;` rendered into the page's `#root` instead (`render`
/// of `@solidjs/web`): an element placed in a page, which a report base (main) never made
/// needs (review 7 B7).
fn mounted(source: &str) -> String {
    let at = source.rfind("let el = ").expect("a JSX binding");
    let (head, rest) = source.split_at(at);
    let jsx = rest["let el = ".len()..].trim_end().trim_end_matches(';');
    format!(
        "import {{ render }} from \"@solidjs/web\";\n{head}render(() => {jsx}, document.getElementById(\"root\"));\n"
    )
}

fn checked(files: &[(&str, &str)]) -> Project<NoChecking> {
    let mut project = Project::with_checks(NoChecking, bare_checks());
    project.update_many(files.iter().copied());
    project
}

/// [`checked`] in a project whose configuration says its server-function pass runs with the
/// default directive (`serverDirective: "use server"`): without it, whether a pass runs is not
/// known, and the rules whose premise it is stay silent (#88).
fn checked_serving(files: &[(&str, &str)]) -> Project<NoChecking> {
    let mut project = Project::with_checks(NoChecking, serving());
    project.update_many(files.iter().copied());
    project
}

/// The default checks of a project that says `serverDirective: "use server"`.
fn serving() -> Checks {
    Checks {
        render: solid_semantic::host::RenderConfig {
            server_directive: solid_semantic::host::Known::Known(Some("use server".to_owned())),
            ..Checks::default().render
        },
        ..bare_checks()
    }
}

fn id(project: &Project<NoChecking>, path: &str) -> FileId {
    project
        .graph()
        .file(path)
        .unwrap_or_else(|| panic!("no {path}"))
}

/// The cross-module diagnostics of `path`, as `(rule, the source they cover)`.
fn cross(project: &Project<NoChecking>, path: &str) -> Vec<(String, String)> {
    let file = id(project, path);
    let text = project.text(file).unwrap();
    project
        .cross_diagnostics(file)
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code.to_owned(),
                text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned(),
            )
        })
        .collect()
}

fn flagged(project: &Project<NoChecking>, path: &str) -> Vec<String> {
    cross(project, path)
        .into_iter()
        .map(|(_, text)| text)
        .collect()
}

const STATE: &str = "import { createSignal, createMemo, createStore } from 'solid-js';
export const [count, setCount] = createSignal(0);
export const doubled = createMemo(() => count() * 2);
export const pair = createSignal(1);
export const [store] = createStore({ a: 1 });
export const label = 'x';
export function format(n) { return String(n); }
export default createMemo(() => 1);
";

#[test]
fn reports_an_imported_signal_set_as_an_attribute() {
    let p = checked(&[
        ("/src/state.ts", STATE),
        (
            "/src/view.tsx",
            "import { count, doubled, pair, store, label, format, setCount } from './state';
import theDefault from './state';
import { count as c } from './state';
import * as s from './state';
export const View = () => (
  <div data-class={count} data-title={doubled} data-x={pair} data-label={c}
       data-hidden={s.count} data-id={theDefault} data-style={(count)}>
    <input data-value={count!} />
    <span data-class={store} data-title={label} data-lang={format} data-dir={setCount} />
  </div>
);
",
        ),
    ]);
    assert_eq!(
        flagged(&p, "/src/view.tsx"),
        [
            "count",
            "doubled",
            "pair",
            "c",
            "s.count",
            "theDefault",
            "count",
            "count",
        ]
    );
    let file = id(&p, "/src/view.tsx");
    let diagnostic = &p.cross_diagnostics(file)[0];
    assert_eq!(diagnostic.code, "solid/no-accessor-as-prop");
    assert_eq!(diagnostic.severity, solid_kernel::Severity::Warning);
    assert!(
        diagnostic
            .message
            .contains("`count` is a signal (`count` in ./state.ts)"),
        "{}",
        diagnostic.message
    );
}

#[test]
fn does_not_report_calls_handlers_components_or_other_kinds() {
    let p = checked(&[
        ("/src/state.ts", STATE),
        (
            "/src/view.tsx",
            "import { count, setCount, store } from './state';
import type { Thing } from './state';
import { createSignal } from 'solid-js';
import { external } from 'pkg';
export const View = (props) => {
  const local = () => 1;
  return (
    <div data-class={count()} data-title={`${count()}`} onClick={count} on:click={count}
         ref={count} prop:value={count} use:thing={count} children={count} data-a={external}
         data-b={store} data-c={setCount} data-d={local}>
      {count}
      <Comp data-value={count} />
      <my-element data-value={count} />
      <button is=\"fancy-button\" data-value={count} />
      <Show when={count}>{count}</Show>
      {[1].map((count) => <i data-title={count} />)}
    </div>
  );
};
function shadow(count) { return <b data-title={count} />; }
async function act() { 'use server'; return <p data-title={count} />; }
",
        ),
    ]);
    assert_eq!(flagged(&p, "/src/view.tsx"), Vec::<String>::new());
}

/// The single-file diagnostics of `path` of `rule`, as the source they cover.
fn local(project: &Project<NoChecking>, path: &str, rule: &str) -> Vec<String> {
    let file = id(project, path);
    let text = project.text(file).unwrap();
    project
        .local_diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == rule)
        .map(|diagnostic| {
            text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
        })
        .collect()
}

#[test]
fn reports_a_signal_the_file_declares() {
    let source = "import { createSignal, createMemo, createStore } from 'solid-js'; import { render } from '@solidjs/web';
const [count, setCount] = createSignal(0);
const View = (props) => {
  const doubled = createMemo(() => count() * 2);
  const [store] = createStore({});
  let [later] = createSignal(1);
  later = () => 2;
  const plain = () => 1;
  return (
    <div data-class={count} data-title={doubled} data-a={(count)} data-b={store}
         data-c={setCount} data-d={plain} data-e={later} onClick={count}
         prop:value={count}>
      {count}
      <b ref={count} />
      <Comp data-value={count} />
      <my-element data-value={count} />
      <i data-title={count()} />
    </div>
  );
};
function Shadow(count) { return <b data-title={count} />; }
function Comp() { return null; }
render(() => <View />, document.getElementById('root'));
";
    let p = checked(&[("/src/view.tsx", source)]);
    // `data-d={plain}`: a `const` bound to an arrow, written as the value (lane A's function
    // report, review-a item 5): on Solid 2.0.4 the official compiler renders
    // `<div data-d="() => 1">`, the function's source text, never called (runtime twin
    // `data-fn.jsx`); TypeScript checks no `data-*` attribute's type, so it is reported.
    // `ref={count}` sits on an element of its own: a signal's getter ignores the element.
    // (`Comp` is declared: an unbound tag is a global nothing declares, which may be an
    // element and write any of it, review 6.)
    assert_eq!(
        local(&p, "/src/view.tsx", "solid/no-accessor-as-prop"),
        ["count", "doubled", "count", "plain"]
    );
    assert!(flagged(&p, "/src/view.tsx").is_empty());
    let file = id(&p, "/src/view.tsx");
    let diagnostic = p
        .local_diagnostics(file)
        .iter()
        .find(|diagnostic| diagnostic.code == "solid/no-accessor-as-prop")
        .unwrap();
    assert_eq!(diagnostic.severity, solid_kernel::Severity::Warning);
    let fixed = diagnostic.suggestions[0].apply(source);
    assert!(
        fixed.contains("<div data-class={count()} data-title={doubled}"),
        "{fixed}"
    );
    // The fix compiles and removes the diagnostic (`plain`'s, which has none, stays).
    let p = checked(&[("/src/view.tsx", &fixed)]);
    assert_eq!(
        local(&p, "/src/view.tsx", "solid/no-accessor-as-prop"),
        ["doubled", "count", "plain"]
    );
    // Not Solid's primitive, or in a `"use server"` module.
    let p = checked(&[
        (
            "/src/a.tsx",
            "import { createSignal } from './signals';\nconst [count] = createSignal(0);\nexport const A = () => <i data-title={count} />;\n",
        ),
        (
            "/src/b.tsx",
            "'use server';\nimport { createSignal } from 'solid-js';\nconst [count] = createSignal(0);\nexport async function f() { return <i data-title={count} />; }\n",
        ),
    ]);
    assert!(local(&p, "/src/a.tsx", "solid/no-accessor-as-prop").is_empty());
    assert!(local(&p, "/src/b.tsx", "solid/no-accessor-as-prop").is_empty());
}

/// #147 (audit 3, item 5): under the host's `render.generate: "universal"` a native element is
/// the custom renderer's, whose `createElement` receives the props as written (a function prop
/// is the renderer's to read, not an attribute): silent, for a local signal and an imported
/// one. Under `{ dynamic }`, only the tags its list names are the DOM's.
#[test]
fn a_universal_renderer_s_elements_take_props_as_written() {
    use solid_semantic::host::{Known, OutputMode, RenderConfig};
    let files = [
        ("/src/state.ts", STATE),
        (
            "/src/view.tsx",
            "import { createSignal } from 'solid-js';
import { count } from './state';
const [local] = createSignal(0);
export const View = () => (
  <group>
    <mesh data-count={count} data-local={local} />
    <div data-count={count} data-local={local} />
  </group>
);
",
        ),
    ];
    let with = |generate: Known<OutputMode>| {
        let mut project = Project::with_checks(
            NoChecking,
            Checks {
                render: RenderConfig {
                    generate,
                    ..Checks::default().render
                },
                ..Checks::default()
            },
        );
        project.update_many(files.iter().copied());
        let local = local(&project, "/src/view.tsx", "solid/no-accessor-as-prop");
        (local, flagged(&project, "/src/view.tsx"))
    };
    let both = (
        vec!["local".to_owned(), "local".to_owned()],
        vec!["count".to_owned(), "count".to_owned()],
    );
    assert_eq!(with(Known::Known(OutputMode::Dom)), both);
    // Unknown output (review of #150, B4): `<mesh>` is no HTML, SVG or MathML element, most
    // likely a universal renderer's: silent there; `<div>` is the DOM's.
    assert_eq!(
        with(Known::Unknown),
        (vec!["local".to_owned()], vec!["count".to_owned()])
    );
    assert_eq!(
        with(Known::Known(OutputMode::Universal)),
        (Vec::new(), Vec::new())
    );
    assert_eq!(
        with(Known::Known(OutputMode::Dynamic(vec!["div".to_owned()]))),
        (vec!["local".to_owned()], vec!["count".to_owned()])
    );
}

#[test]
fn a_use_server_module_and_unknown_imports_are_not_reported() {
    let p = checked(&[
        ("/src/state.ts", STATE),
        (
            "/src/server.tsx",
            "'use server';\nimport { count } from './state';\nexport async function f() { return <a data-title={count} />; }\n",
        ),
        (
            "/src/view.tsx",
            "import { missing } from './state';\nimport { gone } from './nowhere';\nexport const V = () => <a data-title={missing} data-href={gone} />;\n",
        ),
    ]);
    assert!(flagged(&p, "/src/server.tsx").is_empty());
    assert!(flagged(&p, "/src/view.tsx").is_empty());
}

#[test]
fn follows_re_export_chains_and_stars() {
    let p = checked(&[
        ("/src/state.ts", STATE),
        (
            "/src/barrel.ts",
            "export { count as total } from './state';\n",
        ),
        (
            "/src/stars.ts",
            "export * from './barrel';\nexport * from './other';\n",
        ),
        ("/src/other.ts", "export const other = 1;\n"),
        (
            "/src/reexport.ts",
            "import { doubled } from './state';\nexport { doubled };\nexport * as ns from './state';\n",
        ),
        (
            "/src/view.tsx",
            "import { total, other } from './stars';\nimport { doubled, ns } from './reexport';\n\
             export const V = () => <a data-title={total} data-href={other} data-lang={doubled} data-dir={ns} />;\n",
        ),
    ]);
    assert_eq!(flagged(&p, "/src/view.tsx"), ["total", "doubled"]);
}

#[test]
fn a_dependency_edit_reruns_only_cross_module_results() {
    // The single-file report is one whose facts read nothing of the imports (`self-closing-comp`):
    // a rule asking the mode or dead-code facts reads the imports' constants, and its results
    // are recomputed when they change (`solid/no-destructure` since #262).
    let mut p = checked(&[
        ("/src/state.ts", STATE),
        ("/src/barrel.ts", "export * from './state';\n"),
        (
            "/src/view.tsx",
            "import { count } from './barrel';\n\
             export const V = () => <a data-title={count}></a>;\n",
        ),
    ]);
    let view = id(&p, "/src/view.tsx");
    let analysis = Arc::clone(p.analysis(view).unwrap());
    let local = p.local_diagnostics(view).to_vec();
    assert!(
        local.iter().any(|d| d.code == "solid/self-closing-comp"),
        "{local:?}"
    );
    assert_eq!(flagged(&p, "/src/view.tsx"), ["count"]);

    // A body edit of the dependency: its summary holds, the view is not even dirty.
    let update = p.update(
        "/src/state.ts",
        &STATE.replace("createSignal(0)", "createSignal(5)"),
    );
    assert_eq!(update.dirty.files, [id(&p, "/src/state.ts")]);

    // An export edit: `count` is a value now. The view is dirty (through the barrel); its
    // cross-module result changes, its analysis and single-file diagnostics are kept as they
    // were (the same allocation: not recomputed).
    let update = p.update(
        "/src/state.ts",
        &STATE.replace(
            "export const [count, setCount] = createSignal(0);",
            "export const count = 1, setCount = 2;",
        ),
    );
    assert!(update.dirty.contains(view));
    assert!(flagged(&p, "/src/view.tsx").is_empty());
    assert!(Arc::ptr_eq(&analysis, p.analysis(view).unwrap()));
    assert_eq!(p.local_diagnostics(view), local);

    // Back to a signal; then the file that resolved it disappears and comes back.
    p.update("/src/state.ts", STATE);
    assert_eq!(flagged(&p, "/src/view.tsx"), ["count"]);
    p.remove("/src/barrel.ts");
    assert!(flagged(&p, "/src/view.tsx").is_empty());
    p.update("/src/barrel.ts", "export { count } from './state';\n");
    assert_eq!(flagged(&p, "/src/view.tsx"), ["count"]);
    assert!(Arc::ptr_eq(&analysis, p.analysis(view).unwrap()));
}

#[test]
fn set_checks_recomputes_and_turns_rules_off() {
    let mut p = checked(&[
        ("/src/state.ts", STATE),
        (
            "/src/view.tsx",
            "import { count } from './state';\nexport const V = ({ a }) => <a data-title={count}>{a}</a>;\n",
        ),
    ]);
    let view = id(&p, "/src/view.tsx");
    assert!(!p.local_diagnostics(view).is_empty());
    p.set_checks(Some(Checks {
        rules: Vec::new(),
        project_rules: Vec::new(),
        ..Checks::default()
    }));
    assert!(p.local_diagnostics(view).is_empty());
    assert!(p.cross_diagnostics(view).is_empty());
    p.set_checks(Some(Checks::default()));
    assert_eq!(flagged(&p, "/src/view.tsx"), ["count"]);
    // Other built-ins: the analysis is no longer the summary's, and the summary does not move.
    let summary = p.summary(view).cloned();
    p.set_checks(Some(Checks {
        built_ins: vec!["For".to_owned()],
        ..Checks::default()
    }));
    assert_eq!(p.summary(view).cloned(), summary);
    assert_eq!(flagged(&p, "/src/view.tsx"), ["count"]);
}

/// `solid/no-invalid-server-capture` reads the project's server directive
/// (`serverDirective`): another directive's functions are its, and with none (no
/// server-function pass) nothing is captured.
#[test]
fn the_server_directive_is_the_project_s() {
    let source = "export function make(a, b) {\n  return [async () => { \"use server\"; return a; }, async () => { \"use remote\"; return b; }];\n}\n";
    let mut p = checked_serving(&[("/src/api.ts", source)]);
    let rule = "solid/no-invalid-server-capture";
    assert_eq!(local(&p, "/src/api.ts", rule), ["a"]);
    // A project that does not say whether a pass runs (no `serverDirective`, #88): nothing.
    let unsaid = checked(&[("/src/api.ts", source)]);
    assert!(local(&unsaid, "/src/api.ts", rule).is_empty());
    let with = |directive: solid_semantic::host::Known<Option<String>>| Checks {
        render: solid_semantic::host::RenderConfig {
            server_directive: directive,
            ..solid_semantic::host::RenderConfig::UNKNOWN
        },
        ..Checks::default()
    };
    use solid_semantic::host::Known;
    p.set_checks(Some(with(Known::Known(Some("use remote".to_owned())))));
    assert_eq!(local(&p, "/src/api.ts", rule), ["b"]);
    p.set_checks(Some(with(Known::Known(None))));
    assert!(local(&p, "/src/api.ts", rule).is_empty());
    // Not known: the facts read the default directive, the rule stays silent.
    p.set_checks(Some(with(Known::Unknown)));
    assert!(local(&p, "/src/api.ts", rule).is_empty());
}

/// `solid/no-invalid-server-capture` is the server-function pass's capture check, which a
/// compile runs on the module alone: a project's exported constants (#115, #125) that rule
/// code out for the other rules decide nothing for it. A capture after `if (ON) return`, with
/// `ON` an imported `true`, is still the pass's error (the build fails); a capture the pass
/// skips as dead (`if (false)`) stays silent even where an imported `false` rules out the whole
/// server function. `isServer && ON` folds in the project's server build (the facts' per-build
/// tables, which also read the host's answers), not in the pass's: the capture after it is
/// still the pass's error.
#[test]
fn server_captures_are_the_pass_s_without_the_project_s_constants() {
    let rule = "solid/no-invalid-server-capture";
    let p = checked_serving(&[
        (
            "/src/c.js",
            "export const ON = true;\nexport const OFF = false;\n",
        ),
        (
            "/src/after_return.jsx",
            "import { ON } from \"./c.js\";\nexport function outer(x) {\n  return async () => { \"use server\"; if (ON) return 1; return x; };\n}\n",
        ),
        (
            "/src/dead_creation.jsx",
            "import { OFF } from \"./c.js\";\nexport function outer(x) {\n  if (OFF) {\n    return async () => { \"use server\"; if (false) return x; return 1; };\n  }\n}\n",
        ),
        (
            "/src/both.jsx",
            "import { OFF } from \"./c.js\";\nexport function outer(x, y) {\n  if (OFF) {\n    return async () => { \"use server\"; if (false) return x; return y; };\n  }\n}\n",
        ),
        (
            "/src/is_server_and_on.jsx",
            "import { isServer } from \"@solidjs/web\";\nimport { ON } from \"./c.js\";\nexport function outer(x) {\n  return async () => { \"use server\"; if (isServer && ON) return 1; return x; };\n}\n",
        ),
    ]);
    assert_eq!(local(&p, "/src/after_return.jsx", rule), ["x"]);
    assert!(local(&p, "/src/dead_creation.jsx", rule).is_empty());
    assert_eq!(local(&p, "/src/both.jsx", rule), ["y"]);
    assert_eq!(local(&p, "/src/is_server_and_on.jsx", rule), ["x"]);
}

/// The module `server_captures_match_the_pass_on_generated_modules` imports from: constants
/// the project proves (D8's `const` lines), and exports it proves nothing of (a `let`, a
/// function, an object, a read of the environment).
const CAPTURE_CONSTANTS: &str = "export const ON = true;\nexport const OFF = false;\nexport const ZERO = 0;\nexport const STR = \"s\";\nexport let L = true;\nexport function fn() {}\nexport const OBJ = {};\nexport const ENV = import.meta.env.MODE;\n";

/// The names a generated module may import from [`CAPTURE_CONSTANTS`]: those the project
/// proves constants first, then the others (`MISSING`: no such export).
const PROVEN: [&str; 4] = ["ON", "OFF", "ZERO", "STR"];
const UNPROVEN: [&str; 5] = ["L", "fn", "OBJ", "ENV", "MISSING"];

/// One generated module with server functions whose captures sit under conditions on its
/// imports (proven constants or not, `isServer`, a namespace member, an unresolved module),
/// literals, a local `const`, the build's globals and runtime data (`d`: the server function's
/// parameter; a global where the server function is created), before and around the
/// server function's creation. Whether it imports a proven constant is `proven`.
fn capture_module(rng: &mut Rng, proven: bool) -> String {
    let mut out = String::new();
    let mut conditions: Vec<String> = vec![
        "false".into(),
        "true".into(),
        "0".into(),
        "!0".into(),
        "LOCAL_OFF".into(),
        "d".into(),
        "typeof window === \"undefined\"".into(),
        "typeof document !== \"undefined\"".into(),
    ];
    let mut names: Vec<&str> = Vec::new();
    if proven {
        names.push(PROVEN[rng.below(PROVEN.len())]);
    }
    for name in PROVEN.iter().filter(|_| proven).chain(&UNPROVEN) {
        if rng.below(3) == 0 && !names.contains(name) {
            names.push(name);
        }
    }
    if !names.is_empty() {
        out.push_str(&format!(
            "import {{ {} }} from \"./c.js\";\n",
            names.join(", ")
        ));
    }
    for name in &names {
        conditions.push((*name).to_owned());
        conditions.push(format!("!{name}"));
        conditions.push(format!("{name} === \"s\""));
    }
    if rng.below(2) == 0 {
        out.push_str("import { isServer } from \"@solidjs/web\";\n");
        conditions.push("isServer".into());
        conditions.push("!isServer".into());
        if let Some(name) = names.first() {
            conditions.push(format!("isServer && {name}"));
            conditions.push(format!("!isServer || {name}"));
        }
    }
    if rng.below(4) == 0 {
        // A namespace member is never folded, whatever the project proves.
        out.push_str("import * as C from \"./c.js\";\n");
        conditions.push("C.ON".into());
    }
    if rng.below(4) == 0 {
        out.push_str("import { ON as FAR } from \"./nowhere.js\";\n");
        conditions.push("FAR".into());
    }
    out.push_str("const LOCAL_OFF = false;\nconst T = 1;\n");
    let pick = |rng: &mut Rng| conditions[rng.below(conditions.len())].clone();
    for index in 0..1 + rng.below(2) {
        // A capture (`x`, `y`, `z`) or not (`T`, top level; `d`, the server function's own).
        let value = |rng: &mut Rng| ["x", "y", "z", "T", "T", "d"][rng.below(6)];
        let mut body = String::new();
        for _ in 0..1 + rng.below(4) {
            let (c, v, w) = (pick(rng), value(rng), value(rng));
            body.push_str(&match rng.below(9) {
                0 => format!(" if ({c}) return 0;"),
                1 => format!(" if ({c}) {v};"),
                2 => format!(" ({c}) && {v};"),
                3 => format!(" ({c}) ? {v} : 0;"),
                4 => format!(" if ({c}) {{ {v}; }} else {{ {w}; }}"),
                5 => format!(" switch ({c}) {{ case true: {v}; break; default: {w}; }}"),
                6 => format!(" while ({c}) {{ {v}; break; }}"),
                7 => format!(" ({c}) || {v};"),
                _ => format!(" return {v};"),
            });
        }
        let function = format!("async (d) => {{ \"use server\";{body} }}");
        let created = match rng.below(3) {
            0 => format!("if ({}) return;\n  return {function};", pick(rng)),
            1 => format!("if ({}) {{\n    return {function};\n  }}", pick(rng)),
            _ => format!("return {function};"),
        };
        out.push_str(&format!(
            "export function outer{index}(x, y) {{\n  let z = y;\n  {created}\n}}\n"
        ));
    }
    out
}

fn line_column(source: &str, offset: u32) -> (usize, usize) {
    let before = &source[..offset as usize];
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |index| index + 1) + 1;
    (line, column)
}

/// `solid/no-invalid-server-capture` in a project is the server-function pass on the module
/// alone, on generated capture shapes (#169): for each module, the project's reports equal a
/// single-file check's (no host answering for any import: the compile's view), and the pass
/// (`transform_directives`, server build) rejects the module exactly when the rule reports, at
/// its first report. Half the modules import a constant the project proves (the check's own
/// mode facts then); the others import only what it proves nothing of, or nothing, where the
/// check reuses the module's mode facts (`CheckCx::pass_modes`'s shortcut, which debug builds
/// also assert).
#[test]
fn server_captures_match_the_pass_on_generated_modules() {
    const MODULES: usize = 4000;
    let rule = "solid/no-invalid-server-capture";
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut files = vec![("/src/c.js".to_owned(), CAPTURE_CONSTANTS.to_owned())];
    for index in 0..MODULES {
        let source = capture_module(&mut rng, index % 2 == 0);
        files.push((format!("/src/m{index}.jsx"), source));
    }
    // The project says its pass runs (#88), as the compile's view assumes.
    let checks = serving();
    let mut p = Project::with_checks(NoChecking, checks.clone());
    p.update_many(
        files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let spans = |diagnostics: &[solid_kernel::Diagnostic]| -> Vec<(u32, u32)> {
        diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == rule)
            .map(|diagnostic| (diagnostic.span.start, diagnostic.span.end))
            .collect()
    };
    let (mut rejected, mut accepted) = ([0; 2], [0; 2]);
    let mut failures = Vec::new();
    for (index, (path, text)) in files.iter().enumerate().skip(1) {
        let proven = usize::from((index - 1) % 2 == 0);
        let project = spans(p.local_diagnostics(id(&p, path)));
        let transform = checks.transform(path);
        let alone = match solid_compile::check(text, &CheckOptions::new(&transform, &checks.rules))
        {
            Ok(diagnostics) => spans(&diagnostics),
            Err(error) => panic!("{path}: {error:?}\n{text}"),
        };
        if project != alone {
            failures.push(format!(
                "{path}: the project {project:?}, alone {alone:?}\n{text}"
            ));
            continue;
        }
        let options = solid_compile::DirectivesOptions {
            filename: Some(path),
            root: Some("/"),
            client: false,
            dev: false,
            directive: None,
            source_map: false,
            register: None,
            create: None,
        };
        let error = solid_compile::transform_directives(text, &options)
            .err()
            .map(|error| error.message);
        let capture = error
            .as_deref()
            .filter(|message| message.contains(": server functions cannot "));
        match (capture, project.first()) {
            (Some(message), Some(&(start, _))) => {
                rejected[proven] += 1;
                let (line, column) = line_column(text, start);
                if !message.contains(&format!(":{line}:{column}: ")) {
                    failures.push(format!(
                        "{path}: the rule's first report at {line}:{column}, the pass: {message}\n{text}"
                    ));
                }
            }
            // Accepted only where the pass accepts the module: another error of the pass is a
            // disagreement too, never a silent check's agreement.
            (None, None) if error.is_none() => accepted[proven] += 1,
            (capture, first) => failures.push(format!(
                "{path}: the pass {capture:?} ({error:?}), the rule {first:?}\n{text}"
            )),
        }
    }
    eprintln!(
        "generated server captures: proven imports {} rejected, {} accepted; others {} rejected, {} accepted",
        rejected[1], accepted[1], rejected[0], accepted[0]
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    for side in 0..2 {
        assert!(
            rejected[side] > 100 && accepted[side] > 100,
            "{rejected:?} / {accepted:?}"
        );
    }
}

/// Every JSX input of the repository (and the fetched corpus when present): what the store
/// keeps from its one parse equals the compiler's `analyze` and `check` and `summarize`, each
/// run on its own on the full analysis (render plans and D4's tables), while the store runs the
/// check-only one (`analyze_for_checks`) and computes `analysis` on request. The separate
/// `check` is handed the project's answers for the file's imports (`Project::imported`), as the
/// store's checks are: the same host knowledge, so a cross-module fact (#125's constants,
/// #134's components inserting in place) gives both the same results, fixes included.
#[test]
fn one_parse_equals_the_separate_entry_points() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let mut inputs = Vec::new();
    for dir in [
        "crates/solid_diff/probes",
        "conformance",
        "packages/compiler/__tests__",
        "packages/compiler/corpus/.cache",
    ] {
        collect(&std::path::Path::new(root).join(dir), &mut inputs);
    }
    assert!(inputs.len() > 500, "{} inputs", inputs.len());
    // A DOM compile's mode (not hydratable), as `check` (a compile) knows its own.
    let checks = Checks {
        render: solid_semantic::host::RenderConfig {
            generate: solid_semantic::host::Known::Known(solid_semantic::host::OutputMode::Dom),
            hydratable: solid_semantic::host::Known::Known(false),
            // And its server-function directive, which a compile always states.
            server_directive: solid_semantic::host::Known::Known(Some("use server".to_owned())),
            // And the effect wrapper, static marker and built-ins it compiles with, which a
            // compile attests and a project host must be told (W4).
            effect_wrapper: solid_semantic::host::Known::Known(true),
            static_marker: solid_semantic::host::Known::Known(Checks::default().static_marker),
            built_ins: solid_semantic::host::Known::Known(Checks::default().built_ins),
            // And its build: a DOM compile is the client build's, which a project host knows
            // only from its module graph (`Ask::Loaded`, settled with the cross-module rules).
            // Unstated, a rule resting on the build (no-write-in-pure-computation) would
            // report here and defer there.
            build: Ok(solid_semantic::host::Build::Client),
            // And that it compiles the module whatever `@jsx…` pragma it holds (no
            // `requireImportSource`, review 3 F1), which a project host knows only from an
            // attested Vite configuration: a pragma the compile reads as another runtime's
            // (`@jsxImportSource @solidjs/web` followed by `@vitest-environment jsdom` in one
            // comment) then leaves the module Solid's.
            pragma_ignored: solid_semantic::host::Known::Known(true),
            ..Checks::default().render
        },
        ..Checks::default()
    };
    let files: Vec<(String, String)> = inputs
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            Some((path.to_string_lossy().into_owned(), text))
        })
        .collect();
    let mut p = Project::with_checks(NoChecking, checks.clone());
    p.update_many(
        files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let mut compared = 0;
    for (path, text) in &files {
        let file = id(&p, &solid_project::normalize_path(path));
        // The store's coverage: no checking program (`NoChecking`). And its module summaries:
        // what the project proves of each import (#115's constants, #134's components that
        // insert props in place), as the store hands its own checks.
        let imported = |specifier: &str, name: &str| p.imported(file, specifier, name);
        let base = checks.transform(path);
        let transform = solid_compile::TransformOptions {
            host: solid_semantic::host::Host {
                programs: if solid_project::is_javascript(&solid_project::normalize_path(path)) {
                    solid_semantic::host::TypeScope::Unchecked
                } else {
                    solid_semantic::host::TypeScope::Unknown
                },
                ask_import: Some(solid_semantic::host::AskImport(&imported)),
                ask_component: Some(solid_semantic::host::AskImport(&imported)),
                ..base.host
            },
            ..base
        };
        let expected_check =
            solid_compile::check(text, &CheckOptions::new(&transform, &checks.rules));
        // Without what a cross-module rule decides from the file alone (a signal it declares).
        let local: Vec<_> = p
            .local_diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code != "solid/no-accessor-as-prop")
            .cloned()
            .collect();
        match expected_check {
            Ok(expected) => assert_eq!(local, expected, "{path}"),
            Err(error) => assert_eq!(local, [error], "{path}"),
        }
        let expected =
            solid_compile::analyze(text, &AnalyzeOptions::new(&transform).with_refresh(true));
        // By their printing: a folded `NaN` is not equal to itself.
        assert_eq!(
            format!("{:?}", p.analysis(file).map(|a| &**a)),
            format!("{:?}", expected.as_ref().ok()),
            "{path}"
        );
        // The check-only analysis the store ran: the full one's projection, or its error.
        let allocator = oxc_allocator::Allocator::default();
        if let Ok(source_type) = solid_syntax::source_type(path)
            && let Ok(mut session) =
                Session::parse(&allocator, text, path, source_type, transform.analysis())
        {
            let light = solid_compile::analyze_for_checks(
                &mut session,
                &AnalyzeOptions::new(&transform).with_refresh(true),
                &checks.rules,
            );
            match (&expected, light) {
                (Ok(full), Ok(light)) => assert_eq!(light, CheckAnalysis::of(full), "{path}"),
                (Err(full), Err(light)) => assert_eq!(&light, full, "{path}"),
                (full, light) => panic!("{path}: {full:?} against {light:?}"),
            }
        }
        match summarize(text, path) {
            Ok(summary) => assert_eq!(p.summary(file), Some(&summary), "{path}"),
            Err(_) => assert!(p.summary_error(file).is_some(), "{path}"),
        }
        compared += 1;
    }
    eprintln!("{compared} inputs compared");
}

fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "node_modules") {
                continue;
            }
            collect(&path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ["jsx", "tsx", "js", "ts"].iter().any(|e| ext == *e))
            && !path.to_string_lossy().ends_with(".d.ts")
        {
            out.push(path);
        }
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

const NAMES: [&str; 5] = ["a", "b", "c", "d", "e"];

fn random_module(rng: &mut Rng, specifiers: &[&str]) -> String {
    let mut out = String::from("import { createSignal, createStore } from 'solid-js';\n");
    let mut used = std::collections::BTreeSet::new();
    let mut imported = Vec::new();
    for index in 0..rng.below(8) {
        let name = NAMES[rng.below(NAMES.len())];
        let specifier = specifiers[rng.below(specifiers.len())];
        let salt = rng.below(100);
        let statement = match rng.below(10) {
            0..=2 => {
                if !used.insert(name) {
                    continue;
                }
                match rng.below(4) {
                    0 | 1 if rng.below(2) == 0 => {
                        format!("export const [{name}] = createSignal({salt});\n")
                    }
                    1 => format!("export const [{name}] = createStore({{ v: {salt} }});\n"),
                    2 => format!("export const {name} = {salt};\n"),
                    _ => format!("export function {name}() {{ return {salt}; }}\n"),
                }
            }
            3 => {
                let from = NAMES[rng.below(NAMES.len())];
                if !used.insert(name) {
                    continue;
                }
                format!("export {{ {from} as {name} }} from '{specifier}';\n")
            }
            4 => format!("export * from '{specifier}';\n"),
            5..=7 => {
                let from = NAMES[rng.below(NAMES.len())];
                imported.push(format!("i{index}"));
                format!("import {{ {from} as i{index} }} from '{specifier}';\n")
            }
            8 => {
                imported.push(format!("n{index}.{name}"));
                format!("import * as n{index} from '{specifier}';\n")
            }
            _ => format!("// {salt}\n"),
        };
        out.push_str(&statement);
    }
    if !imported.is_empty() {
        out.push_str("export const View = () => <div");
        for (index, local) in imported.iter().enumerate() {
            out.push_str(&format!(" data-{index}={{{local}}}"));
        }
        out.push_str(" />;\n");
        // An early return on an imported name: reported unless the summaries prove it a
        // constant (D8's `const` lines), which a dependency's edit changes.
        out.push_str(&format!(
            "export function Gate() {{ if (!{}) return null; return <div />; }}\n",
            imported[0]
        ));
    }
    out
}

/// What a file's checks hold, by path (ids differ between projects).
fn results(p: &Project<NoChecking>, path: &str) -> (Vec<String>, Vec<String>) {
    let file = id(p, path);
    let show = |diagnostics: &[solid_kernel::Diagnostic]| {
        diagnostics
            .iter()
            .map(|d| format!("{} {}..{} {}", d.code, d.span.start, d.span.end, d.message))
            .collect()
    };
    (
        show(p.local_diagnostics(file)),
        show(p.cross_diagnostics(file)),
    )
}

#[test]
fn incremental_checks_equal_from_scratch() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    // `a.js` beside `a.ts`: `./a` names two files then (hosts disagree), and no constant.
    let paths: Vec<String> = ["/src", "/src/ui"]
        .iter()
        .flat_map(|dir| {
            ["a.ts", "a.js", "b.tsx", "index.ts", "c.tsx"].map(|file| format!("{dir}/{file}"))
        })
        .collect();
    let specifiers = ["./a", "./b", "./c", ".", "./ui", "..", "../a", "pkg"];
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    let mut p = Project::with_checks(NoChecking, Checks::default());
    let mut reported = 0;
    for _ in 0..600 {
        match rng.below(8) {
            0 if !sources.is_empty() => {
                let path = sources
                    .keys()
                    .nth(rng.below(sources.len()))
                    .unwrap()
                    .clone();
                sources.remove(&path);
                p.remove(&path).unwrap();
            }
            1 if !sources.is_empty() => {
                // A body edit: the same exports, so only the file itself is rechecked.
                let path = sources
                    .keys()
                    .nth(rng.below(sources.len()))
                    .unwrap()
                    .clone();
                let source = format!("{}\n// edit {}\n", sources[&path], rng.below(1000));
                p.update(&path, &source);
                sources.insert(path, source);
            }
            _ => {
                let path = paths[rng.below(paths.len())].clone();
                let source = if path.ends_with(".tsx") {
                    random_module(&mut rng, &specifiers)
                } else {
                    // A `.ts` file holds no JSX.
                    random_module(&mut rng, &specifiers)
                        .lines()
                        .filter(|line| !line.contains('<'))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                p.update(&path, &source);
                sources.insert(path, source);
            }
        }
        let mut fresh = Project::with_checks(NoChecking, Checks::default());
        fresh.update_many(
            sources
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        for path in sources.keys() {
            let (local, cross) = results(&p, path);
            assert_eq!(
                (&local, &cross),
                (&results(&fresh, path).0, &results(&fresh, path).1),
                "{path}"
            );
            reported += cross.len();
        }
    }
    assert!(
        reported > 20,
        "the walk reported {reported} cross-module diagnostics"
    );
}

/// eslint-plugin-solid's `no-accessor-as-prop` suite (0.20.1, MIT), the same rule: its signals
/// declared in the file itself. Run as JavaScript (`.jsx`), which TypeScript does not check;
/// in a `.tsx` file its invalid cases are TypeScript's own errors (`title` and `value` are
/// typed `string`), so the rule leaves them to TypeScript and reports nothing.
#[test]
fn eslint_plugin_solid_no_accessor_as_prop() {
    let valid = [
        "import { createSignal } from \"solid-js\";\nconst [count] = createSignal(0);\nlet el = <div title={count()} />;",
        "import { createMemo } from \"solid-js\";\nconst label = createMemo(() => \"hi\");\nlet el = <input value={label()} />;",
        "import { createSignal } from \"solid-js\";\nconst [count, setCount] = createSignal(0);\nlet el = <button onClick={() => setCount(count() + 1)} ref={register} />;",
        "import { createSignal } from \"solid-js\";\nconst [count] = createSignal(0);\nlet el = <Counter value={count} />;",
        "import { createSignal } from \"solid-js\";\nconst [count] = createSignal(0);\nlet el = <my-element value={count} />;",
        "let el = <div title={title} />;",
        "let el = <div title={\"hello\"} tabindex={0} />;",
    ];
    for source in valid {
        let p = checked(&[("/src/a.jsx", source)]);
        assert!(
            local(&p, "/src/a.jsx", "solid/no-accessor-as-prop").is_empty(),
            "{source}"
        );
    }
    let invalid = [
        (
            "import { createSignal } from \"solid-js\";\nconst [count] = createSignal(0);\nlet el = <div title={count} />;",
            Some("count"),
        ),
        (
            "import { createMemo } from \"solid-js\";\nconst label = createMemo(() => \"hi\");\nlet el = <input value={label} />;",
            Some("label"),
        ),
        // A plain function, or an arrow written there (invalid #2, #3; lane A, proven on
        // Solid 2.0.4: the attribute holds the arrow's source): the function is written as the
        // value, never called. Reported with no fix (its result, or a handler, is what the
        // author may have meant). A `prop:` or a custom element's property is not checked.
        (
            "const getTitle = () => \"hello\";\nlet el = <div title={getTitle} />;",
            Some("getTitle"),
        ),
        (
            "let el = <div title={() => \"hello\"} />;",
            Some("() => \"hello\""),
        ),
    ];
    for (source, expected) in invalid {
        // Placed in a page: a function's report, which base never made, needs it (review 7 B7).
        let source = &mounted(source);
        let p = checked(&[("/src/a.jsx", source)]);
        let found = local(&p, "/src/a.jsx", "solid/no-accessor-as-prop");
        assert_eq!(found, expected.into_iter().collect::<Vec<_>>(), "{source}");
        if expected.is_some() {
            let file = id(&p, "/src/a.jsx");
            let diagnostic = p
                .local_diagnostics(file)
                .iter()
                .find(|diagnostic| diagnostic.code == "solid/no-accessor-as-prop")
                .unwrap();
            if diagnostic.suggestions.is_empty() {
                assert!(
                    diagnostic.message.contains("source text"),
                    "{}",
                    diagnostic.message
                );
                continue;
            }
            let fixed = diagnostic.suggestions[0].apply(source);
            let p = checked(&[("/src/a.jsx", &fixed)]);
            assert!(
                local(&p, "/src/a.jsx", "solid/no-accessor-as-prop").is_empty(),
                "{fixed}"
            );
        }
        // TypeScript checks these attributes: nothing reported, nothing asked.
        let mut p = checked(&[("/src/a.tsx", source)]);
        assert!(
            local(&p, "/src/a.tsx", "solid/no-accessor-as-prop").is_empty(),
            "{source}"
        );
        assert_eq!(p.type_plan().questions(), 0, "{source}");
    }
}

/// A function written as a native element's value attribute: the binding is one the value
/// origins know holds a function (a `function` or class declared, a `const` bound to one), or a
/// function written in place. Near-misses stay silent: a handler, a ref, a component's prop, a
/// custom element's, a `prop:`, `class`/`style` (follow-up), a value not known to be a
/// function, an `on…` name (`solid/event-handlers`' own).
#[test]
fn functions_written_as_attributes() {
    for (source, expected) in [
        (
            "function label() { return \"a\"; }\nlet el = <div title={label} />;",
            "label",
        ),
        (
            "const make = function () { return 1; };\nlet el = <input value={make} />;",
            "make",
        ),
        (
            "let el = <img alt={function () { return \"a\"; }} />;",
            "function () { return \"a\"; }",
        ),
        ("let el = <div data-x={() => 1} />;", "() => 1"),
        ("class Box {}\nlet el = <div title={Box} />;", "Box"),
        // An earlier writer is replaced by the function.
        (
            "const go = () => {};\nlet el = <div {...{ title: \"configured\" }} title={go} />;",
            "go",
        ),
        // Review lane-a F2 (each run in the official compiler's DOM output): the template's
        // static attribute is written first, the dynamic write after it wins, in any case.
        (
            "const go = () => {};\nlet el = <div TITLE={go} title=\"configured\" />;",
            "go",
        ),
        (
            "const go = () => {};\nlet el = <div data-y={go} DATA-Y=\"configured\" />;",
            "go",
        ),
        (
            "const go = () => {};\nlet el = <input value={go} VALUE=\"configured\" />;",
            "go",
        ),
        // A `const` object's keys, known, none of them `data-x` (`onfoo: 0`: a string there
        // is inline handler code, which may reach any element: review 8).
        (
            "const go = () => {};\nconst text = { onfoo: 0, title: \"c\" };\nlet el = <div data-x={go} {...text} />;",
            "go",
        ),
    ] {
        // Placed in a page (review 7 B7).
        let p = checked(&[("/src/a.jsx", &mounted(source))]);
        assert_eq!(
            local(&p, "/src/a.jsx", "solid/no-accessor-as-prop"),
            [expected],
            "{source}"
        );
    }
    for source in [
        "const go = () => {};\nlet el = <div onClick={go} />;",
        "const go = () => {};\nlet el = <div onfoo={go} />;",
        "const go = () => {};\nlet el = <div ref={go} />;",
        "const go = () => {};\nlet el = <Comp title={go} />;",
        "const go = () => {};\nlet el = <my-el title={go} />;",
        "const go = () => {};\nlet el = <div is=\"my-el\" title={go} />;",
        "const go = () => {};\nlet el = <div prop:title={go} />;",
        // A `prop:` write before the attribute's: hydrated (`hydratable` not known `false`),
        // the property applies and the attribute's write is skipped (review 10 B2).
        "const go = () => {};\nlet el = <div prop:title=\"configured\" title={go} />;",
        "let el = <div class={() => \"a\"} style={() => ({})} />;",
        "let el = <div title={props.f} />;",
        "let el = <div title={make()} />;",
        "let el = <div title={(() => \"a\")()} />;",
        "let el = <div title=\"() => 1\" />;",
        // Review-a B3 (twin `overrides.jsx`): a later writer of the name is what the element
        // keeps, so the function is never written.
        "const go = () => {};\nlet el = <div title={go} {...{ title: \"configured\" }} />;",
        "const go = () => {};\nlet el = <div title={go} {...{ TITLE: \"configured\" }} />;",
        "const go = () => {};\nlet el = <div title={go} {...props} />;",
        "const go = () => {};\nlet el = <div title={go} title=\"x\" />;",
        // Review lane-a B4: a `prop:` key of a spread, or a `prop:` attribute, whose property
        // reflects the attribute is a later writer (the attribute ends `title="configured"`).
        "const go = () => {};\nlet el = <div title={go} {...{ \"prop:title\": \"configured\" }} />;",
        "const go = () => {};\nlet el = <div title={go} prop:title=\"configured\" />;",
        // A `const` object another statement may change.
        "const go = () => {};\nconst text = { title: \"c\" };\ntext[props.k] = \"x\";\nlet el = <div data-x={go} {...text} />;",
        // Review 3 B3 (p/r3/refw e2, e3, p/r3/writers w4; runtime dom, dev and prod: `title="c"`):
        // the element's own `ref` may write the attribute after it.
        "const go = () => \"fn\";\nconst tip = (el) => { el.title = \"c\"; };\nlet el = <div title={go} ref={tip} />;",
        "const go = () => \"fn\";\nlet el = <div title={go} ref={(el) => queueMicrotask(() => { el.title = \"c\"; })} />;",
        "const go = () => \"fn\";\nlet el = <div title={go} ref={(el) => { el.title = \"c\"; }} />;",
        "const go = () => \"fn\";\nlet el = <div title={go} ref={props.r} />;",
        // Review 3 nit (p/r3/writers w13): a spread key no attribute may be named makes
        // `setAttribute` throw, and the render stops.
        "const go = () => \"fn\";\nlet el = <div title={go} {...{ \"title \": \"c\" }} />;",
    ] {
        let p = checked(&[("/src/a.jsx", &mounted(source))]);
        assert!(
            local(&p, "/src/a.jsx", "solid/no-accessor-as-prop").is_empty(),
            "{source}"
        );
    }
    // A `ref` that only keeps the element writes nothing: still reported.
    for source in [
        "const go = () => \"fn\";\nlet kept;\nlet el = <div title={go} ref={kept} />;",
        "const go = () => \"fn\";\nlet kept;\nlet el = <div title={go} ref={(el) => { kept = el; }} />;",
    ] {
        let p = checked(&[("/src/a.jsx", &mounted(source))]);
        assert_eq!(
            local(&p, "/src/a.jsx", "solid/no-accessor-as-prop"),
            ["go"],
            "{source}"
        );
    }
    // TypeScript checks `title`: left to it (TS2322).
    let p = checked(&[("/src/a.tsx", "let el = <div title={() => \"hello\"} />;")]);
    assert!(local(&p, "/src/a.tsx", "solid/no-accessor-as-prop").is_empty());
}

/// A resolver whose configuration turns `checkJs` on or off (`RelativeResolver` otherwise).
struct CheckJs(std::sync::atomic::AtomicBool);

impl solid_project::Resolver for CheckJs {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        RelativeResolver::default().resolve(importer, specifier, files)
    }

    fn js_programs(&self, _: &str) -> solid_project::JsPrograms {
        if self.0.load(std::sync::atomic::Ordering::Relaxed) {
            solid_project::JsPrograms::Checked
        } else {
            solid_project::JsPrograms::Unchecked
        }
    }
}

/// A resolver whose one checking program includes the files under `/app/` only: a
/// JavaScript file elsewhere is checked only when an import from those files reaches it
/// (`JsPrograms::Imported`, the import graph decides).
struct AppProgram;

impl solid_project::Resolver for AppProgram {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        RelativeResolver::default().resolve(importer, specifier, files)
    }

    fn js_programs(&self, path: &str) -> solid_project::JsPrograms {
        if path.starts_with("/app/") {
            solid_project::JsPrograms::Checked
        } else {
            solid_project::JsPrograms::Imported
        }
    }

    fn checking_programs(&self) -> usize {
        1
    }

    fn program_root(&self, path: &str) -> bool {
        path.starts_with("/app/")
    }
}

/// The coverage fact follows a checking program's imports (gate2-pr32 §1: a JavaScript file in
/// a sibling directory that a checked file imports is checked, which an ancestor search cannot
/// see): reached, checked; not reached, unknown (never unchecked: an import the graph does not
/// hold may bring it in, rev-pr38 U2–U5); and an edit that adds or drops the import moves it.
#[test]
fn coverage_follows_a_checking_program_s_imports() {
    use solid_project::TypeScope::{Checked, Unknown};
    let source = "export function f() { let x; return x; }\n";
    let mut p = Project::with_checks(AppProgram, Checks::default());
    p.update_many([
        (
            "/app/main.ts",
            "import { f } from '../shared/used.js';\nf();\n",
        ),
        (
            "/shared/used.js",
            "import './deep.js';\nexport function f() { let x; return x; }\n",
        ),
        ("/shared/deep.js", source),
        ("/shared/alone.js", source),
    ]);
    assert_eq!(p.programs("/shared/used.js"), Checked);
    assert_eq!(
        p.programs("/shared/deep.js"),
        Checked,
        "through a reached JavaScript file"
    );
    assert_eq!(p.programs("/shared/alone.js"), Unknown);
    // Unknown is read as checked: reported, as TypeScript says nothing of `let x; return x;`.
    let file = p.graph().file("/shared/alone.js").unwrap();
    assert!(
        p.diagnostics(file)
            .iter()
            .any(|diagnostic| diagnostic.code == "solid/no-unassigned-vars")
    );
    // The import dropped: no longer in the program, and processed again.
    let update = p.update("/app/main.ts", "export {};\n");
    let used = p.graph().file("/shared/used.js").unwrap();
    assert!(update.dirty.contains(used));
    assert_eq!(p.programs("/shared/used.js"), Unknown);
    assert_eq!(p.programs("/shared/deep.js"), Unknown);
    // And back.
    p.update("/app/main.ts", "import '../shared/alone.js';\n");
    assert_eq!(p.programs("/shared/alone.js"), Checked);
    assert_eq!(p.programs("/shared/used.js"), Unknown);
}

/// An import that makes a file lead to a waiting JavaScript file is remembered without
/// computing the closure again (`Project::moves_programs`), so a program's file importing that
/// file later, directly or through its importer, still brings the waiting file in.
#[test]
fn coverage_follows_files_that_start_leading_to_a_waiting_file() {
    use solid_project::TypeScope::{Checked, Unknown};
    let mut p = Project::with_checks(AppProgram, Checks::default());
    p.update_many([
        ("/app/main.ts", "export {};\n"),
        ("/shared/w.js", "export function f() { let x; return x; }\n"),
        ("/shared/x.ts", "export {};\n"),
        ("/shared/y.ts", "import './x.ts';\nexport {};\n"),
    ]);
    assert_eq!(p.programs("/shared/w.js"), Unknown);
    // `x.ts` (and so `y.ts`, its importer) now leads to `w.js`; nothing a program holds yet.
    p.update("/shared/x.ts", "import './w.js';\nexport {};\n");
    assert_eq!(p.programs("/shared/w.js"), Unknown);
    // A program's file imports `y.ts`: through `x.ts`, `w.js` is in.
    p.update("/app/main.ts", "import '../shared/y.ts';\n");
    assert_eq!(p.programs("/shared/w.js"), Checked);
    // Dropped, and imported directly from the program's file instead of through `y.ts`.
    p.update("/app/main.ts", "export {};\n");
    assert_eq!(p.programs("/shared/w.js"), Unknown);
    p.update("/app/main.ts", "import '../shared/x.ts';\n");
    assert_eq!(p.programs("/shared/w.js"), Checked);
}

/// A resolver that reads no configuration (`RelativeResolver`): a JavaScript file's coverage
/// is unknown, so the rules leave there what a checking program would report (a JSDoc `@type`:
/// TS2454 under `checkJs`); a pragma still decides.
#[test]
fn unknown_coverage_is_silent() {
    let source = "export function f() { /** @type {number} */ let x; return x; }\n";
    let mut p = Project::with_checks(RelativeResolver::default(), Checks::default());
    p.update_many([
        ("/src/a.js", source),
        ("/src/b.js", &format!("// @ts-nocheck\n{source}")),
    ]);
    let count = |path: &str| {
        let file = p.graph().file(path).unwrap();
        p.diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code == "solid/no-unassigned-vars")
            .count()
    };
    assert_eq!(count("/src/a.js"), 0);
    assert_eq!(count("/src/b.js"), 1);
}

/// The rule never duplicates TypeScript's check (D12): in a file TypeScript checks, an
/// attribute it types (`title`, `class`, `aria-*`) is left to it, unasked; `data-*`, which it
/// does not check, is reported; another hyphenated name asks the type layer (a gate: without
/// one, nothing). In a file it does not check, every value attribute, as the facts decide.
/// Never `attr:`/`bool:`: removed in Solid 2, the compiler's error (and TypeScript's, for any
/// value) whatever is set there.
#[test]
fn scoped_to_what_typescript_accepts() {
    let view = "import { createSignal } from 'solid-js';
import { count } from './state';
const [local] = createSignal(0);
export const V = () => (
  <svg title={count} class={local} aria-label={count} stroke-width={local}
       data-a={count} data-b={local} attr:title={count} bool:hidden={local} my-attr={count} />
);
";
    let all = |path: &str, p: &Project<NoChecking>| {
        let mut found = local(p, path, "solid/no-accessor-as-prop");
        found.extend(flagged(p, path));
        found.sort();
        found
    };
    // TypeScript: only the untyped attributes; the two other hyphenated ones ask (a gate).
    let mut p = checked(&[("/src/state.ts", STATE), ("/src/view.tsx", view)]);
    assert_eq!(all("/src/view.tsx", &p), ["count", "local"]);
    let batch = p.type_plan();
    let text = p.text(id(&p, "/src/view.tsx")).unwrap();
    let mut asked: Vec<(String, &str)> = batch
        .requests
        .iter()
        .flat_map(|request| &request.questions)
        .map(|question| {
            (
                question.ask.as_str().into_owned(),
                &text[question.span.start as usize..question.span.end as usize],
            )
        })
        .collect();
    asked.sort();
    let asked: Vec<(&str, &str)> = asked
        .iter()
        .map(|(ask, token)| (ask.as_str(), *token))
        .collect();
    assert_eq!(
        asked,
        [
            ("accepts-function", "my-attr"),
            ("accepts-function", "stroke-width"),
            // The imported signal's fix question, gated with `my-attr`'s.
            ("accessor", "count"),
            // The imported signal reported through `data-a`, for the fix.
            ("accessor", "count"),
        ]
    );
    // JavaScript TypeScript does not check: every value attribute.
    let p = checked(&[("/src/state.ts", STATE), ("/src/view.jsx", view)]);
    assert_eq!(all("/src/view.jsx", &p).len(), 7);
    // A `// @ts-check` comment makes TypeScript check it; `// @ts-nocheck` turns it off.
    let checked_js = format!("// @ts-check\n{view}");
    let p = checked(&[("/src/state.ts", STATE), ("/src/view.jsx", &checked_js)]);
    assert_eq!(all("/src/view.jsx", &p).len(), 2);
    let unchecked_ts = format!("// @ts-nocheck\n{view}");
    let p = checked(&[("/src/state.ts", STATE), ("/src/view.tsx", &unchecked_ts)]);
    assert_eq!(all("/src/view.tsx", &p).len(), 7);
    // Pragmas TypeScript does not read as written: a block comment, one after a directive, an
    // earlier `@ts-nocheck` a later `@ts-check` overrides. TypeScript checks these files.
    for header in [
        "/* @ts-nocheck */\n",
        "\"use client\";\n// @ts-nocheck\n",
        "// @ts-nocheck\n// @ts-check\n",
    ] {
        let source = format!("{header}{view}");
        let p = checked(&[("/src/state.ts", STATE), ("/src/view.tsx", &source)]);
        assert_eq!(all("/src/view.tsx", &p).len(), 2, "{header}");
    }
}

/// `checkJs` comes from the resolver (the `tsconfig.json`'s); a configuration change that
/// turns it on or off recomputes the JavaScript files' checks, and their cache entries are
/// kept apart.
#[test]
fn check_js_from_the_resolver() {
    let view = "import { createSignal } from 'solid-js';
import { count } from './state';
const [local] = createSignal(0);
export const V = () => <a title={count} class={local} data-a={count} />;
";
    let store = Arc::new(solid_project::cache::MemoryStore::new());
    let mut p = Project::with_checks(
        CheckJs(std::sync::atomic::AtomicBool::new(true)),
        Checks::default(),
    );
    p.set_store(Some(store.clone()));
    p.update_many([("/src/state.js", STATE), ("/src/view.jsx", view)]);
    let shown = |p: &Project<CheckJs>| {
        let file = p.graph().file("/src/view.jsx").unwrap();
        let text = p.text(file).unwrap();
        p.diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code == "solid/no-accessor-as-prop")
            .map(|diagnostic| {
                text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&p), ["count"]);
    // `checkJs` turned off: the view is rechecked and reported dirty.
    p.graph()
        .resolver()
        .0
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let update = p.invalidate(&["/tsconfig.json"]);
    let file = p.graph().file("/src/view.jsx").unwrap();
    assert!(update.dirty.contains(file));
    assert_eq!(shown(&p), ["count", "local", "count"]);
    // Back on, and a fresh project from the cache: an entry records the coverage it was
    // computed under, so one made under another is a miss.
    p.graph()
        .resolver()
        .0
        .store(true, std::sync::atomic::Ordering::Relaxed);
    p.invalidate(&["/tsconfig.json"]);
    assert_eq!(shown(&p), ["count"]);
    let mut fresh = Project::with_checks(
        CheckJs(std::sync::atomic::AtomicBool::new(false)),
        Checks::default(),
    );
    fresh.set_store(Some(store));
    fresh.update_many([("/src/state.js", STATE), ("/src/view.jsx", view)]);
    assert_eq!(shown(&fresh), ["count", "local", "count"]);
}

/// `solid/no-unassigned-vars` is silent wherever TypeScript checks the file (D12): in
/// JavaScript, under the resolver's `checkJs`: what TypeScript reports (TS2454, a JSDoc `@type`)
/// is left to it, unless `// @ts-nocheck` turns the check off; a variable with no type, read
/// where it is declared, TypeScript does not report (TS2454), so it is reported either way.
#[test]
fn no_unassigned_vars_left_to_check_js() {
    let source = "export function f() { let x; x(); let y; return y.value; }
export function g() { let z; return z + 1; }
export function h() { let w; console.log(w); }
";
    let shown = |check_js: bool, text: &str| {
        let mut p = Project::with_checks(
            CheckJs(std::sync::atomic::AtomicBool::new(check_js)),
            Checks::default(),
        );
        p.update_many([("/src/a.js", text)]);
        let file = p.graph().file("/src/a.js").unwrap();
        p.diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code == "solid/no-unassigned-vars")
            .map(|diagnostic| {
                text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(false, source), ["x", "y", "z", "w"]);
    assert_eq!(shown(true, source), ["x", "y", "z", "w"]);
    let typed = "export function f() { /** @type {number} */ let v; return v; }\n";
    assert!(shown(true, typed).is_empty());
    assert_eq!(shown(true, &format!("// @ts-nocheck\n{typed}")), ["v"]);
}

// rule: event-handlers
/// `solid/event-handlers` looks at attributes only where TypeScript does not check them: the
/// resolver's `checkJs` reaches the single-file checks (`AnalysisOptions::checks_js`), and
/// turning it off rechecks the file.
#[test]
fn event_handlers_follow_check_js() {
    let view = "export const V = () => <button onclick={() => {}} />;\n";
    let mut p = Project::with_checks(
        CheckJs(std::sync::atomic::AtomicBool::new(true)),
        Checks::default(),
    );
    p.update_many([("/src/view.jsx", view)]);
    let shown = |p: &Project<CheckJs>| {
        let file = p.graph().file("/src/view.jsx").unwrap();
        p.diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code == "solid/event-handlers")
            .count()
    };
    assert_eq!(shown(&p), 0);
    p.graph()
        .resolver()
        .0
        .store(false, std::sync::atomic::Ordering::Relaxed);
    p.invalidate(&["/tsconfig.json"]);
    assert_eq!(shown(&p), 1);
}

/// A resolver that counts the coverage questions it is asked (every JavaScript file unchecked).
struct Counting(std::sync::atomic::AtomicUsize);

impl Counting {
    fn asked(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl solid_project::Resolver for Counting {
    fn resolve(
        &self,
        importer: &str,
        specifier: &str,
        files: &solid_project::Lookup<'_>,
    ) -> solid_project::Resolution {
        RelativeResolver::default().resolve(importer, specifier, files)
    }

    fn js_programs(&self, _: &str) -> solid_project::JsPrograms {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        solid_project::JsPrograms::Unchecked
    }
}

/// Round 4: a JavaScript file's coverage is asked of the resolver (whose answer may cost a
/// search of the workspace's configs) only when a rule needs it: a finding in JavaScript with
/// no pragma (or `no-accessor-as-prop`'s use of an import, whose summary decides later). A file
/// with nothing to report, a TypeScript file, and a file whose pragma decides never ask, so a
/// load with no such finding does no coverage work at all.
#[test]
fn coverage_is_asked_only_when_a_rule_needs_it() {
    let unassigned = "export function f() { let x; return x; }\n";
    let mut p = Project::with_checks(
        Counting(std::sync::atomic::AtomicUsize::new(0)),
        Checks::default(),
    );
    p.update_many([
        ("/src/plain.js", "export const n = 1;\n"),
        (
            "/src/view.jsx",
            "import { createSignal } from 'solid-js';\n\
             const label = 'a';\n\
             export const V = () => <button onClick={() => 1} class={label} title=\"a\" />;\n",
        ),
        ("/src/typed.ts", unassigned),
        ("/src/pragma.js", &format!("// @ts-check\n{unassigned}")),
        ("/src/nocheck.js", &format!("// @ts-nocheck\n{unassigned}")),
    ]);
    assert_eq!(p.graph().resolver().asked(), 0);
    let reported = |p: &Project<Counting>, path: &str| {
        let file = p.graph().file(path).unwrap();
        p.diagnostics(file)
            .iter()
            .any(|diagnostic| diagnostic.code == "solid/no-unassigned-vars")
    };
    assert!(reported(&p, "/src/nocheck.js"));
    // Checked: what TypeScript leaves (no type, read where declared), unasked.
    assert!(reported(&p, "/src/pragma.js"));
    assert!(reported(&p, "/src/typed.ts"));
    // A finding in JavaScript with no pragma: asked once, reported where the host says
    // unchecked.
    p.update("/src/found.js", unassigned);
    assert_eq!(p.graph().resolver().asked(), 1);
    assert!(reported(&p, "/src/found.js"));
}

// imports:begin
/// A resolver for `solid/imports` whose runtime link fact is a table (`solid_resolve`'s reads
/// the installed packages; its own tests and `solid_equiv`'s run it against Node): `solid-js`
/// exports `createSignal`, `For` and `untrack`, `@solidjs/web` exports `render`, `Portal`,
/// `For` and `untrack`; `hydrate` is not proven either way in `solid-js`, nor `isServer` in
/// `@solidjs/web`; TypeScript dialects are not answered. Every JavaScript file is unchecked. `asked` counts the fact's questions.
#[derive(Default)]
struct Linked {
    asked: std::sync::atomic::AtomicUsize,
}

impl solid_project::Resolver for Linked {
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

    fn runtime_export(
        &self,
        importer: &str,
        specifier: &str,
        name: &str,
    ) -> solid_project::RuntimeExport {
        use solid_project::{RuntimeExport, RuntimeUnknown};
        self.asked
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if !importer.ends_with(".jsx") {
            return RuntimeExport::Unknown(RuntimeUnknown::Transformed);
        }
        let exports: &[&str] = match specifier {
            "solid-js" => &["createSignal", "For", "untrack"],
            "@solidjs/web" => &["render", "Portal", "For", "untrack"],
            _ => return RuntimeExport::Unknown(RuntimeUnknown::NotInstalled),
        };
        if (specifier, name) == ("solid-js", "hydrate")
            || (specifier, name) == ("@solidjs/web", "isServer")
        {
            RuntimeExport::Unknown(RuntimeUnknown::Format)
        } else if exports.contains(&name) {
            RuntimeExport::Exported
        } else {
            RuntimeExport::Missing
        }
    }
}

/// The text of each `solid/imports` diagnostic of `path`, `+` when it has a fix.
fn imports_shown<R: solid_project::Resolver>(p: &Project<R>, path: &str) -> Vec<String> {
    let file = p.graph().file(path).unwrap();
    let text = p.text(file).unwrap();
    p.diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == "solid/imports")
        .map(|diagnostic| {
            let fixed = if diagnostic.suggestions.is_empty() {
                ""
            } else {
                "+"
            };
            format!(
                "{}{fixed}",
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize]
            )
        })
        .collect()
}

/// `solid/imports` decides from the resolver's runtime link fact alone: a name proven missing
/// where it is written is reported, and fixed when the fact proves the preferred module
/// exports it; a name the module exports (a re-export: the same binding) never; an unknown
/// link never, and no fix on an unknown destination. Never a type question, never the graph's
/// own edges (the packages are not even in it), and each (module, name) asked once per file.
#[test]
fn imports_from_the_runtime_link_fact() {
    let view = "import { For, untrack as u, Portal } from '@solidjs/web';\nimport { useHead, createSignal, render as r, hydrate, isServer } from 'solid-js';\nexport const all = [For, u, Portal, useHead, createSignal, r, hydrate, isServer];\n";
    let alone = "import { render } from 'solid-js';\nexport { render };\n";
    let twice = "import { Portal } from '@solidjs/web';\nimport { render } from 'solid-js';\nimport { render as again } from 'solid-js';\nexport { Portal, render, again };\n";
    let mut p = Project::with_checks(Linked::default(), Checks::default());
    p.update_many([
        ("/src/view.jsx", view),
        ("/src/view.tsx", view),
        ("/src/nocheck.tsx", &format!("// @ts-nocheck\n{view}")),
        ("/src/alone.jsx", alone),
    ]);
    // `useHead` is in neither module here: reported (missing where written), no fix (the web
    // module does not export it either); `render` fixed into the file's `@solidjs/web` import;
    // `isServer` reported with no fix (the destination's link is unknown); `hydrate` (its own
    // link unknown) and the re-exports `For` and `untrack`: silent.
    assert_eq!(
        imports_shown(&p, "/src/view.jsx"),
        ["useHead", "render as r+", "isServer"]
    );
    // TypeScript reports a missing export (TS2305); and where it does not check a TypeScript
    // file, the fact does not answer for one (its imports are erased when unused).
    assert!(imports_shown(&p, "/src/view.tsx").is_empty());
    assert!(imports_shown(&p, "/src/nocheck.tsx").is_empty());
    // No import of `@solidjs/web` to move into: reported, no fix.
    assert_eq!(imports_shown(&p, "/src/alone.jsx"), ["render"]);
    assert_eq!(p.type_plan().questions(), 0);
    // One question per (module, name) of a file, however many specifiers name it.
    let before = p
        .graph()
        .resolver()
        .asked
        .load(std::sync::atomic::Ordering::Relaxed);
    p.update_many([("/src/twice.jsx", twice)]);
    assert_eq!(
        imports_shown(&p, "/src/twice.jsx"),
        ["render+", "render as again+"]
    );
    let asked = p
        .graph()
        .resolver()
        .asked
        .load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(asked - before, 2, "`render` of solid-js, of @solidjs/web");
}

/// A resolver that attests no runtime link (the default: `RelativeResolver`, a host without
/// packages): nothing is reported.
#[test]
fn imports_need_a_resolver_that_reads_the_packages() {
    struct Unchecked;
    impl solid_project::Resolver for Unchecked {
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
    let mut p = Project::with_checks(Unchecked, Checks::default());
    p.update_many([(
        "/src/alone.jsx",
        "import { render } from 'solid-js';\nexport { render };\n",
    )]);
    assert!(imports_shown(&p, "/src/alone.jsx").is_empty());
}

/// Linear in the reported specifiers, in one declaration or one per declaration with the
/// preferred module's import last (gate-pr34 D: each question scanned the file's import records,
/// 19 s at 24,000 declarations). Each (module, name) is asked of the resolver once per file,
/// and the work (`solid_kernel::work`, counted, never timed) at n, 2n and 4n is linear.
#[test]
fn imports_linear_in_reported_specifiers() {
    let views = |n: usize| {
        // Every reported binding is used: the rule leaves an import the module does not keep.
        let used = format!(
            "export const used = [{}];\n",
            (0..n)
                .map(|i| format!("r{i}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let one = format!(
            "import {{ render }} from '@solidjs/web';\nimport {{ {} }} from 'solid-js';\n{used}",
            (0..n)
                .map(|i| format!("render as r{i}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let each = format!(
            "{}import {{ render }} from '@solidjs/web';\n{used}",
            (0..n)
                .map(|i| format!("import {{ render as r{i} }} from 'solid-js';\n"))
                .collect::<String>()
        );
        let renamed = format!(
            "{}import {{ render }} from '@solidjs/web';\n{used}",
            (0..n)
                .map(|i| format!(
                    "import {{ createSignal as s{i}, render as r{i} }} from 'solid-js';\n"
                ))
                .collect::<String>()
        );
        [one, each, renamed]
    };
    for (shape, at) in ["one declaration", "one per declaration", "renamed"]
        .into_iter()
        .zip(0..)
    {
        scaling::assert_linear(
            &format!("solid/imports, {shape}"),
            500,
            |n| (views(n)[at].clone(), n),
            |(view, n)| {
                let mut p = Project::with_checks(Linked::default(), Checks::default());
                p.update_many([("/src/view.jsx", view.as_str())]);
                assert_eq!(imports_shown(&p, "/src/view.jsx").len(), *n);
                // Each (module, name) asked of the resolver once per file.
                let asked = &p.graph().resolver().asked;
                assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 2);
            },
        );
    }
}
// imports:end

/// `solid/no-single-arg-create-effect` in a project (the command line's, the language
/// server's): reported only where the project's configuration says which build runs its modules
/// (`Checks::resolved_with`: no server render, and what the resolver resolves for), and only in
/// JavaScript the coverage fact proves unchecked.
#[test]
fn single_arg_create_effect_needs_the_project_s_build() {
    use solid_compile::host::{Known, Platform, RenderConfig};
    const RULE: &str = "solid/no-single-arg-create-effect";
    const BROWSER: (Platform, Option<&[&str]>) = (Platform::Browser, None);
    const NODE: (Platform, Option<&[&str]>) = (Platform::Node, None);
    // At the module's top level: it runs whenever a build loads the module (research F1,
    // `executes`; an exported function's caller would be unseen).
    let helper = "import { createEffect } from 'solid-js';\ncreateEffect(() => 1);\nexport function compute() {}\n";
    let found_at = |checks: Checks, path: &str| {
        let mut p = Project::with_checks(NoChecking, checks);
        p.update_many([(path, helper)]);
        let file = p.graph().file(path).unwrap();
        p.diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code == RULE)
            .count()
    };
    let found = |checks: Checks| found_at(checks, "/src/helper.js");
    let with = |server_render: Known<bool>, (platform, conditions): (Platform, Option<&[&str]>)| {
        let defaults = Checks::default();
        Checks {
            render: RenderConfig {
                server_render,
                ..defaults.render.clone()
            },
            ..defaults
        }
        .resolved_with(platform, conditions)
    };
    // No server render, resolved for the browser: the client build runs every module.
    assert_eq!(found(with(Known::Known(false), BROWSER)), 1);
    // `--platform node`: `solid-js`'s server entry, which runs a one-function effect (gate-pr23
    // A), whatever conditions are listed with it (opus-pr23-r2 B2: Node adds its own).
    assert_eq!(found(with(Known::Known(false), NODE)), 0);
    let node_development = (Platform::Node, Some(&["development"][..]));
    assert_eq!(found(with(Known::Known(false), node_development)), 0);
    // A browser platform with a runtime's condition: the two disagree, unknown.
    let browser_node = (Platform::Browser, Some(&["node"][..]));
    assert_eq!(found(with(Known::Known(false), browser_node)), 0);
    // A server render, or none said: the helper may be the server's alone (gate-pr23 A).
    assert_eq!(found(with(Known::Known(true), BROWSER)), 0);
    assert_eq!(found(with(Known::Unknown, BROWSER)), 0);
    // A test runner's file: the runner's environment picks Solid's entry (Vitest's
    // `environment: "node"` the server's), which no project setting says (opus-pr23-r2
    // follow-up 4).
    for path in [
        "/src/helper.test.js",
        "/src/__tests__/helper.js",
        "/test/helper.js",
    ] {
        assert_eq!(
            found_at(with(Known::Known(false), BROWSER), path),
            0,
            "{path}"
        );
    }
    // JavaScript a checking program imports (gate-pr23 B): TypeScript's TS2554, not reported;
    // JavaScript none reaches: unknown, silent.
    let mut p = Project::with_checks(AppProgram, with(Known::Known(false), BROWSER));
    p.update_many([
        ("/app/main.ts", "import '../shared/helper.js';\n"),
        ("/shared/helper.js", helper),
        ("/shared/alone.js", helper),
    ]);
    for path in ["/shared/helper.js", "/shared/alone.js"] {
        let file = p.graph().file(path).unwrap();
        assert!(
            p.diagnostics(file)
                .iter()
                .all(|diagnostic| diagnostic.code != RULE),
            "{path}"
        );
    }
}

/// Where the resolver sends a file's Solid specifiers (`Resolver::solid_redirects`), for the
/// tests: per directory prefix, changed as a config edit would.
struct Redirects(std::sync::Mutex<Vec<(&'static str, solid_semantic::calls::Redirected)>>);

impl solid_project::Resolver for Redirects {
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

    fn solid_redirects(&self, importer: &str) -> solid_semantic::calls::Redirected {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|(prefix, _)| importer.starts_with(prefix))
            .map_or(solid_semantic::calls::Redirected::NONE, |(_, found)| *found)
    }
}

/// opus-pr23-r2 B1: a file whose Solid specifiers the project's resolver sends elsewhere (a
/// `tsconfig.json` `paths` alias to a compatibility module) proves no Solid identity, for
/// every rule that reads one (`CheckCx::solid_host`); per file (a sibling package's are
/// Solid's), recomputed when the resolver's configuration changes, and kept apart in the cache.
#[test]
fn solid_identity_follows_the_resolver() {
    use solid_compile::host::{Known, Platform, RenderConfig};
    use solid_semantic::calls::{Redirected, SolidPackage};
    const EFFECT: &str = "solid/no-single-arg-create-effect";
    const OPTIONS: &str = "solid/no-restated-default-options";
    const UNUSED: &str = "solid/no-unused-signal";
    let view = "import { createEffect, createMemo, createSignal } from 'solid-js';
createEffect(() => 1);
export const memo = createMemo(() => 1, { lazy: false });
const [unused, setUnused] = createSignal(0);
setUnused(1);
";
    let checks = || {
        let defaults = Checks::default();
        Checks {
            render: RenderConfig {
                server_render: Known::Known(false),
                ..defaults.render.clone()
            },
            ..defaults
        }
        .resolved_with::<&str>(Platform::Browser, None)
    };
    let solid_js = Redirected::NONE.with(SolidPackage::SolidJs);
    let store = Arc::new(solid_project::cache::MemoryStore::new());
    let mut p = Project::with_checks(
        Redirects(std::sync::Mutex::new(vec![("/compat/", solid_js)])),
        checks(),
    );
    p.set_store(Some(store.clone()));
    p.update_many([("/app/view.jsx", view), ("/compat/view.jsx", view)]);
    let found = |p: &Project<Redirects>, path: &str| {
        let file = p.graph().file(path).unwrap();
        let count = |rule: &str| {
            p.diagnostics(file)
                .iter()
                .filter(|diagnostic| diagnostic.code == rule)
                .count()
        };
        (count(EFFECT), count(OPTIONS), count(UNUSED))
    };
    assert_eq!(found(&p, "/app/view.jsx"), (1, 1, 1));
    assert_eq!(found(&p, "/compat/view.jsx"), (0, 0, 0));
    // The alias removed (a `tsconfig.json` edit): the file is rechecked and reported dirty; the
    // other, whose answer did not change, is not.
    p.graph().resolver().0.lock().unwrap().clear();
    let update = p.invalidate(&["/compat/tsconfig.json"]);
    let compat = p.graph().file("/compat/view.jsx").unwrap();
    let app = p.graph().file("/app/view.jsx").unwrap();
    assert!(update.dirty.contains(compat));
    assert!(!update.dirty.contains(app));
    assert_eq!(found(&p, "/compat/view.jsx"), (1, 1, 1));
    // An alias of `@solidjs/web` alone, added for the other: Solid's packages import each
    // other, so no identity is proven there either.
    let web = Redirected::NONE.with(SolidPackage::Web);
    p.graph().resolver().0.lock().unwrap().push(("/app/", web));
    let update = p.invalidate(&["/app/tsconfig.json"]);
    assert!(update.dirty.contains(app));
    assert!(!update.dirty.contains(compat));
    assert_eq!(found(&p, "/app/view.jsx"), (0, 0, 0));
    assert_eq!(found(&p, "/compat/view.jsx"), (1, 1, 1));
    // A fresh project from the same cache under another answer: an entry records the answer
    // it was computed under, so one made under another is a miss.
    for (redirects, expected) in [
        (vec![("/compat/", solid_js)], [(1, 1, 1), (0, 0, 0)]),
        (vec![], [(1, 1, 1), (1, 1, 1)]),
        (vec![("/", Redirected::ALL)], [(0, 0, 0), (0, 0, 0)]),
    ] {
        let mut fresh = Project::with_checks(Redirects(std::sync::Mutex::new(redirects)), checks());
        fresh.set_store(Some(store.clone()));
        fresh.update_many([("/app/view.jsx", view), ("/compat/view.jsx", view)]);
        assert_eq!(
            [
                found(&fresh, "/app/view.jsx"),
                found(&fresh, "/compat/view.jsx")
            ],
            expected
        );
    }
}
/// #130: the cross-module rule reads Solid's identity as the single-file checks do
/// (`CheckCx::solid_host`). A report rests on the reporting module and, for an imported
/// signal, the module declaring it (`Project::rests_on`); where the resolver redirects a
/// Solid specifier for one of them (a `tsconfig.json` `paths` mapping of `solid-js`), or the
/// bundler's aliases (the checks' render, or `Project::set_bundler_aliases`) touch one, the
/// report is left out. Nothing changes where neither does.
#[test]
fn cross_module_rules_follow_solid_identity() {
    use solid_compile::host::{Alias, Known};
    use solid_semantic::calls::Redirected;
    const RULE: &str = "solid/no-accessor-as-prop";
    let state = "import { createSignal } from 'solid-js';\nexport const [count, setCount] = createSignal(0);\n";
    let app = "import { count } from '../state/count.js';\nexport const App = () => <div data-count={count} />;\n";
    let local = "import { createSignal } from 'solid-js';\nconst [n] = createSignal(0);\nexport const Local = () => <div data-n={n} />;\n";
    let files = [
        ("/state/count.js", state),
        ("/app/App.jsx", app),
        ("/local/Local.jsx", local),
    ];
    let reported = |p: &Project<Redirects>| -> Vec<&str> {
        ["/app/App.jsx", "/local/Local.jsx"]
            .into_iter()
            .filter(|path| {
                let file = p.graph().file(path).unwrap();
                p.diagnostics(file)
                    .iter()
                    .any(|diagnostic| diagnostic.code == RULE)
            })
            .collect()
    };
    let project = |redirects: Vec<(&'static str, Redirected)>, aliases: Option<Vec<Alias>>| {
        let mut checks = Checks::default();
        if let Some(aliases) = aliases {
            checks.render.aliases = Known::Known(aliases);
        }
        let mut p = Project::with_checks(Redirects(std::sync::Mutex::new(redirects)), checks);
        p.update_many(files);
        p
    };
    // No redirect, no alias: as before.
    let p = project(vec![], None);
    assert_eq!(reported(&p), ["/app/App.jsx", "/local/Local.jsx"]);
    let app_file = p.graph().file("/app/App.jsx").unwrap();
    let diagnostic = p
        .diagnostics(app_file)
        .into_iter()
        .find(|diagnostic| diagnostic.code == RULE)
        .unwrap()
        .clone();
    assert_eq!(
        p.rests_on(app_file, &diagnostic).unwrap(),
        [app_file, p.graph().file("/state/count.js").unwrap()]
    );
    // Aliases that touch no Solid specifier change nothing.
    let p = project(
        vec![],
        Some(vec![Alias::Text {
            find: "~".into(),
            replacement: "/src".into(),
        }]),
    );
    assert_eq!(reported(&p), ["/app/App.jsx", "/local/Local.jsx"]);
    // The resolver redirects `solid-js` everywhere: silent.
    let p = project(vec![("/", Redirected::ALL)], None);
    assert!(reported(&p).is_empty());
    // Only for the module declaring the imported signal: the importer's report rests on it.
    let p = project(vec![("/state/", Redirected::ALL)], None);
    assert_eq!(reported(&p), ["/local/Local.jsx"]);
    // Only for the importer.
    let p = project(vec![("/app/", Redirected::ALL)], None);
    assert_eq!(reported(&p), ["/local/Local.jsx"]);
    // Only for the module declaring its own signal.
    let p = project(vec![("/local/", Redirected::ALL)], None);
    assert_eq!(reported(&p), ["/app/App.jsx"]);
    // The checks' render aliases `solid-js`, or holds an entry it cannot describe: silent.
    for alias in [
        Alias::Text {
            find: "solid-js".into(),
            replacement: "/wrapper.js".into(),
        },
        Alias::Opaque,
    ] {
        let p = project(vec![], Some(vec![alias]));
        assert!(reported(&p).is_empty());
    }
    // A configuration edit that moves the declaring module's redirect (a `tsconfig.json`
    // edit): the importer whose report rests on it is dirty (a host publishes it again).
    let p_state = vec![("/state/", Redirected::ALL)];
    let mut p = project(vec![], None);
    assert_eq!(reported(&p), ["/app/App.jsx", "/local/Local.jsx"]);
    *p.graph().resolver().0.lock().unwrap() = p_state;
    let update = p.invalidate(&["/state/tsconfig.json"]);
    let app_file = p.graph().file("/app/App.jsx").unwrap();
    let local_file = p.graph().file("/local/Local.jsx").unwrap();
    assert!(update.dirty.contains(app_file));
    assert!(!update.dirty.contains(local_file));
    assert_eq!(reported(&p), ["/local/Local.jsx"]);
    p.graph().resolver().0.lock().unwrap().clear();
    let update = p.invalidate(&["/state/tsconfig.json"]);
    assert!(update.dirty.contains(app_file));
    assert_eq!(reported(&p), ["/app/App.jsx", "/local/Local.jsx"]);
    // The bundler's aliases given apart (a host whose module checks run elsewhere), and back.
    let mut p = project(vec![], None);
    p.set_bundler_aliases(Some(vec![Alias::Regex {
        source: "^solid-js$".into(),
        flags: String::new(),
    }]));
    assert!(reported(&p).is_empty());
    p.set_bundler_aliases(Some(vec![Alias::Text {
        find: "@".into(),
        replacement: "/src".into(),
    }]));
    assert_eq!(reported(&p), ["/app/App.jsx", "/local/Local.jsx"]);
}

// removed-api:begin
/// A resolver for `solid/removed-api` whose runtime facts are tables (`solid_resolve`'s read
/// the installed packages; its own tests and `solid_equiv`'s run them against Node): Solid
/// 2.0.4's `solid-js` exports `createSignal` and `isEqual`, `@solidjs/web` `render` and
/// `mergeProps`; `solid-js`'s 1.x subpaths load nowhere. TypeScript dialects are not answered.
/// Every JavaScript file is unchecked.
#[derive(Default)]
struct Solid2;

impl solid_project::Resolver for Solid2 {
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

    fn runtime_export(
        &self,
        importer: &str,
        specifier: &str,
        name: &str,
    ) -> solid_project::RuntimeExport {
        use solid_project::{RuntimeExport, RuntimeUnknown};
        if !importer.ends_with(".jsx") {
            return RuntimeExport::Unknown(RuntimeUnknown::Transformed);
        }
        let exports: &[&str] = match specifier {
            "solid-js" => &["createSignal", "isEqual"],
            "@solidjs/web" => &["render", "mergeProps"],
            _ => return RuntimeExport::Unknown(RuntimeUnknown::NotInstalled),
        };
        if exports.contains(&name) {
            RuntimeExport::Exported
        } else {
            RuntimeExport::Missing
        }
    }

    fn runtime_module(&self, importer: &str, specifier: &str) -> solid_project::RuntimeModule {
        use solid_project::{RuntimeModule, RuntimeUnknown};
        if !importer.ends_with(".jsx") {
            return RuntimeModule::Unknown(RuntimeUnknown::Transformed);
        }
        match specifier {
            "solid-js" | "@solidjs/web" => RuntimeModule::Loads,
            _ if specifier.starts_with("solid-js/") => RuntimeModule::NotExported,
            _ => RuntimeModule::Unknown(RuntimeUnknown::NotInstalled),
        }
    }
}

/// The text of each `solid/removed-api` diagnostic of `path`, `+` when it has a fix.
fn removed_shown<R: solid_project::Resolver>(p: &Project<R>, path: &str) -> Vec<String> {
    let file = p.graph().file(path).unwrap();
    let text = p.text(file).unwrap();
    p.diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == "solid/removed-api")
        .map(|diagnostic| {
            let fixed = if diagnostic.suggestions.is_empty() {
                ""
            } else {
                "+"
            };
            format!(
                "{}{fixed}",
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize]
            )
        })
        .collect()
}

/// `solid/removed-api`'s API part decides from the resolver's runtime facts alone: a 1.x name
/// proven missing is reported (fixed only for `equalFn` where `isEqual` is proven to link), a
/// name the module still exports never, a 1.x subpath that loads nowhere once at its module;
/// never a type question. Without a resolver that reads the packages, nothing.
#[test]
fn removed_api_from_the_runtime_facts() {
    let view = "import { createResource, equalFn, createSignal } from 'solid-js';\nimport { mergeProps, renderToStringAsync } from '@solidjs/web';\nimport { render, createDynamic } from 'solid-js/web';\nimport 'solid-js/store';\nexport const all = [createResource, equalFn, createSignal, mergeProps, renderToStringAsync, render, createDynamic];\n";
    let mut p = Project::with_checks(Solid2, Checks::default());
    p.update_many([
        ("/src/view.jsx", view),
        ("/src/view.tsx", view),
        ("/src/nocheck.tsx", &format!("// @ts-nocheck\n{view}")),
    ]);
    assert_eq!(
        removed_shown(&p, "/src/view.jsx"),
        [
            "createResource",
            "equalFn+",
            "renderToStringAsync",
            "'solid-js/web'",
            "'solid-js/store'"
        ]
    );
    // TypeScript reports them (TS2305, TS2724, TS2307); where it does not check a TypeScript
    // file, the facts do not answer for one (unused imports are erased).
    assert!(removed_shown(&p, "/src/view.tsx").is_empty());
    assert!(removed_shown(&p, "/src/nocheck.tsx").is_empty());
    assert_eq!(p.type_plan().questions(), 0);
    let mut p = Project::with_checks(NoChecking, Checks::default());
    p.update_many([("/src/view.jsx", view)]);
    assert!(removed_shown(&p, "/src/view.jsx").is_empty());
}

/// The JSX part reads `render.generate`: the web outputs' verdicts, nothing for universal
/// output or an unknown one; in TypeScript only where it answers it reports no TS2322 there (no
/// type layer here: silent).
#[test]
fn removed_api_jsx_by_the_render_config() {
    use solid_semantic::host::{Known, OutputMode};
    let view = "export const V = () => <div classList={{ a: true }} on:click={() => 1} />;\n";
    let shown = |generate: Known<OutputMode>, path: &str| {
        let checks = Checks {
            render: solid_semantic::host::RenderConfig {
                generate,
                ..Checks::default().render
            },
            ..Checks::default()
        };
        let mut p = Project::with_checks(NoChecking, checks);
        p.update_many([(path, view)]);
        removed_shown(&p, path)
    };
    for generate in [OutputMode::Dom, OutputMode::Ssr] {
        assert_eq!(
            shown(Known::Known(generate), "/src/view.jsx"),
            ["classList={{ a: true }}", "on:click={() => 1}"]
        );
    }
    assert!(shown(Known::Known(OutputMode::Universal), "/src/view.jsx").is_empty());
    assert!(
        shown(
            Known::Known(OutputMode::Dynamic(vec!["div".to_owned()])),
            "/src/view.jsx"
        )
        .is_empty()
    );
    assert!(shown(Known::Unknown, "/src/view.jsx").is_empty());
    assert!(shown(Known::Known(OutputMode::Dom), "/src/view.tsx").is_empty());
}
// removed-api:end

// validate-jsx-nesting: begin
/// `solid/validate-jsx-nesting` in the store (the CLI's and the language server's host): with
/// `generate` unknown, a template is reported only when every web mode refuses it, so a
/// `<textarea>`'s two holes (refused by the DOM only) are silent until the project says it
/// builds for the DOM.
#[test]
fn validate_jsx_nesting_in_every_mode_the_project_may_build() {
    use solid_semantic::host::{Known, OutputMode};
    let source = "export const A = () => <p><div /></p>;\nexport const B = (p: { a: string; b: string }) => <textarea>{p.a}{p.b}</textarea>;\n";
    let rule = solid_compile::check::rule("solid/validate-jsx-nesting").unwrap();
    let run = |generate: Known<OutputMode>| {
        let mut checks = Checks {
            rules: vec![solid_compile::RuleSetting::new(
                rule,
                solid_kernel::Severity::Error,
            )],
            ..Checks::default()
        };
        checks.render.generate = generate;
        let mut project = Project::with_checks(NoChecking, checks);
        project.update_many([("/src/a.tsx", source)]);
        local(&project, "/src/a.tsx", "solid/validate-jsx-nesting")
    };
    assert_eq!(run(Known::Unknown), ["<p><div /></p>"]);
    assert_eq!(
        run(Known::Known(OutputMode::Dom)),
        ["<p><div /></p>", "<textarea>{p.a}{p.b}</textarea>"]
    );
    assert!(run(Known::Known(OutputMode::Universal)).is_empty());
}
// validate-jsx-nesting: end

/// Review lane-a nit: a function written as an attribute's value reads as one sentence (the
/// message had runs of spaces where its lines were joined).
#[test]
fn a_function_value_s_message_has_no_runs_of_spaces() {
    // Placed in a page: a report base never made needs it (review 7 B7).
    let p = checked(&[(
        "/src/a.jsx",
        "import { render } from \"@solidjs/web\";\nrender(() => <div title={() => 1} />, document.getElementById(\"root\"));\n",
    )]);
    let file = id(&p, "/src/a.jsx");
    let messages: Vec<String> = p
        .local_diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == "solid/no-accessor-as-prop")
        .map(|diagnostic| diagnostic.message.to_string())
        .collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(!messages[0].contains("  "), "{}", messages[0]);
    assert!(
        messages[0].contains("set (an attribute holds"),
        "{}",
        messages[0]
    );
}
