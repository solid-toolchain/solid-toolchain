//! The project store's checks (D10): each file's analysis and diagnostics equal the compiler's
//! own `analyze` and `check` from one parse; the cross-module rule `solid/no-accessor-as-prop`
//! reported and not reported (re-export chains, namespaces, shadowing, attribute kinds); the
//! split between single-file results (never recomputed for a dependency's edit) and
//! cross-module ones; and a randomized test of the incremental store against a project built
//! from scratch.

use std::collections::BTreeMap;
use std::sync::Arc;

use solid_compile::{AnalyzeOptions, CheckAnalysis, CheckOptions, Session};
use solid_project::solid_summary::summarize;
use solid_project::{Checks, FileId, Project, RelativeResolver};

fn checked(files: &[(&str, &str)]) -> Project<RelativeResolver> {
    let mut project = Project::with_checks(RelativeResolver::default(), Checks::default());
    project.update_many(files.iter().copied());
    project
}

fn id(project: &Project<RelativeResolver>, path: &str) -> FileId {
    project
        .graph()
        .file(path)
        .unwrap_or_else(|| panic!("no {path}"))
}

/// The cross-module diagnostics of `path`, as `(rule, the source they cover)`.
fn cross(project: &Project<RelativeResolver>, path: &str) -> Vec<(String, String)> {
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

fn flagged(project: &Project<RelativeResolver>, path: &str) -> Vec<String> {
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
  <div class={count} title={doubled} data-x={pair} attr:aria-label={c} bool:hidden={s.count}
       id={theDefault} style={(count)}>
    <input value={count!} />
    <span class={store} title={label} lang={format} dir={setCount} />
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
    <div class={count()} title={`${count()}`} onClick={count} on:click={count} ref={count}
         prop:value={count} use:thing={count} children={count} data-a={external}
         data-b={store} data-c={setCount} data-d={local}>
      {count}
      <Comp value={count} />
      <my-element value={count} />
      <button is=\"fancy-button\" value={count} />
      <Show when={count}>{count}</Show>
      {[1].map((count) => <i title={count} />)}
    </div>
  );
};
function shadow(count) { return <b title={count} />; }
async function act() { 'use server'; return <p title={count} />; }
",
        ),
    ]);
    assert_eq!(flagged(&p, "/src/view.tsx"), Vec::<String>::new());
}

/// The single-file diagnostics of `path` of `rule`, as the source they cover.
fn local(project: &Project<RelativeResolver>, path: &str, rule: &str) -> Vec<String> {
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
    let source = "import { createSignal, createMemo, createStore } from 'solid-js';
const [count, setCount] = createSignal(0);
export const View = (props) => {
  const doubled = createMemo(() => count() * 2);
  const [store] = createStore({});
  let [later] = createSignal(1);
  later = () => 2;
  const plain = () => 1;
  return (
    <div class={count} title={doubled} data-a={(count)} data-b={store} data-c={setCount}
         data-d={plain} data-e={later} onClick={count} ref={count} prop:value={count}>
      {count}
      <Comp value={count} />
      <my-element value={count} />
      <i title={count()} />
    </div>
  );
};
function Shadow(count) { return <b title={count} />; }
";
    let p = checked(&[("/src/view.tsx", source)]);
    assert_eq!(
        local(&p, "/src/view.tsx", "solid/no-accessor-as-prop"),
        ["count", "doubled", "count"]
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
        fixed.contains("<div class={count()} title={doubled}"),
        "{fixed}"
    );
    // The fix compiles and removes the diagnostic.
    let p = checked(&[("/src/view.tsx", &fixed)]);
    assert_eq!(
        local(&p, "/src/view.tsx", "solid/no-accessor-as-prop"),
        ["doubled", "count"]
    );
    // Not Solid's primitive, or in a `"use server"` module.
    let p = checked(&[
        (
            "/src/a.tsx",
            "import { createSignal } from './signals';\nconst [count] = createSignal(0);\nexport const A = () => <i title={count} />;\n",
        ),
        (
            "/src/b.tsx",
            "'use server';\nimport { createSignal } from 'solid-js';\nconst [count] = createSignal(0);\nexport async function f() { return <i title={count} />; }\n",
        ),
    ]);
    assert!(local(&p, "/src/a.tsx", "solid/no-accessor-as-prop").is_empty());
    assert!(local(&p, "/src/b.tsx", "solid/no-accessor-as-prop").is_empty());
}

#[test]
fn a_use_server_module_and_unknown_imports_are_not_reported() {
    let p = checked(&[
        ("/src/state.ts", STATE),
        (
            "/src/server.tsx",
            "'use server';\nimport { count } from './state';\nexport async function f() { return <a title={count} />; }\n",
        ),
        (
            "/src/view.tsx",
            "import { missing } from './state';\nimport { gone } from './nowhere';\nexport const V = () => <a title={missing} href={gone} />;\n",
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
             export const V = () => <a title={total} href={other} lang={doubled} dir={ns} />;\n",
        ),
    ]);
    assert_eq!(flagged(&p, "/src/view.tsx"), ["total", "doubled"]);
}

#[test]
fn a_dependency_edit_reruns_only_cross_module_results() {
    let mut p = checked(&[
        ("/src/state.ts", STATE),
        ("/src/barrel.ts", "export * from './state';\n"),
        (
            "/src/view.tsx",
            "import { count } from './barrel';\n\
             export const V = ({ a }) => <a title={count}>{a}</a>;\n",
        ),
    ]);
    let view = id(&p, "/src/view.tsx");
    let analysis = Arc::clone(p.analysis(view).unwrap());
    let local = p.local_diagnostics(view).to_vec();
    assert!(local.iter().any(|d| d.code == "solid/no-destructure"));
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
            "import { count } from './state';\nexport const V = ({ a }) => <a title={count}>{a}</a>;\n",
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

/// Every JSX input of the repository (and the fetched corpus when present): what the store
/// keeps from its one parse equals the compiler's `analyze` and `check` and `summarize`, each
/// run on its own on the full analysis (render plans and D4's tables), while the store runs the
/// check-only one (`analyze_for_checks`) and computes `analysis` on request.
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
    let checks = Checks::default();
    let files: Vec<(String, String)> = inputs
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            Some((path.to_string_lossy().into_owned(), text))
        })
        .collect();
    let mut p = Project::with_checks(RelativeResolver::default(), checks.clone());
    p.update_many(
        files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let mut compared = 0;
    for (path, text) in &files {
        let file = id(&p, &solid_project::normalize_path(path));
        let transform = checks.transform(path);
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
    }
    out
}

/// What a file's checks hold, by path (ids differ between projects).
fn results(p: &Project<RelativeResolver>, path: &str) -> (Vec<String>, Vec<String>) {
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
    let paths: Vec<String> = ["/src", "/src/ui"]
        .iter()
        .flat_map(|dir| ["a.ts", "b.tsx", "index.ts", "c.tsx"].map(|file| format!("{dir}/{file}")))
        .collect();
    let specifiers = ["./a", "./b", "./c", ".", "./ui", "..", "../a", "pkg"];
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    let mut p = Project::with_checks(RelativeResolver::default(), Checks::default());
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
        let mut fresh = Project::with_checks(RelativeResolver::default(), Checks::default());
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

/// eslint-plugin-solid's `no-accessor-as-prop` suite (0.20.1, MIT), the closest to
/// `solid/no-accessor-as-prop`: its signals declared in the file itself.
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
        let p = checked(&[("/src/a.tsx", source)]);
        assert!(
            local(&p, "/src/a.tsx", "solid/no-accessor-as-prop").is_empty(),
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
        // A plain function, or an arrow written there: not a signal, the rule's subject. Whether
        // the author meant to call it is not something the file says (a `prop:` or a custom
        // element's property may take a function).
        (
            "const getTitle = () => \"hello\";\nlet el = <div title={getTitle} />;",
            None,
        ),
        ("let el = <div title={() => \"hello\"} />;", None),
    ];
    for (source, expected) in invalid {
        let p = checked(&[("/src/a.tsx", source)]);
        let found = local(&p, "/src/a.tsx", "solid/no-accessor-as-prop");
        assert_eq!(found, expected.into_iter().collect::<Vec<_>>(), "{source}");
        if expected.is_some() {
            let file = id(&p, "/src/a.tsx");
            let diagnostic = &p.local_diagnostics(file)[0];
            let fixed = diagnostic.suggestions[0].apply(source);
            let p = checked(&[("/src/a.tsx", &fixed)]);
            assert!(
                local(&p, "/src/a.tsx", "solid/no-accessor-as-prop").is_empty(),
                "{fixed}"
            );
        }
    }
}
