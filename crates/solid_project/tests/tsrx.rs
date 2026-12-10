//! `.tsrx` files in the store (ARCHITECTURE.md D11 part 2): loaded through
//! `solid_frontend::load` like any source, so the D6 rules, the summaries (D8) and the
//! cross-module rules read them with no logic of their own; what the store keeps is filtered as
//! the tools report it (nothing on generated code, fixes on authored text that reload as TSRX, a
//! repeated diagnostic once).
//!
//! - a mixed `.tsx`/`.ts`/`.tsrx` project: a signal exported by a `.tsrx` module used through a
//!   re-export by a `.tsx` file, the reverse, summaries and resolution of `./view` to
//!   `view.tsrx`;
//! - over every `.tsrx` input of the repository: the store's results equal the separate entry
//!   points (`analyze`, the rules on the full analysis, `summarize_parsed`) under the filters, no
//!   diagnostic lands on generated code or repeats, and every offered fix compiles as TSRX and
//!   removes its diagnostic.

#![cfg(feature = "tsrx")]

use oxc_allocator::Allocator;
use solid_compile::{AnalyzeOptions, Session, TransformOptions};
use solid_frontend::{FrontEnd, LoadOptions};
use solid_kernel::{Diagnostic, Severity};
use solid_project::solid_summary::{ExportKind, summarize_parsed};
use solid_project::{Checks, FileId, Project, RelativeResolver, Resolved};

/// The default checks, the static marker and built-ins they analyze with attested: TSRX lowers
/// `@if`/`@for`/`@switch` and a dynamic tag to unbound `<Show>`/`<For>`/`<Switch>`/`<Dynamic>`,
/// Solid's only under the build's `builtIns`, which a project host must be told (W4).
fn attested() -> Checks {
    let checks = Checks::default();
    Checks {
        render: solid_semantic::host::RenderConfig {
            static_marker: solid_semantic::host::Known::Known(checks.static_marker.clone()),
            built_ins: solid_semantic::host::Known::Known(checks.built_ins.clone()),
            ..checks.render.clone()
        },
        ..checks
    }
}

fn checked(files: &[(&str, &str)]) -> Project<RelativeResolver> {
    let mut project = Project::with_checks(RelativeResolver::default(), attested());
    project.update_many(files.iter().copied());
    project
}

fn id(project: &Project<RelativeResolver>, path: &str) -> FileId {
    project
        .graph()
        .file(path)
        .unwrap_or_else(|| panic!("no {path}"))
}

/// Every diagnostic of `path` as `(rule, the source it covers)`.
fn reported(project: &Project<RelativeResolver>, path: &str) -> Vec<(String, String)> {
    let file = id(project, path);
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .into_iter()
        .map(|diagnostic| {
            (
                diagnostic.code.to_owned(),
                text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned(),
            )
        })
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

const STATE_TSRX: &str = "import { createSignal } from 'solid-js';
export const [count, setCount] = createSignal(0);
export const label = 'x';

export function Counter(props) @{
  <button onClick={() => setCount(count() + 1)}>{count()}</button>
}
";

#[test]
fn a_tsx_file_reads_a_signal_a_tsrx_module_exports() {
    let mut p = checked(&[
        ("/src/state.tsrx", STATE_TSRX),
        (
            "/src/barrel.ts",
            "export { count as total, label } from './state';\n",
        ),
        (
            "/src/view.tsx",
            "import { total, label } from './barrel';
import { count } from './state';
export const View = () => <div data-class={total} data-title={label} data-x={count} />;
",
        ),
    ]);
    let state = id(&p, "/src/state.tsrx");
    // `./state` resolves to the `.tsrx` file, summarized by the normal path.
    assert_eq!(
        p.resolve_export(state, "count").kind(),
        Some(ExportKind::Signal)
    );
    assert_eq!(
        p.resolve_export(state, "Counter").kind(),
        Some(ExportKind::Component)
    );
    assert_eq!(
        reported(&p, "/src/view.tsx"),
        pairs(&[
            ("solid/no-accessor-as-prop", "total"),
            ("solid/no-accessor-as-prop", "count")
        ])
    );
    assert!(
        p.diagnostics(state).is_empty(),
        "{:?}",
        p.diagnostics(state)
    );
    // The origin's view is kept for the `.tsrx` module only.
    assert!(p.generated_spans(state).is_some());
    assert_eq!(p.generated_spans(id(&p, "/src/view.tsx")), None);

    // The `.tsrx` module's export turns into a value: the importer through the barrel is
    // rechecked and the diagnostics go.
    let update = p.update(
        "/src/state.tsrx",
        &STATE_TSRX.replace(
            "export const [count, setCount] = createSignal(0);",
            "export const count = 1; const setCount = (n) => n;",
        ),
    );
    assert!(update.dirty.files.contains(&id(&p, "/src/view.tsx")));
    assert!(reported(&p, "/src/view.tsx").is_empty());
}

#[test]
fn a_tsrx_file_reads_a_signal_a_tsx_module_exports() {
    let app = "import { count, doubled } from './state';
import * as s from './state';
import { View } from './view';

export function App() @{
  <main data-class={count} data-title={doubled()}>
    @if (s.count() > 1) {
      <p data-x={s.count}>many</p>
    }
    <View />
  </main>
}
";
    let p = checked(&[
        (
            "/src/state.ts",
            "import { createSignal, createMemo } from 'solid-js';
export const [count] = createSignal(0);
export const doubled = createMemo(() => count() * 2);
",
        ),
        (
            "/src/view.tsrx",
            "export function View() @{\n  <p>view</p>\n}\n",
        ),
        ("/src/App.tsrx", app),
    ]);
    assert_eq!(
        reported(&p, "/src/App.tsrx"),
        pairs(&[
            ("solid/no-accessor-as-prop", "count"),
            ("solid/no-accessor-as-prop", "s.count")
        ])
    );
    let file = id(&p, "/src/App.tsrx");
    let view = id(&p, "/src/view.tsrx");
    assert!(
        p.graph()
            .imports(file)
            .any(|(record, target)| record.specifier == "./view"
                && target == solid_project::Target::File(view))
    );
    assert_eq!(
        p.resolve_import(
            file,
            "./view",
            &solid_project::Imported::Name("View".to_owned())
        ),
        Resolved::Export {
            file: view,
            name: "View".to_owned(),
            kind: ExportKind::Component
        }
    );
    // The related declaration of a cross-module diagnostic is found by the use, which has
    // its authored span.
    assert!(p.uses(file).iter().all(|found| !found.span.is_empty()));
}

#[test]
fn the_rules_report_on_authored_tsrx_and_their_fixes_reload() {
    let source = "import { createSignal } from 'solid-js';

export function View(props) @{
  const [on, setOn] = createSignal(false);
  const { title } = props;
  <section data-class={on} data-title={title}>
    @switch (props.kind) {
      @case 1: {
        <b>{on()}</b>
      }
      @default: {
        <i>{title}</i>
      }
    }
  </section>
}
";
    let p = checked(&[("/src/view.tsrx", source)]);
    let found = reported(&p, "/src/view.tsrx");
    assert!(
        found.contains(&("solid/no-accessor-as-prop".to_owned(), "on".to_owned())),
        "{found:?}"
    );
    let file = id(&p, "/src/view.tsrx");
    let fix = p
        .diagnostics(file)
        .into_iter()
        .find(|diagnostic| diagnostic.code == "solid/no-accessor-as-prop")
        .and_then(|diagnostic| diagnostic.suggestions.first().cloned())
        .expect("a fix to `on()`");
    let fixed = fix.apply(source);
    assert!(fixed.contains("<section data-class={on()}"), "{fixed}");
    let p = checked(&[("/src/view.tsrx", &fixed)]);
    assert!(
        !reported(&p, "/src/view.tsrx")
            .iter()
            .any(|(rule, _)| rule == "solid/no-accessor-as-prop")
    );
}

/// `no-destructure` on a `.tsrx` file, through a shorthand attribute and a dynamic tag: the
/// destructured props are reported, with no fix. A key that follows a signal (`value={name()}`)
/// gets no parameter fix (#247), and a pattern whose every key is constant is not reported, so
/// the rule offers its parameter fix in effect never. (Before #247 this test applied that fix
/// and checked TSRX's spelling of it: `solid_tsrx::spelling`'s shorthands and dynamic tags.)
#[test]
fn a_destructured_parameter_through_a_shorthand_or_a_dynamic_tag_is_reported_without_a_fix() {
    let source = "import { createSignal } from 'solid-js';
const [name, setName] = createSignal('x');
export { setName };
function View({ as, value }) @{
  <{as} class=\"x\">
    <input {value} />
  </{as}>
}
export function Page() @{
  <View as=\"div\" value={name()} />
}
";
    let p = checked(&[("/src/view.tsrx", source)]);
    let file = id(&p, "/src/view.tsrx");
    let diagnostic = p
        .diagnostics(file)
        .into_iter()
        .find(|diagnostic| diagnostic.code == "solid/no-destructure")
        .expect("the destructured props");
    assert_eq!(diagnostic.suggestions.len(), 0, "{diagnostic:?}");
}

/// A fix that writes a Solid built-in the file does not import (`prefer-for`'s `<For>`) imports
/// it in the same suggestion, on a `.tsrx` file too: the fixed file reloads as TSRX, compiles
/// and clears the diagnostic.
#[test]
fn a_fix_writing_a_built_in_imports_it_on_tsrx() {
    let path = "/src/list.tsrx";
    let source = "import { createSignal } from 'solid-js';

export function List(props) @{
  const [on] = createSignal(false);
  <ul data-on={on()}>{Array.from(props.rows).map((row) => <li>-</li>)}</ul>
}
";
    // A build attested not to hydrate, and rows that show no item: a list read from props may
    // be another on the server, and an item not proven a primitive may run code when shown;
    // either withholds the fix (#232).
    let not_hydrating = || {
        let checks = attested();
        Checks {
            render: solid_semantic::host::RenderConfig {
                hydratable: solid_semantic::host::Known::Known(false),
                ..checks.render.clone()
            },
            ..checks
        }
    };
    let mut p = Project::with_checks(RelativeResolver::default(), not_hydrating());
    p.update_many([(path, source)]);
    let file = id(&p, path);
    let diagnostic = p
        .diagnostics(file)
        .into_iter()
        .find(|diagnostic| diagnostic.code == "solid/prefer-for")
        .expect("the `.map` child");
    let fixed = diagnostic.suggestions[0].apply(source);
    assert_eq!(
        fixed,
        source
            .replace("{ createSignal }", "{ createSignal, For }")
            .replace(
                "{Array.from(props.rows).map((row) => <li>-</li>)}",
                "<For each={Array.from(props.rows)}>{(row) => <li>-</li>}</For>"
            )
    );
    let checks = Checks::default();
    assert!(solid_compile::transform(&fixed, &tsrx_compile(&checks, path)).is_ok());
    let p = checked(&[(path, &fixed)]);
    let left = reported(&p, path);
    assert!(
        !left.iter().any(|(rule, _)| rule == "solid/prefer-for"),
        "{left:?}"
    );
}

/// An expression-position code block in JSX (`{@{ const s = props.n; <b>{s}</b> }}`, the
/// mapper's `Blocks.tsrx`) is not a missed `reactivity` report: the compile inserts the whole
/// block in an effect (`insert(el, () => { const s = props.n; ... })`), so it runs again when
/// `props.n` changes and `s` is never stale. Nothing is reported, and nothing should be: the
/// rules' component detection is not where this is decided (a block has no props parameter of
/// its own, so no rule would read it as a component's setup either way).
#[test]
fn an_expression_code_block_in_jsx_is_tracked_and_not_reported() {
    let path = "/src/inline.tsrx";
    let source =
        "export const Inline = (props) => <div>{@{ const s = props.n; <b>{s}</b> }}</div>;\n";
    let checks = Checks::default();
    let compiled = solid_compile::transform(source, &tsrx_compile(&checks, path))
        .unwrap()
        .code;
    let compact: String = compiled.split_whitespace().collect();
    assert!(
        compact.contains("insert(_el$,()=>{consts=props.n;"),
        "the block is re-run by its insert:\n{compiled}"
    );
    let p = checked(&[(path, source)]);
    assert!(reported(&p, path).is_empty(), "{:?}", reported(&p, path));
}

/// A code block in a component's setup (`const title = @{ ... }`) lowers to a function called in
/// place there: it runs once, with the body, so a `const` it reads a prop into is stale where its
/// JSX shows it (the case a block in JSX is not) and where a timer reads it later, reported on
/// the authored file (with no fix: #241).
#[test]
fn a_code_block_in_setup_is_read_once() {
    let path = "/src/title.tsrx";
    let source = "export function Title(props) @{
  const title = @{ const label = props.name; <span>{label}</span> };
  const later = @{ const id = props.id; setTimeout(() => log(id), 5); <b /> };
  const n = (() => props.n)();
  <h1 data-n={n}>{title}{later}</h1>
}
";
    let p = checked(&[(path, source)]);
    assert_eq!(
        reported(&p, path),
        pairs(&[
            ("solid/reactivity", "label"),
            ("solid/reactivity", "id"),
            ("solid/reactivity", "n")
        ])
    );
    let file = id(&p, path);
    let mut fixed = source.to_owned();
    let mut diagnostics = p.diagnostics(file);
    diagnostics.sort_by_key(|diagnostic| std::cmp::Reverse(diagnostic.span.start));
    let mut offered = 0;
    for diagnostic in diagnostics {
        if let Some(fix) = diagnostic.suggestions.first() {
            fixed = fix.apply(&fixed);
            offered += 1;
        }
    }
    // No fix (#241): the block's `<span>` is held in `title` and inserted where `title` is
    // shown, the timer would read the current value, `log` is a global the module does not
    // show, and `n` holds no plain read of the props.
    assert_eq!(offered, 0);
    assert_eq!(fixed, source);
}

#[test]
fn a_switch_discriminant_is_reported_once() {
    // `kind` holds a prop's value and is read in the `@switch` discriminant, which the lowering
    // copies into each case's `when={kind === ...}`: the rule sees it once per case.
    let source = "export function View(props) @{
  const kind = props.kind;
  @switch (kind) {
    @case 1: {
      <b>one</b>
    }
    @case 2: {
      <i>two</i>
    }
    @default: {
      <u>other</u>
    }
  }
}
";
    let checks = attested();
    let allocator = Allocator::default();
    let front = solid_frontend::load(
        &allocator,
        "/src/view.tsrx",
        source,
        &LoadOptions::default(),
    )
    .unwrap();
    let transform = checks.transform("/src/view.tsrx");
    let mut session = Session::new(
        &allocator,
        front.module,
        "/src/view.tsrx",
        transform.analysis(),
    );
    solid_compile::analyze_in(&mut session, &AnalyzeOptions::new(&transform)).unwrap();
    session.run_checks(&checks.rules);
    let discriminant = source.find("(kind)").unwrap() as u32 + 1;
    let raw = session
        .diagnostics()
        .iter()
        .filter(|d| d.code == "solid/reactivity" && d.span.start == discriminant)
        .count();
    assert_eq!(raw, 2, "one per `@case`: {:?}", session.diagnostics());

    let p = checked(&[("/src/view.tsrx", source)]);
    assert_eq!(
        reported(&p, "/src/view.tsrx"),
        pairs(&[("solid/reactivity", "kind")])
    );
    // No fix: each case's test is a prop of a `<Match>`, a component, whose code a live update
    // would run (#241).
    let file = id(&p, "/src/view.tsrx");
    let diagnostics = p.diagnostics(file);
    assert!(diagnostics[0].suggestions.is_empty(), "{diagnostics:?}");
}

/// Fact M6 (P1, #277): an `@if` inside a class's template lowers to `<Show>`, a component
/// with no source span of its own, which the template's parts do not prove: silent, where the
/// same template with a literal child reports.
#[test]
fn a_tsrx_if_in_a_class_template_is_not_proven() {
    let checks = attested();
    let checks = Checks {
        render: solid_semantic::host::RenderConfig {
            generate: solid_semantic::host::Known::Known(solid_semantic::host::OutputMode::Dom),
            effect_wrapper: solid_semantic::host::Known::Known(true),
            ..checks.render.clone()
        },
        ..checks
    };
    let module = |child: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';
const [on, setOn] = createSignal(false);
export const flip = () => setOn(true);

export function El() @{{
  <div class={{`btn ${{on() ? 'on' : ''}}`}}>
    {child}
  </div>
}}
"
        )
    };
    let class = |child: &str| {
        let mut project = Project::with_checks(RelativeResolver::default(), checks.clone());
        project.update_many([("/src/El.tsrx", module(child).as_str())]);
        reported(&project, "/src/El.tsrx")
            .into_iter()
            .filter(|(rule, _)| rule == "solid/prefer-structured-class")
            .count()
    };
    assert_eq!(class("<b>{'x'}</b>"), 1);
    assert_eq!(class("@if (on()) {\n      <b>{'x'}</b>\n    }"), 0);
}

#[test]
fn a_tsrx_file_that_does_not_lower_is_its_error() {
    let p = checked(&[("/src/bad.tsrx", "export function V() @{\n  @if (x) {\n")]);
    let file = id(&p, "/src/bad.tsrx");
    let diagnostics = p.diagnostics(file);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].severity, Severity::Error);
    assert!(p.summary_error(file).is_some());
}

/// The server-function pass's capture check stays silent on `.tsrx` (#169): Vite's server-function
/// step runs on Solid's compiled output there, not on the module the rules read. Solid's compile
/// drops an attribute whose value folds to `false`, so the first module holds no server function
/// in either build and the pass accepts it, as it accepts the method directive in the second;
/// a capture the pass does reject (the third) is not reported either, since the check cannot
/// tell the two apart without the compile's output.
#[test]
fn server_function_captures_are_silent_on_tsrx() {
    let p = checked(&[
        (
            "/src/folded.tsrx",
            "export function C(props) @{\n  const x = props.a;\n  <div data-a={false && (async () => { \"use server\"; return x; })}>go</div>\n}\n",
        ),
        (
            "/src/method.tsrx",
            "export function C(props) @{\n  <div data-a={false && { async m() { \"use server\"; return 1; } }}>go</div>\n}\n",
        ),
        (
            "/src/handler.tsrx",
            "export function C(props) @{\n  const x = props.a;\n  <button onClick={async () => { \"use server\"; return x; }}>go</button>\n}\n",
        ),
    ]);
    for path in ["/src/folded.tsrx", "/src/method.tsrx", "/src/handler.tsrx"] {
        let server: Vec<_> = reported(&p, path)
            .into_iter()
            .filter(|(rule, _)| {
                rule == "solid/no-invalid-server-capture" || rule == "solid/valid-use-server"
            })
            .collect();
        assert!(server.is_empty(), "{path}: {server:?}");
    }
}

// ---- every `.tsrx` input of the repository --------------------------------------------------

fn tsrx_inputs() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !name.starts_with('.')
                    && !matches!(name.as_str(), "node_modules" | "dist" | "build" | "target")
                {
                    walk(&path, out);
                }
            } else if name.ends_with(".tsrx") {
                out.push(path);
            }
        }
    }
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut paths = Vec::new();
    for dir in ["crates", "conformance", "packages"] {
        walk(&root.join(dir), &mut paths);
    }
    paths.sort();
    let inputs: Vec<(String, String)> = paths
        .into_iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            let path = solid_project::normalize_path(&path.to_string_lossy());
            Some((path, text))
        })
        .collect();
    assert!(inputs.len() >= 90, "{} .tsrx inputs", inputs.len());
    inputs
}

fn load_all(inputs: &[(String, String)]) -> Project<RelativeResolver> {
    let mut p = Project::with_checks(RelativeResolver::default(), Checks::default());
    p.update_many(
        inputs
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    p
}

/// The rules on the full analysis (plans and D4's tables, as `check` runs them), filtered as the
/// tools report a `.tsrx` file: what the store's check-only analysis must give.
fn separate_local(checks: &Checks, path: &str, text: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let front = match solid_frontend::load(&allocator, path, text, &LoadOptions::default()) {
        Ok(front) => front,
        Err(error) => return vec![error],
    };
    let FrontEnd {
        language,
        module,
        origin,
        css,
    } = front;
    let transform = checks.transform(path);
    let mut session = Session::new(&allocator, module, path, transform.analysis());
    let diagnostics = match solid_compile::analyze_in(
        &mut session,
        &AnalyzeOptions::new(&transform).with_refresh(true),
    ) {
        Ok(_) => {
            session.run_checks(&checks.rules);
            session.diagnostics().iter().cloned().collect()
        }
        Err(error) => vec![error],
    };
    let front = FrontEnd {
        language,
        module: session.into_parts().module,
        origin,
        css,
    };
    front.admit(diagnostics)
}

fn tsrx_transform<'o>(checks: &'o Checks, path: &'o str) -> TransformOptions<'o> {
    let mut transform = checks.transform(path);
    transform.tsrx = true;
    transform
}

/// The options a `.tsrx` file is compiled with (the analysis's, without the refresh pass, which
/// does not read TSRX).
fn tsrx_compile<'o>(checks: &'o Checks, path: &'o str) -> TransformOptions<'o> {
    TransformOptions {
        passes: Default::default(),
        ..tsrx_transform(checks, path)
    }
}

#[test]
fn the_store_equals_the_separate_entry_points_on_every_tsrx_input() {
    let inputs = tsrx_inputs();
    let checks = Checks::default();
    let p = load_all(&inputs);
    let mut lowered = 0;
    for (path, text) in &inputs {
        let file = id(&p, path);
        let local: Vec<Diagnostic> = p
            .local_diagnostics(file)
            .iter()
            .filter(|diagnostic| diagnostic.code != "solid/no-accessor-as-prop")
            .cloned()
            .collect();
        // Less what the file leaves to the project host's props questions (PR2 X1), settled
        // with the cross-module results: reported there, not lost.
        let deferred = p.props_deferred(file);
        let reported = p.diagnostics(file);
        for diagnostic in &deferred {
            assert!(
                reported.contains(&diagnostic),
                "{path}: {diagnostic:?} lost"
            );
        }
        let mut expected = separate_local(&checks, path, text);
        expected.retain(|diagnostic| !deferred.contains(diagnostic));
        assert_eq!(local, expected, "{path}");

        let transform = tsrx_transform(&checks, path);
        let expected =
            solid_compile::analyze(text, &AnalyzeOptions::new(&transform).with_refresh(true));
        assert_eq!(
            format!("{:?}", p.analysis(file).map(|a| &**a)),
            format!("{:?}", expected.as_ref().ok()),
            "{path}"
        );

        let allocator = Allocator::default();
        match solid_frontend::load(&allocator, path, text, &LoadOptions::default()) {
            Ok(front) => {
                let summary = summarize_parsed(
                    &front.module.program,
                    text,
                    path,
                    expected.as_ref().ok(),
                    None,
                );
                assert_eq!(p.summary(file), Some(&summary), "{path}");
                lowered += 1;
            }
            Err(_) => assert!(p.summary_error(file).is_some(), "{path}"),
        }
    }
    eprintln!("{} .tsrx inputs compared, {lowered} lower", inputs.len());
}

#[test]
fn no_tsrx_diagnostic_lands_on_generated_code_or_repeats() {
    let inputs = tsrx_inputs();
    let p = load_all(&inputs);
    let mut checked_diagnostics = 0;
    for (path, text) in &inputs {
        let file = id(&p, path);
        let allocator = Allocator::default();
        let Ok(front) = solid_frontend::load(&allocator, path, text, &LoadOptions::default())
        else {
            continue;
        };
        let diagnostics = p.diagnostics(file);
        let mut seen = std::collections::HashSet::new();
        for diagnostic in &diagnostics {
            assert!(
                seen.insert((
                    diagnostic.code,
                    diagnostic.span.start,
                    diagnostic.span.end,
                    &diagnostic.message
                )),
                "{path}: repeated {diagnostic:?}"
            );
            if diagnostic.severity == Severity::Error {
                continue;
            }
            assert!(
                !front.origin.is_generated_span(diagnostic.span),
                "{path}: {diagnostic:?} on generated code"
            );
            assert!(
                !p.is_generated_span(file, diagnostic.span),
                "{path}: the store's view of the origin"
            );
            assert!(
                diagnostic.span.end as usize <= text.len()
                    && text.is_char_boundary(diagnostic.span.start as usize)
                    && text.is_char_boundary(diagnostic.span.end as usize),
                "{path}: {diagnostic:?}"
            );
            checked_diagnostics += 1;
        }
    }
    eprintln!("{checked_diagnostics} warnings on authored .tsrx code");
}

#[test]
fn every_fix_on_tsrx_compiles_as_tsrx_and_removes_its_diagnostic() {
    let inputs = tsrx_inputs();
    let checks = Checks::default();
    let p = load_all(&inputs);
    let mut fixes = 0;
    for (path, text) in &inputs {
        let file = id(&p, path);
        for diagnostic in p.local_diagnostics(file) {
            for suggestion in &diagnostic.suggestions {
                let fixed = suggestion.apply(text);
                // It compiles as TSRX (a probe that does not compile keeps its own error).
                let transform = tsrx_compile(&checks, path);
                let before = solid_compile::transform(text, &transform).map(|_| ());
                let after = solid_compile::transform(&fixed, &transform).map(|_| ());
                assert_eq!(
                    after.map_err(|error| error.code),
                    before.map_err(|error| error.code),
                    "{path}: the fix `{}` of {diagnostic:?}\n{fixed}",
                    suggestion.message
                );
                let count = |project: &Project<RelativeResolver>| {
                    let file = id(project, path);
                    project
                        .local_diagnostics(file)
                        .iter()
                        .filter(|found| found.code == diagnostic.code)
                        .count()
                };
                let after = checked(&[(path.as_str(), fixed.as_str())]);
                assert!(
                    count(&after) < count(&p),
                    "{path}: the fix `{}` of {diagnostic:?} leaves it\n{fixed}",
                    suggestion.message
                );
                fixes += 1;
            }
        }
    }
    eprintln!("{fixes} fixes on .tsrx inputs compile and remove their diagnostic");
}

/// A store that checks fixes on request (`Project::set_fix_checks_on_request`, the language
/// server's) reports the same diagnostics as the default store and offers the same fixes
/// through `Project::fixes`, on every `.tsrx` input; nothing is loaded again until a fix is
/// asked for, and a verdict is kept for the text (asked again, nothing is loaded).
#[test]
fn fixes_checked_on_request_are_the_fixes_checked_on_load() {
    let mut inputs = tsrx_inputs();
    // A view whose fix is kept (#241 keeps few on the inputs: a generated `<Show>` is a name
    // the module does not bind).
    inputs.push(("/src/closed-view.tsrx".to_owned(), CLOSED_VIEW.to_owned()));
    let eager = load_all(&inputs);
    let mut lazy = Project::with_checks(RelativeResolver::default(), Checks::default());
    lazy.set_fix_checks_on_request(true);
    lazy.update_many(
        inputs
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    assert_eq!(
        lazy.fix_loads(),
        0,
        "no fix is checked before one is asked for"
    );
    let without_fixes = |diagnostics: Vec<&Diagnostic>| -> Vec<Diagnostic> {
        diagnostics
            .into_iter()
            .map(|diagnostic| Diagnostic {
                suggestions: Vec::new(),
                ..diagnostic.clone()
            })
            .collect()
    };
    let (mut offered, mut candidates) = (0, 0);
    for (path, _) in &inputs {
        let (e, l) = (id(&eager, path), id(&lazy, path));
        let (eager_diagnostics, lazy_diagnostics) = (eager.diagnostics(e), lazy.diagnostics(l));
        assert_eq!(
            without_fixes(eager_diagnostics.clone()),
            without_fixes(lazy_diagnostics.clone()),
            "{path}"
        );
        let eager_fixes = eager.fixes_of(e, &eager_diagnostics);
        let lazy_fixes = lazy.fixes_of(l, &lazy_diagnostics);
        for ((diagnostic, eager_fixes), lazy_fixes) in
            eager_diagnostics.iter().zip(&eager_fixes).zip(&lazy_fixes)
        {
            assert_eq!(eager_fixes, lazy_fixes, "{path}: {diagnostic:?}");
            // Checked on load, the stored fixes are the offered ones (a cross-module rule's
            // fix, `x()` for `x`, loads too on every input).
            assert_eq!(
                eager_fixes.iter().copied().cloned().collect::<Vec<_>>(),
                diagnostic.suggestions,
                "{path}"
            );
        }
        offered += lazy_fixes.iter().map(Vec::len).sum::<usize>();
        candidates += lazy_diagnostics
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .sum::<usize>();
    }
    let loads = lazy.fix_loads();
    // A floor that keeps this test exercising fixes: #117 (fixes #61) withholds the fixes that
    // would change behaviour (a destructured call in a handler, `<For>` in a component's
    // children), and #192/#195 `no-destructure`'s parameter fix wherever a render site is
    // unseen (these inputs' components are exported), and #241 `reactivity`'s wherever the
    // update reaches more than a native element (a component's prop or children, JSX a code
    // block holds, a module that is not closed): 1 here, the closed view's.
    assert!(offered >= 1, "{offered} fixes offered");
    assert!(
        loads as usize <= candidates,
        "{loads} loads for {candidates} fixes"
    );
    // Asked again for the same texts: the verdicts are kept.
    for (path, _) in &inputs {
        let file = id(&lazy, path);
        lazy.fixes_of(file, &lazy.diagnostics(file));
    }
    assert_eq!(lazy.fix_loads(), loads);
    eprintln!("{offered} of {candidates} fixes offered, {loads} loads");
}

/// A view whose `reactivity` fix is kept (#241): a closed module, a text child of a native
/// element in the JSX the component returns.
const CLOSED_VIEW: &str = "export function View(props) @{
  const title = props.title;
  <div>
    <h1>{title}</h1>
  </div>
}
";

/// A fix whose edited text does not load as TSRX is never offered, whichever diagnostic of the
/// file carries it, and an edit of the file checks the new text's fixes again.
#[test]
fn a_fix_that_does_not_load_as_tsrx_is_not_offered() {
    let source = CLOSED_VIEW;
    for on_request in [false, true] {
        let mut p = Project::with_checks(RelativeResolver::default(), Checks::default());
        p.set_fix_checks_on_request(on_request);
        p.update("/src/view.tsrx", source);
        let file = id(&p, "/src/view.tsrx");
        let diagnostics = p.diagnostics(file);
        let reactivity = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "solid/reactivity")
            .expect("`title` is stale");
        let fixes = p.fixes(file, reactivity);
        assert_eq!(fixes.len(), 1);
        // The rule's fix with an edit that breaks the file (the `}` closing the body removed).
        let at = source.rfind('}').unwrap() as u32;
        let mut broken = (*reactivity).clone();
        let mut edits = broken.suggestions[0].edits.clone();
        edits.push(solid_kernel::Edit::new(
            solid_kernel::Span::new(at, at + 1),
            "",
        ));
        broken.suggestions = vec![
            solid_kernel::Suggestion::new("broken", edits),
            fixes[0].clone(),
        ];
        assert_eq!(p.fixes(file, &broken), vec![fixes[0]]);
        // The same broken edits are not TSRX after an edit either: checked on the new text.
        let edited = format!("// edited\n{source}");
        p.update("/src/view.tsrx", &edited);
        let loads = p.fix_loads();
        let file = id(&p, "/src/view.tsrx");
        let shifted = |suggestion: &solid_kernel::Suggestion| {
            solid_kernel::Suggestion::new(
                suggestion.message.clone(),
                suggestion
                    .edits
                    .iter()
                    .map(|edit| {
                        solid_kernel::Edit::new(
                            solid_kernel::Span::new(edit.span.start + 10, edit.span.end + 10),
                            edit.replacement.clone(),
                        )
                    })
                    .collect(),
            )
        };
        broken.suggestions = broken.suggestions.iter().map(shifted).collect();
        broken.span = solid_kernel::Span::new(broken.span.start + 10, broken.span.end + 10);
        let offered = p.fixes(file, &broken);
        assert_eq!(offered, vec![&broken.suggestions[1]]);
        assert!(
            p.fix_loads() > loads,
            "the edited text's fixes are checked again"
        );
    }
}

/// Prints what the store reports on every `.tsrx` input (`cargo test -p solid_project --features
/// tsrx --test tsrx -- --ignored --nocapture print`): the hand review of D11 part 2.
#[test]
#[ignore]
fn print_tsrx_diagnostics() {
    let inputs = tsrx_inputs();
    let p = load_all(&inputs);
    for (path, text) in &inputs {
        let file = id(&p, path);
        for diagnostic in p.diagnostics(file) {
            let (line, column) = solid_kernel::location::line_column(text, diagnostic.span.start);
            let covered = &text[diagnostic.span.start as usize..diagnostic.span.end as usize];
            println!(
                "{path}:{}:{}  {:?} {}  `{}`  {}  fixes: {:?}",
                line + 1,
                column + 1,
                diagnostic.severity,
                diagnostic.code,
                covered.lines().next().unwrap_or(""),
                diagnostic.message,
                diagnostic
                    .suggestions
                    .iter()
                    .map(|s| &s.message)
                    .collect::<Vec<_>>()
            );
        }
    }
}
