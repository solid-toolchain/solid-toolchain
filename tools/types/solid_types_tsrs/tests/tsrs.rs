//! The type layer with the real tsrs, in process: a project on disk with a minimal `solid-js`
//! type package, loaded into the store, its questions answered by `TsrsOracle`, then edited: a dependency's declarations changing asks the
//! importer again, a body edit does not (tsrs's declaration emit is the signature).

use std::path::{Path, PathBuf};

use solid_project::{Checks, Project, RelativeResolver, TypeOracle};
use solid_types::TsrsOracle;

/// A fresh directory under the target directory.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "solid-types-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The parts of Solid 2's types the questions read: `Accessor` and `SourceAccessor` declared in
/// `solid-js` (by the declaring file's path), the primitives returning them.
const SOLID: &str = "export type Accessor<T> = () => T;
export type Refreshable<T> = T & { refresh(): void };
export type SourceAccessor<T> = Refreshable<Accessor<T>>;
export type Setter<T> = (value: T) => T;
export declare function createSignal<T>(value: T): [SourceAccessor<T>, Setter<T>];
export declare function createMemo<T>(compute: () => T): SourceAccessor<T>;
";

const COUNTER: &str = "import { createSignal, type Accessor } from 'solid-js';
export function useCounter(): Accessor<number> {
  const [count] = createSignal(0);
  return count;
}
export type Item = { name: string };
export function useItems(): Item[] { return []; }
";

const VIEW: &str = "import { useCounter, useItems } from './counter';
class Bag { map<U>(f: (n: number) => U): U[] { return [1].map(f); } }
export function View(props: { bag: Bag; plain: () => number }) {
  const count = useCounter();
  const items = useItems();
  return <div data-title={count} data-id={props.plain} class=\"x\">
    {items.map((item) => <b>{item.name}{count()}</b>)}
    {props.bag.map((n) => <i>{n}{count()}</i>)}
  </div>;
}
";

fn fixture(name: &str) -> PathBuf {
    let root = scratch(name);
    write(
        &root,
        "tsconfig.json",
        r#"{ "compilerOptions": { "strict": true, "jsx": "preserve", "module": "esnext",
             "moduleResolution": "bundler", "target": "esnext", "noEmit": true },
            "include": ["src"] }"#,
    );
    write(
        &root,
        "node_modules/solid-js/package.json",
        r#"{ "name": "solid-js", "version": "2.0.0", "types": "./types/index.d.ts" }"#,
    );
    write(&root, "node_modules/solid-js/types/index.d.ts", SOLID);
    write(&root, "src/counter.ts", COUNTER);
    write(&root, "src/view.tsx", VIEW);
    root
}

fn load(root: &Path) -> Project<RelativeResolver> {
    let mut project = Project::with_checks(RelativeResolver::default(), Checks::default());
    let files: Vec<(String, String)> = ["src/counter.ts", "src/view.tsx"]
        .iter()
        .map(|path| {
            let path = root.join(path);
            (
                path.to_string_lossy().into_owned(),
                std::fs::read_to_string(&path).unwrap(),
            )
        })
        .collect();
    project.update_many_owned(files);
    project
}

fn pass(project: &mut Project<RelativeResolver>, oracle: &mut TsrsOracle) -> usize {
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    batch.questions()
}

fn shown(project: &Project<RelativeResolver>, root: &Path, path: &str) -> Vec<String> {
    let path = root.join(path).to_string_lossy().into_owned();
    let file = project.graph().file(&path).unwrap();
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .iter()
        .map(|diagnostic| {
            let fixes = if diagnostic.suggestions.is_empty() {
                ""
            } else {
                " (fix)"
            };
            format!(
                "{}: {}{fixes}",
                diagnostic.code,
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize]
            )
        })
        .collect()
}

#[test]
fn real_answers_refine_the_rules() {
    let root = fixture("answers");
    let mut project = load(&root);
    // Fast facts: `count` comes from a custom primitive; neither `.map`'s receiver is proven
    // an array (facts-gaps L2), so neither is reported.
    assert!(shown(&project, &root, "src/view.tsx").is_empty());
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    assert!(!oracle.stats.started);
    let asked = pass(&mut project, &mut oracle);
    assert!(oracle.stats.started);
    // `count` (set bare as `data-title`), the two `.map`s, and whether a project checks the
    // module (`prefer-for` asks it with each `.map`, #171: one question per file), and where
    // each name the receivers are read through is declared (`items`; `props` and `bag`, #171);
    // `useCounter` (shown whole through `count`) is a function declaration, which its summary
    // settles (D8 `plain`).
    assert_eq!(asked, 7);
    // `count` proven an accessor (set bare as `title`, with the fix); `props.plain` is a
    // `() => number` written out, not Solid's accessor; the `Bag`'s `.map` is not an array's.
    // `items` is proven an array by its type alone: reported, without the `<For>` fix (#171).
    assert_eq!(
        shown(&project, &root, "src/view.tsx"),
        [
            "solid/no-accessor-as-prop: count (fix)",
            "solid/prefer-for: items.map((item) => <b>{item.name}{count()}</b>)",
        ]
    );
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_dependency_edit_asks_again_only_when_its_declarations_change() {
    let root = fixture("edits");
    let mut project = load(&root);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    let typed = shown(&project, &root, "src/view.tsx");
    assert!(typed[0].starts_with("solid/no-accessor-as-prop: count"));
    let counter = root.join("src/counter.ts");
    let counter_path = counter.to_string_lossy().into_owned();

    // A body edit: the same declarations. The view waits for the counter's signature, which
    // tsrs's declaration emit finds unchanged: nothing is asked.
    let body = COUNTER.replace("createSignal(0)", "createSignal(1)");
    std::fs::write(&counter, &body).unwrap();
    project.update(&counter_path, &body);
    let asked_before = oracle.stats.questions;
    let batch = project.type_plan();
    assert_eq!(batch.requests.len(), 1);
    assert_eq!(
        batch.requests[0].because,
        std::slice::from_ref(&counter_path)
    );
    let reply = oracle.answer(&batch).unwrap();
    assert!(reply.signatures_changed.is_empty());
    project.apply_types(&batch, Ok(reply));
    assert_eq!(oracle.stats.questions, asked_before);
    assert_eq!(oracle.stats.skipped, 1);
    assert_eq!(shown(&project, &root, "src/view.tsx"), typed);

    // The counter now returns a plain function: its declarations change, the view asks
    // again, and `count` is no longer an accessor.
    let changed = COUNTER.replace(
        "export function useCounter(): Accessor<number> {\n  const [count] = createSignal(0);\n  return count;\n}",
        "export function useCounter(): () => number { return () => 1; }",
    );
    std::fs::write(&counter, &changed).unwrap();
    project.update(&counter_path, &changed);
    let batch = project.type_plan();
    let reply = oracle.answer(&batch).unwrap();
    assert!(reply.signatures_changed.contains(&counter_path));
    project.apply_types(&batch, Ok(reply));
    assert!(oracle.stats.questions > asked_before);
    assert_eq!(
        shown(&project, &root, "src/view.tsx"),
        ["solid/prefer-for: items.map((item) => <b>{item.name}{count()}</b>)"]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_unsaved_text_is_typed_from_its_overlay() {
    let root = fixture("overlay");
    let mut project = load(&root);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    // The editor's text (not on disk): `count` now comes from a plain function, whose source
    // text `data-title` would set (no fix: nothing to call).
    let view = root.join("src/view.tsx").to_string_lossy().into_owned();
    let text = VIEW.replace("const count = useCounter();", "const count = () => 1;");
    project.update(&view, &text);
    let mut batch = project.type_plan();
    batch.overlays.push((view.clone(), text.into()));
    let reply = oracle.answer(&batch);
    project.apply_types(&batch, reply);
    assert_eq!(
        shown(&project, &root, "src/view.tsx"),
        [
            "solid/no-accessor-as-prop: count",
            "solid/prefer-for: items.map((item) => <b>{item.name}{count()}</b>)",
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The snapshot opened ahead with the editor's documents (`TsrsOracle::open`, before their
/// questions are planned) answers as a cold first batch does, and the batches after it still
/// see a dependency's edit.
#[test]
fn a_snapshot_opened_ahead_answers_as_a_cold_batch() {
    let root = fixture("opened");
    let view = root.join("src/view.tsx").to_string_lossy().into_owned();
    let mut cold = load(&root);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut cold, &mut oracle);
    let expected = shown(&cold, &root, "src/view.tsx");
    assert!(expected[0].starts_with("solid/no-accessor-as-prop: count"));

    let mut project = load(&root);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    oracle
        .open(&[(view.clone(), VIEW.into())])
        .expect("the snapshot opens");
    assert!(oracle.stats.started);
    let mut batch = project.type_plan();
    batch.overlays.push((view.clone(), VIEW.into()));
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    assert_eq!(shown(&project, &root, "src/view.tsx"), expected);

    // The counter returns a plain function now: its change reaches the opened snapshot.
    let counter = root.join("src/counter.ts");
    let changed = COUNTER.replace(
        "export function useCounter(): Accessor<number> {\n  const [count] = createSignal(0);\n  return count;\n}",
        "export function useCounter(): () => number { return () => 1; }",
    );
    std::fs::write(&counter, &changed).unwrap();
    project.update(&counter.to_string_lossy(), &changed);
    let mut batch = project.type_plan();
    batch.overlays.push((view, VIEW.into()));
    let reply = oracle.answer(&batch);
    project.apply_types(&batch, reply);
    assert_eq!(
        shown(&project, &root, "src/view.tsx"),
        ["solid/prefer-for: items.map((item) => <b>{item.name}{count()}</b>)"]
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// `Ask::AcceptsFunction` with the real checker, under JSX types that declare some hyphenated
/// attributes: `solid/no-accessor-as-prop` is reported only where TypeScript accepts the
/// accessor (an undeclared name, one typed `any`, one whose type holds a function), never
/// where TypeScript's own check rejects it.
#[test]
fn a_hyphenated_attribute_is_reported_only_where_typescript_accepts_it() {
    let root = fixture("attributes");
    write(
        &root,
        "src/jsx.d.ts",
        "declare namespace JSX {
  type Element = any;
  interface IntrinsicElements {
    svg: {
      'stroke-width'?: string | number;
      'x-any'?: any;
      'x-callback'?: string | ((el: unknown) => void);
      [key: `data-${string}`]: string | number | undefined;
    };
  }
}
",
    );
    let view = "import { createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
setCount(1);
export const V = () => <svg stroke-width={count} x-any={count} x-callback={count} my-attr={count} />;
";
    write(&root, "src/attributes.tsx", view);
    let mut project = load(&root);
    let path = root.join("src/attributes.tsx");
    project.update(&path.to_string_lossy(), view);
    // Without answers the gate holds: nothing.
    assert!(shown(&project, &root, "src/attributes.tsx").is_empty());
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    let text = view;
    let file = project.graph().file(&path.to_string_lossy()).unwrap();
    let attributes: Vec<&str> = project
        .diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == "solid/no-accessor-as-prop")
        .map(|diagnostic| {
            let before = &text[..diagnostic.span.start as usize];
            let start = before.rfind(' ').unwrap() + 1;
            &text[start..diagnostic.span.start as usize - 2]
        })
        .collect();
    assert_eq!(attributes, ["x-any", "x-callback", "my-attr"]);
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}

// rule: event-handlers
/// `Ask::Any` with the real checker: `solid/event-handlers` looks at an element's attributes in
/// a checked file only when its spread is `any` (TypeScript then checks none of them); a typed
/// spread leaves them to TypeScript.
#[test]
fn an_any_spread_opens_the_element_to_event_handlers() {
    let root = fixture("any-spread");
    write(
        &root,
        "src/jsx.d.ts",
        "declare namespace JSX {
  type Element = any;
  interface IntrinsicElements {
    div: { title?: string; onClick?: (e: unknown) => void };
  }
}
",
    );
    let view = "declare const loose: any;
declare const typed: { title?: string };
export const A = () => <div {...loose} onclick={() => {}} />;
export const B = () => <div {...typed} onclick={() => {}} />;
";
    write(&root, "src/spread.tsx", view);
    let mut project = load(&root);
    let path = root.join("src/spread.tsx");
    project.update(&path.to_string_lossy(), view);
    // Without answers the gate holds: nothing.
    assert!(shown(&project, &root, "src/spread.tsx").is_empty());
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    let file = project.graph().file(&path.to_string_lossy()).unwrap();
    let lines: Vec<usize> = project
        .diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == "solid/event-handlers")
        .map(|diagnostic| view[..diagnostic.span.start as usize].lines().count())
        .collect();
    assert_eq!(lines, [3]);
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}

/// [`VIEW`] in TSRX: the same component, the same questions.
const VIEW_TSRX: &str = "import { useCounter, useItems } from './counter';
class Bag { map<U>(f: (n: number) => U): U[] { return [1].map(f); } }
export function View(props: { bag: Bag; plain: () => number }) @{
  const count = useCounter();
  const items = useItems();
  <div data-title={count} data-id={props.plain} class=\"x\">
    {items.map((item) => <b>{item.name}{count()}</b>)}
    {props.bag.map((n) => <i>{n}{count()}</i>)}
  </div>
}
";

/// The fixture with `src/view.tsrx` beside `src/view.tsx`, and the `tsconfig` that type-checks
/// `.tsrx` with tsrs (`contentMappers`, the mapper package's README), with the package's
/// manifest under `node_modules` (its binary is never started: the backend serves the mapper in
/// process).
fn tsrx_fixture(name: &str, mapped: bool) -> PathBuf {
    let root = fixture(name);
    let mappers = if mapped {
        r#", "contentMappers": [
            { "package": "@yumemi-thomas/solid-toolchain-tsrx-mapper", "extensions": [".tsrx"] }
          ]"#
    } else {
        ""
    };
    write(
        &root,
        "tsconfig.json",
        &format!(
            r#"{{ "compilerOptions": {{ "strict": true, "jsx": "preserve", "module": "esnext",
             "moduleResolution": "bundler", "target": "esnext", "noEmit": true }}{mappers},
            "include": ["src"] }}"#
        ),
    );
    write(
        &root,
        "node_modules/@yumemi-thomas/solid-toolchain-tsrx-mapper/package.json",
        r#"{ "name": "@yumemi-thomas/solid-toolchain-tsrx-mapper", "version": "0.0.5",
             "typescript": { "contentMapper": { "exec": ["./bin/solid-tsrx-mapper"] } } }"#,
    );
    write(&root, "src/view.tsrx", VIEW_TSRX);
    root
}

fn load_tsrx(root: &Path) -> Project<RelativeResolver> {
    let mut project = load(root);
    let path = root.join("src/view.tsrx");
    project.update(&path.to_string_lossy(), VIEW_TSRX);
    project
}

/// A `.tsrx` file's questions go through the content mapper served in process: a custom
/// primitive's accessor and a custom collection's `.map` get the type-refined results the
/// equivalent `.tsx` gets.
#[test]
fn a_tsrx_file_is_typed_through_its_content_mapper() {
    let root = tsrx_fixture("tsrx", true);
    let mut project = load_tsrx(&root);
    // Fast facts, as for the `.tsx`.
    assert_eq!(
        shown(&project, &root, "src/view.tsrx"),
        shown(&project, &root, "src/view.tsx")
    );
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let asked = pass(&mut project, &mut oracle);
    // Seven per file, as in `real_answers_refine_the_rules`.
    assert_eq!(asked, 14);
    let expected = [
        "solid/no-accessor-as-prop: count (fix)",
        "solid/prefer-for: items.map((item) => <b>{item.name}{count()}</b>)",
    ];
    assert_eq!(shown(&project, &root, "src/view.tsx"), expected);
    assert_eq!(shown(&project, &root, "src/view.tsrx"), expected);
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);

    // An edit through the overlay: `count` from a plain function, in both.
    for path in ["src/view.tsx", "src/view.tsrx"] {
        let source = if path.ends_with(".tsrx") {
            VIEW_TSRX
        } else {
            VIEW
        };
        let file = root.join(path).to_string_lossy().into_owned();
        let text = source.replace("const count = useCounter();", "const count = () => 1;");
        project.update(&file, &text);
        let mut batch = project.type_plan();
        batch.overlays.push((file, text.into()));
        let reply = oracle.answer(&batch);
        project.apply_types(&batch, reply);
        assert_eq!(
            shown(&project, &root, path),
            [
                "solid/no-accessor-as-prop: count",
                "solid/prefer-for: items.map((item) => <b>{item.name}{count()}</b>)",
            ],
            "{path}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Without a `tsconfig` that maps `.tsrx`, no program holds the file: its questions answer
/// unknown, the fast-facts results stand, and the `.tsx` is typed as before.
#[test]
fn a_tsrx_file_no_program_maps_keeps_the_fast_facts() {
    let root = tsrx_fixture("tsrx-unmapped", false);
    let mut project = load_tsrx(&root);
    let facts = shown(&project, &root, "src/view.tsrx");
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    assert_eq!(shown(&project, &root, "src/view.tsrx"), facts);
    assert_eq!(
        shown(&project, &root, "src/view.tsx"),
        [
            "solid/no-accessor-as-prop: count (fix)",
            "solid/prefer-for: items.map((item) => <b>{item.name}{count()}</b>)",
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The checks of a project that says its server-function pass runs (`serverDirective`): without
/// it nothing is known and the server rules are silent (#88).
fn serving() -> Checks {
    Checks {
        render: solid_semantic::host::RenderConfig {
            server_directive: solid_semantic::host::Known::Known(Some("use server".to_owned())),
            ..Checks::default().render
        },
        ..Checks::default()
    }
}

/// `solid/no-invalid-server-capture` and TypeScript's TS2683 (`this` implicitly `any` under
/// `strict`): an enclosing function's untyped `this` is TypeScript's to report, so the rule is
/// silent there (`Ask::Rejected` with TS2683 answers yes); a typed receiver and an unchecked JavaScript
/// file keep the report.
#[test]
fn an_untyped_this_typescript_rejects_is_not_reported_again() {
    let root = scratch("this");
    write(
        &root,
        "tsconfig.json",
        r#"{ "compilerOptions": { "strict": true, "allowJs": true, "module": "esnext",
             "moduleResolution": "bundler", "target": "esnext", "noEmit": true },
            "include": ["src"] }"#,
    );
    let server = "export function untyped() {
  return async () => { \"use server\"; return this; };
}
export function typed(this: { key: string }) {
  return async () => { \"use server\"; return this.key; };
}
";
    let script = "export function plain() {
  return async () => { \"use server\"; return this; };
}
";
    write(&root, "src/server.ts", server);
    write(&root, "src/plain.js", script);
    let mut project = Project::with_checks(RelativeResolver::default(), serving());
    project.update_many_owned(
        [("src/server.ts", server), ("src/plain.js", script)]
            .iter()
            .map(|(path, text)| {
                (
                    root.join(path).to_string_lossy().into_owned(),
                    (*text).to_owned(),
                )
            }),
    );
    let rule = "solid/no-invalid-server-capture: this";
    // Fast facts: every capture.
    assert_eq!(shown(&project, &root, "src/server.ts"), [rule, rule]);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    assert_eq!(shown(&project, &root, "src/server.ts"), [rule]);
    let file = project
        .graph()
        .file(&root.join("src/server.ts").to_string_lossy())
        .unwrap();
    let typed = server.find("this.key").unwrap() as u32;
    assert_eq!(project.diagnostics(file)[0].span.start, typed);
    assert_eq!(shown(&project, &root, "src/plain.js"), [rule]);
    // Without a workspace (no universe) no program set is known whole: the kept reports are
    // unknown, not no (rev-pr42 B1), which the non-gate form reports alike.
    assert_eq!(
        (oracle.stats.yes, oracle.stats.no, oracle.stats.unknown),
        (1, 0, 2),
        "{:?}",
        oracle.stats
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// `solid/no-invalid-server-capture` and TypeScript's TS2304 (Cannot find name 'arguments'):
/// `arguments` read by an arrow outside every function is TypeScript's to report in a checked
/// file (`Ask::Rejected` with TS2304 answers yes), a `// @ts-check` script included; an unchecked
/// script keeps the report.
#[test]
fn module_level_arguments_typescript_rejects_is_not_reported_again() {
    let root = scratch("arguments");
    write(
        &root,
        "tsconfig.json",
        r#"{ "compilerOptions": { "strict": true, "allowJs": true, "module": "esnext",
             "moduleResolution": "bundler", "target": "esnext", "noEmit": true },
            "include": ["src"] }"#,
    );
    let module = "export const f = async () => { \"use server\"; return arguments[0]; };\n";
    let checked = format!("// @ts-check\n{module}");
    write(&root, "src/module.ts", module);
    write(&root, "src/checked.js", &checked);
    write(&root, "src/plain.js", module);
    let mut project = Project::with_checks(RelativeResolver::default(), serving());
    project.update_many_owned(
        [
            ("src/module.ts", module),
            ("src/checked.js", checked.as_str()),
            ("src/plain.js", module),
        ]
        .iter()
        .map(|(path, text)| {
            (
                root.join(path).to_string_lossy().into_owned(),
                (*text).to_owned(),
            )
        }),
    );
    let rule = "solid/no-invalid-server-capture: arguments";
    // Fast facts: every one.
    for file in ["src/module.ts", "src/checked.js", "src/plain.js"] {
        assert_eq!(shown(&project, &root, file), [rule], "{file}");
    }
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    pass(&mut project, &mut oracle);
    assert!(shown(&project, &root, "src/module.ts").is_empty());
    assert!(shown(&project, &root, "src/checked.js").is_empty());
    assert_eq!(shown(&project, &root, "src/plain.js"), [rule]);
    // No universe: the kept report is unknown, not no (rev-pr42 B1).
    assert_eq!(
        (oracle.stats.yes, oracle.stats.no, oracle.stats.unknown),
        (2, 0, 1),
        "{:?}",
        oracle.stats
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// An enclosing function's untyped `this` captured by a server function: TypeScript's TS2683
/// under `noImplicitThis` (the `strict` family), so the rule reports it only where the merged
/// options leave `noImplicitThis` off.
const CAPTURE: &str = "export function g() {
  return async () => { \"use server\"; return this; };
}
";

/// A project whose `tsconfig.json` (`child`'s options) extends `base.json` (`base`'s), holding
/// [`CAPTURE`], loaded into a store.
fn extended(name: &str, base: &str, child: &str) -> (PathBuf, Project<RelativeResolver>) {
    let root = scratch(name);
    let options =
        r#""module": "esnext", "moduleResolution": "bundler", "target": "esnext", "noEmit": true"#;
    write(
        &root,
        "base.json",
        &format!(r#"{{ "compilerOptions": {{ {base}{options} }} }}"#),
    );
    write(
        &root,
        "tsconfig.json",
        &format!(
            r#"{{ "extends": "./base.json", "compilerOptions": {{ {child} }}, "include": ["src"] }}"#
        ),
    );
    write(&root, "src/a.ts", CAPTURE);
    let mut project = Project::with_checks(RelativeResolver::default(), serving());
    project.update_many_owned([(
        root.join("src/a.ts").to_string_lossy().into_owned(),
        CAPTURE.to_owned(),
    )]);
    (root, project)
}

/// The options a program reads are TypeScript's merge of the `extends` chain (issue #56): a
/// child's explicit option overrides its base's, and an explicit flag of the `strict` family
/// overrides `strict`, from either file. Each case is TypeScript 7.0.2's verdict (`tsc -p .`:
/// TS2683 at the `this` or none; the merged options `tsc --showConfig` prints in the comment).
#[test]
fn extended_options_merge_as_typescript_merges_them() {
    let rule = "solid/no-invalid-server-capture: this";
    for (name, base, child, reported) in [
        // { strict: false }
        ("ext-a", r#""strict": true, "#, r#""strict": false"#, true),
        // { strict: true }
        ("ext-b", r#""strict": false, "#, r#""strict": true"#, false),
        // { strict: false, strictNullChecks: true }
        (
            "ext-c",
            r#""strictNullChecks": true, "#,
            r#""strict": false"#,
            true,
        ),
        // { strict: true, noImplicitThis: false }
        (
            "ext-d",
            r#""strict": true, "noImplicitThis": false, "#,
            "",
            true,
        ),
        // { strict: false, noImplicitThis: true }
        (
            "ext-e",
            r#""noImplicitThis": true, "#,
            r#""strict": false"#,
            false,
        ),
        // { strict: false, noImplicitThis: true }
        (
            "ext-f",
            r#""strict": true, "#,
            r#""strict": false, "noImplicitThis": true"#,
            false,
        ),
    ] {
        let (root, mut project) = extended(name, base, child);
        let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
        pass(&mut project, &mut oracle);
        let expected: &[&str] = if reported { &[rule] } else { &[] };
        assert_eq!(shown(&project, &root, "src/a.ts"), expected, "{name}");
        // TypeScript's TS2683: yes. Accepted: without a workspace (no universe) no program set
        // is known whole, so unknown rather than no (rev-pr42 B1), which the rule reports alike.
        let expected = if reported { (0, 0, 1) } else { (1, 0, 0) };
        assert_eq!(
            (oracle.stats.yes, oracle.stats.no, oracle.stats.unknown),
            expected,
            "{name}: {:?}",
            oracle.stats
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A live session follows an edit to the extended base (issue #56): told the file changed
/// (`Project::types_changed`, as the language server and `--watch` do for a config), and the
/// environment's hash moved, the next pass answers from the merged options as they now are.
#[test]
fn an_edit_to_an_extended_base_is_read_again() {
    let rule = "solid/no-invalid-server-capture: this";
    let (root, mut project) = extended("ext-live", r#""strict": true, "#, "");
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    project.set_type_env(1);
    pass(&mut project, &mut oracle);
    assert!(shown(&project, &root, "src/a.ts").is_empty());
    let base = root.join("base.json");
    let text = std::fs::read_to_string(&base).unwrap();
    std::fs::write(
        &base,
        text.replace(r#""strict": true"#, r#""strict": false"#),
    )
    .unwrap();
    project.types_changed(&base.to_string_lossy());
    project.set_type_env(2);
    pass(&mut project, &mut oracle);
    assert_eq!(shown(&project, &root, "src/a.ts"), [rule]);
    // An editor's open document (an overlay, as the language server sends it): the same.
    std::fs::write(&base, text.as_bytes()).unwrap();
    project.types_changed(&base.to_string_lossy());
    project.set_type_env(3);
    let a = root.join("src/a.ts").to_string_lossy().into_owned();
    let mut batch = project.type_plan();
    batch.overlays.push((a.clone(), CAPTURE.into()));
    let reply = oracle.answer(&batch);
    project.apply_types(&batch, reply);
    assert!(shown(&project, &root, "src/a.ts").is_empty());
    std::fs::write(
        &base,
        text.replace(r#""strict": true"#, r#""strict": false"#),
    )
    .unwrap();
    project.types_changed(&base.to_string_lossy());
    project.set_type_env(4);
    let mut batch = project.type_plan();
    batch.overlays.push((a, CAPTURE.into()));
    let reply = oracle.answer(&batch);
    project.apply_types(&batch, reply);
    assert_eq!(shown(&project, &root, "src/a.ts"), [rule]);
    let _ = std::fs::remove_dir_all(&root);
}
