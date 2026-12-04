//! The type layer's side of the store (ARCHITECTURE.md D12) with a fake oracle: no type checker
//! runs here. Which files ask, what they ask, what an edit makes stale (a dependency's
//! declaration signature decides whether its importers ask again), the disk cache of answers,
//! and the fallback when the oracle fails.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use solid_check::types::{Answer, Ask};
use solid_project::cache::MemoryStore;
use solid_project::{Checks, Project, RelativeResolver, TypeBatch, TypeOracle, TypeReply};

/// Answers by the token's text: the names in `accessors` are accessors, the rest are not;
/// every `.map` is an array's. Records what it was asked. The files in `signatures` report a
/// changed declaration signature.
#[derive(Default)]
struct Fake {
    accessors: BTreeSet<String>,
    signatures: BTreeSet<String>,
    asked: Rc<RefCell<Vec<(String, String)>>>,
    batches: Rc<RefCell<usize>>,
    fail: bool,
}

impl TypeOracle for Fake {
    fn identity(&self) -> String {
        "fake".to_owned()
    }

    fn answer(&mut self, batch: &TypeBatch) -> Result<TypeReply, String> {
        *self.batches.borrow_mut() += 1;
        if self.fail {
            return Err("the fake fails".to_owned());
        }
        let changed: std::collections::HashSet<String> = batch
            .signatures
            .iter()
            .filter(|path| self.signatures.contains(*path))
            .cloned()
            .collect();
        let mut reply = TypeReply {
            signatures_changed: changed.iter().cloned().collect(),
            answers: Vec::new(),
            ..TypeReply::default()
        };
        for request in &batch.requests {
            if !request.because.is_empty()
                && !request.because.iter().any(|path| changed.contains(path))
            {
                reply.answers.push(None);
                continue;
            }
            let answers = request
                .questions
                .iter()
                .map(|question| {
                    let token =
                        &request.text[question.span.start as usize..question.span.end as usize];
                    self.asked
                        .borrow_mut()
                        .push((request.path.clone(), token.to_owned()));
                    match question.ask {
                        Ask::ArrayMap => Answer::Yes,
                        _ if self.accessors.contains(token) => Answer::Yes,
                        _ => Answer::No,
                    }
                })
                .collect();
            reply.answers.push(Some(answers));
        }
        Ok(reply)
    }
}

fn project(files: &[(&str, &str)]) -> Project<RelativeResolver> {
    let mut project = Project::with_checks(RelativeResolver::default(), Checks::default());
    project.update_many(files.iter().copied());
    project
}

/// One type pass, as the hosts run it.
fn pass(project: &mut Project<RelativeResolver>, oracle: &mut Fake) -> TypeBatch {
    let batch = project.type_plan();
    let reply = if batch.requests.is_empty() {
        Ok(TypeReply::default())
    } else {
        oracle.answer(&batch)
    };
    project.apply_types(&batch, reply);
    batch
}

/// The diagnostics of `path` as `rule: covered text`.
fn shown(project: &Project<RelativeResolver>, path: &str) -> Vec<String> {
    let file = project.graph().file(path).unwrap();
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .iter()
        .map(|diagnostic| {
            format!(
                "{}: {}",
                diagnostic.code,
                &text[diagnostic.span.start as usize..diagnostic.span.end as usize]
            )
        })
        .collect()
}

const COUNTER: &str = "import { createSignal, type Accessor } from 'solid-js';
export function useCounter(): Accessor<number> { const [c] = createSignal(0); return c; }
";

const VIEW: &str = "import { useCounter } from './counter';
export function View() {
  const count = useCounter();
  const value = count();
  return <div data-title={count}>{value}</div>;
}
";

fn fake(accessors: &[&str]) -> Fake {
    Fake {
        accessors: accessors.iter().map(|name| (*name).to_owned()).collect(),
        ..Fake::default()
    }
}

#[test]
fn questions_are_answered_and_refine_the_results() {
    let mut p = project(&[("/p/counter.ts", COUNTER), ("/p/view.tsx", VIEW)]);
    // Fast facts: `count` is a custom primitive's result, which the facts cannot decide.
    assert!(shown(&p, "/p/view.tsx").is_empty());
    assert!(p.wants_types());
    let mut oracle = fake(&["count"]);
    let batch = pass(&mut p, &mut oracle);
    // One file asks (the counter has nothing to ask), at the identifiers' tokens: whether
    // `count` (read once into `value`, set bare as `title`) is an accessor. `useCounter` (its
    // zero-argument call is shown whole through `count`) is not asked about: the counter's
    // summary says it is a function declaration (D8's `plain`), never an accessor.
    assert_eq!(batch.requests.len(), 1);
    assert_eq!(batch.requests[0].path, "/p/view.tsx");
    assert_eq!(
        oracle
            .asked
            .borrow()
            .iter()
            .map(|(_, token)| token.as_str())
            .collect::<Vec<_>>(),
        ["count", "count"]
    );
    assert_eq!(
        shown(&p, "/p/view.tsx"),
        [
            "solid/no-accessor-as-prop: count",
            "solid/reactivity: value"
        ]
    );
    // The uncalled accessor gets the `count()` fix.
    let file = p.graph().file("/p/view.tsx").unwrap();
    let fixed = p.diagnostics(file)[0].suggestions[0].apply(VIEW);
    assert!(fixed.contains("data-title={count()}"), "{fixed}");
    assert!(!p.wants_types());
    // Nothing more to ask.
    assert!(pass(&mut p, &mut oracle).requests.is_empty());
}

#[test]
fn a_run_that_asks_nothing_never_calls_the_oracle() {
    let mut p = project(&[(
        "/p/a.tsx",
        "import { createSignal } from 'solid-js';
export function A() { const [n] = createSignal(0); return <p class=\"x\">{n()}</p>; }",
    )]);
    assert!(!p.wants_types());
    let mut oracle = fake(&[]);
    let batch = pass(&mut p, &mut oracle);
    assert!(batch.requests.is_empty());
    assert_eq!(*oracle.batches.borrow(), 0);
}

#[test]
fn an_edit_of_an_imports_type_refreshes_the_dependents() {
    let mut p = project(&[("/p/counter.ts", COUNTER), ("/p/view.tsx", VIEW)]);
    let mut oracle = fake(&["count"]);
    pass(&mut p, &mut oracle);
    assert_eq!(shown(&p, "/p/view.tsx").len(), 2);
    // The counter now returns a number: its declarations change, the view asks again.
    p.update(
        "/p/counter.ts",
        "export function useCounter(): number { return 1; }\n",
    );
    oracle.asked.borrow_mut().clear();
    oracle.accessors.clear();
    oracle.signatures.insert("/p/counter.ts".to_owned());
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(batch.signatures, ["/p/counter.ts"]);
    assert_eq!(oracle.asked.borrow().len(), 2);
    assert!(shown(&p, "/p/view.tsx").is_empty());
}

#[test]
fn a_body_edit_asks_no_new_questions() {
    let mut p = project(&[("/p/counter.ts", COUNTER), ("/p/view.tsx", VIEW)]);
    let mut oracle = fake(&["count"]);
    pass(&mut p, &mut oracle);
    let before = shown(&p, "/p/view.tsx");
    oracle.asked.borrow_mut().clear();
    // A body edit: the declarations (the oracle's signature) are the same.
    p.update(
        "/p/counter.ts",
        "import { createSignal, type Accessor } from 'solid-js';
export function useCounter(): Accessor<number> { const [c] = createSignal(1); return c; }
",
    );
    let batch = pass(&mut p, &mut oracle);
    // The view waited for the counter's signature, which did not change: nothing asked.
    assert_eq!(batch.requests.len(), 1);
    assert_eq!(batch.requests[0].because, ["/p/counter.ts"]);
    assert!(oracle.asked.borrow().is_empty());
    assert_eq!(shown(&p, "/p/view.tsx"), before);
    assert!(!p.wants_types());
    // A body edit of the view itself asks its own questions again (its spans moved), and
    // nothing of the counter's.
    p.update("/p/view.tsx", &VIEW.replace("View()", "View( )"));
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(batch.requests.len(), 1);
    assert!(batch.requests[0].because.is_empty());
    assert_eq!(oracle.asked.borrow().len(), 2);
}

#[test]
fn a_transitive_dependency_reaches_the_importer() {
    let mut p = project(&[
        ("/p/counter.ts", COUNTER),
        ("/p/index.ts", "export * from './counter';\n"),
        ("/p/view.tsx", &VIEW.replace("./counter", "./index")),
    ]);
    let mut oracle = fake(&["count"]);
    pass(&mut p, &mut oracle);
    p.update(
        "/p/counter.ts",
        "export function useCounter() { return 1; }\n",
    );
    oracle.signatures.insert("/p/counter.ts".to_owned());
    oracle.accessors.clear();
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(batch.requests.len(), 1);
    assert_eq!(batch.requests[0].path, "/p/view.tsx");
    assert!(shown(&p, "/p/view.tsx").is_empty());
}

#[test]
fn the_oracle_failing_gives_the_fast_results() {
    let mut p = project(&[
        ("/p/counter.ts", COUNTER),
        ("/p/view.tsx", VIEW),
        (
            "/p/list.tsx",
            "export function L(props) { return <ul>{props.items.map((i) => <li>{i}</li>)}</ul>; }",
        ),
    ]);
    let fast_view = shown(&p, "/p/view.tsx");
    let fast_list = shown(&p, "/p/list.tsx");
    // `props.items` is not proven an array: `solid/prefer-for` waits for the type layer.
    assert!(fast_list.is_empty(), "{fast_list:?}");
    let mut oracle = Fake {
        fail: true,
        ..fake(&["count"])
    };
    pass(&mut p, &mut oracle);
    assert_eq!(shown(&p, "/p/view.tsx"), fast_view);
    assert_eq!(shown(&p, "/p/list.tsx"), fast_list);
    // Answered (unknown): not asked again until something changes.
    assert!(!p.wants_types());
    assert_eq!(*oracle.batches.borrow(), 1);
}

#[test]
fn answers_persist_in_the_disk_cache() {
    let store = Arc::new(MemoryStore::new());
    let files = [("/p/counter.ts", COUNTER), ("/p/view.tsx", VIEW)];
    let mut first = Project::with_checks(RelativeResolver::default(), Checks::default());
    first.set_store(Some(store.clone()));
    first.update_many(files);
    first.set_type_env(7);
    let mut oracle = fake(&["count"]);
    pass(&mut first, &mut oracle);
    let typed = shown(&first, "/p/view.tsx");

    // A second process with the same files: every answer from the cache, the oracle untouched.
    let mut second = Project::with_checks(RelativeResolver::default(), Checks::default());
    second.set_store(Some(store.clone()));
    second.update_many(files);
    second.set_type_env(7);
    let mut untouched = fake(&[]);
    let batch = pass(&mut second, &mut untouched);
    assert!(batch.requests.is_empty());
    assert_eq!(batch.from_cache, 2);
    assert_eq!(*untouched.batches.borrow(), 0);
    assert_eq!(shown(&second, "/p/view.tsx"), typed);

    // An edit of the counter reaches the view through the closure its cached answers recorded.
    second.update(
        "/p/counter.ts",
        &COUNTER.replace("createSignal(0)", "createSignal(2)"),
    );
    assert!(second.wants_types());

    // Another environment (a tsconfig, the checker's version): asked again.
    let mut third = Project::with_checks(RelativeResolver::default(), Checks::default());
    third.set_store(Some(store.clone()));
    third.update_many(files);
    third.set_type_env(8);
    assert_eq!(pass(&mut third, &mut fake(&["count"])).requests.len(), 1);

    // A dependency's text changed: the importer's key (its closure) misses.
    let mut fourth = Project::with_checks(RelativeResolver::default(), Checks::default());
    fourth.set_store(Some(store));
    fourth.update_many([
        (
            "/p/counter.ts",
            "export const useCounter = () => () => 1;\n",
        ),
        files[1],
    ]);
    fourth.set_type_env(7);
    assert_eq!(pass(&mut fourth, &mut fake(&[])).requests.len(), 1);
}

#[test]
fn prefer_for_needs_an_array_proven_by_the_types() {
    let list =
        "export function L(props) { return <ul>{props.items.map((i) => <li>{i}</li>)}</ul>; }";
    struct Answering(Answer);
    impl TypeOracle for Answering {
        fn identity(&self) -> String {
            format!("answering-{:?}", self.0)
        }
        fn answer(&mut self, batch: &TypeBatch) -> Result<TypeReply, String> {
            Ok(TypeReply {
                answers: batch
                    .requests
                    .iter()
                    .map(|request| Some(vec![self.0; request.questions.len()]))
                    .collect(),
                ..TypeReply::default()
            })
        }
    }
    // Not proven by the facts: nothing until the type layer answers (facts-gaps L2: `<For>`
    // over a custom collection's own `.map` renders nothing).
    let mut p = project(&[("/p/list.tsx", list)]);
    assert!(shown(&p, "/p/list.tsx").is_empty());
    // Not an array's `.map`: still nothing.
    let batch = p.type_plan();
    let reply = Answering(Answer::No).answer(&batch);
    assert!(p.apply_types(&batch, reply).is_empty());
    assert!(shown(&p, "/p/list.tsx").is_empty());
    // An array's: reported, with the `<For>` fix.
    let mut p = project(&[("/p/list.tsx", list)]);
    let batch = p.type_plan();
    let reply = Answering(Answer::Yes).answer(&batch);
    assert_eq!(p.apply_types(&batch, reply).len(), 1);
    assert_eq!(
        shown(&p, "/p/list.tsx"),
        ["solid/prefer-for: props.items.map((i) => <li>{i}</li>)"]
    );
    let file = p.graph().file("/p/list.tsx").unwrap();
    assert_eq!(p.diagnostics(file)[0].suggestions.len(), 1);
}

#[test]
fn an_imported_signal_gets_its_fix_when_proven_an_accessor() {
    let state = "import { createSignal } from 'solid-js';
export const [count, setCount] = createSignal(0);
export const pair = createSignal(1);
";
    let view = "import { count, pair } from './state';
export const V = () => <div data-title={count} data-id={pair} />;
";
    let mut p = project(&[("/p/state.ts", state), ("/p/view.tsx", view)]);
    let file = p.graph().file("/p/view.tsx").unwrap();
    // Reported from the summaries alone, without a fix (an accessor or a tuple).
    assert_eq!(p.diagnostics(file).len(), 2);
    assert!(p.diagnostics(file).iter().all(|d| d.suggestions.is_empty()));
    pass(&mut p, &mut fake(&["count"]));
    let diagnostics = p.diagnostics(file);
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[0].suggestions.len(), 1, "{diagnostics:#?}");
    assert!(diagnostics[1].suggestions.is_empty());
}

#[test]
fn an_edit_carries_the_answers_of_the_untouched_code_until_asked_again() {
    let mut p = project(&[("/p/counter.ts", COUNTER), ("/p/view.tsx", VIEW)]);
    let mut oracle = fake(&["count"]);
    pass(&mut p, &mut oracle);
    let typed = shown(&p, "/p/view.tsx");
    // An edit before the questions (a comment at the top): the answers move with the text,
    // so the typed results stay while the file waits to ask again.
    let edited = format!("// note\n{VIEW}");
    p.update("/p/view.tsx", &edited);
    assert_eq!(shown(&p, "/p/view.tsx"), typed);
    assert!(p.wants_types());
    // An edit inside a question's token drops that answer.
    p.update(
        "/p/view.tsx",
        &edited.replace("data-title={count}", "data-title={coun}"),
    );
    assert!(!shown(&p, "/p/view.tsx").contains(&"solid/no-accessor-as-prop: coun".to_owned()));
    oracle.asked.borrow_mut().clear();
    pass(&mut p, &mut oracle);
    assert!(!oracle.asked.borrow().is_empty());
    assert!(!p.wants_types());
}

/// `solid/no-accessor-as-prop` on a hyphenated attribute TypeScript may type
/// (`Ask::AcceptsFunction`, a gate): reported only when the type layer proves TypeScript
/// accepts a function there; nothing without an answer, nothing when it rejects one.
#[test]
fn a_hyphenated_attribute_is_reported_only_when_typescript_accepts_a_function() {
    let view = "import { createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
setCount(1);
export const V = () => <svg my-attr={count} stroke-width={count} />;
";
    let mut p = project(&[("/p/view.tsx", view)]);
    // No answer yet: the gate holds, nothing is reported.
    assert!(shown(&p, "/p/view.tsx").is_empty());
    let mut oracle = fake(&["my-attr"]);
    pass(&mut p, &mut oracle);
    assert_eq!(
        oracle
            .asked
            .borrow()
            .iter()
            .map(|(_, token)| token.as_str())
            .collect::<Vec<_>>(),
        ["my-attr", "stroke-width"]
    );
    assert_eq!(
        shown(&p, "/p/view.tsx"),
        ["solid/no-accessor-as-prop: count"]
    );
    let file = p.graph().file("/p/view.tsx").unwrap();
    let fixed = p.diagnostics(file)[0].suggestions[0].apply(view);
    assert!(fixed.contains("my-attr={count()}"), "{fixed}");
}

#[test]
fn files_planned_after_a_change_went_out_ask_again() {
    let other = VIEW.replace("View", "Other");
    let mut p = project(&[
        ("/p/counter.ts", COUNTER),
        ("/p/view.tsx", VIEW),
        ("/p/other.tsx", &other),
    ]);
    let mut oracle = fake(&["count"]);
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(batch.requests.len(), 2);
    // A file's first load is no change for the oracle: it reads the same disk.
    assert!(batch.changed.is_empty(), "{:?}", batch.changed);

    // A body edit of the counter: both importers wait for its declarations. A host asks for
    // the view first (an editor's open document), then for the other file.
    p.update(
        "/p/counter.ts",
        "import { createSignal, type Accessor } from 'solid-js';
export function useCounter(): Accessor<number> { const [c] = createSignal(1); return c; }
",
    );
    let view = p.graph().file("/p/view.tsx").unwrap();
    let other_id = p.graph().file("/p/other.tsx").unwrap();
    assert_eq!(p.types_wanted(), [view, other_id]);
    assert!(!p.wants_types());
    let first = p.type_plan_files(vec![view]);
    assert_eq!(first.changed, ["/p/counter.ts"]);
    assert_eq!(first.requests.len(), 1);
    assert_eq!(first.requests[0].because, ["/p/counter.ts"]);
    let reply = oracle.answer(&first);
    p.apply_types(&first, reply);
    oracle.asked.borrow_mut().clear();
    // The update that carried the counter's change is gone: nothing can compare its
    // declarations for the other file any more, which asks again in full.
    assert!(p.needs_types(other_id));
    let second = p.type_plan_files(vec![other_id]);
    assert!(second.changed.is_empty());
    assert_eq!(second.requests.len(), 1);
    assert!(second.requests[0].because.is_empty());
    let reply = oracle.answer(&second);
    p.apply_types(&second, reply);
    assert_eq!(oracle.asked.borrow().len(), 2);
    assert_eq!(shown(&p, "/p/other.tsx").len(), 2);
    assert!(!p.needs_types(other_id));

    // A change on disk the host saw (a watched file): the oracle reads it again, with the first
    // batch that asks something (a host sends no empty batch, so a plan that asks nothing keeps
    // it rather than lose it).
    p.types_changed("/p/counter.ts");
    let empty = p.type_plan();
    assert!(empty.requests.is_empty() && empty.changed.is_empty());
    p.update("/p/other.tsx", &other.replace("value", "shown"));
    let next = p.type_plan();
    assert_eq!(next.requests.len(), 1);
    assert_eq!(next.changed, ["/p/counter.ts", "/p/other.tsx"]);
}

#[test]
fn summaries_settle_imported_callees_before_asking() {
    let view = "import { useCount } from './count';
export function View() {
  const value = useCount();
  return <p>{value}</p>;
}
";
    // A function declaration (or an unannotated arrow) is never an accessor: nothing asked.
    for count in [
        "export function useCount() { return 1; }\n",
        "export const useCount = () => 1;\n",
    ] {
        let mut p = project(&[("/p/count.ts", count), ("/p/view.tsx", view)]);
        assert!(!p.wants_types(), "{count}");
        let mut oracle = fake(&["useCount"]);
        assert!(pass(&mut p, &mut oracle).requests.is_empty(), "{count}");
        assert!(shown(&p, "/p/view.tsx").is_empty());
    }
    // A value whose type is written (an annotation, an assertion) or a call's result: asked,
    // and reported when proven an accessor.
    for count in [
        "import type { Accessor } from 'solid-js';\nexport const useCount: Accessor<number> = () => 1;\n",
        "import type { Accessor } from 'solid-js';\nexport const useCount = (() => 1) as Accessor<number>;\n",
        "import { make } from './make';\nexport const useCount = make();\n",
    ] {
        let mut p = project(&[("/p/count.ts", count), ("/p/view.tsx", view)]);
        assert!(p.wants_types(), "{count}");
        let mut oracle = fake(&["useCount"]);
        let batch = pass(&mut p, &mut oracle);
        assert_eq!(batch.requests.len(), 1, "{count}");
        assert_eq!(
            shown(&p, "/p/view.tsx"),
            ["solid/reactivity: value"],
            "{count}"
        );
    }
    // A summary change settles it again: the annotation removed, nothing left to ask.
    let mut p = project(&[
        (
            "/p/count.ts",
            "import type { Accessor } from 'solid-js';\nexport const useCount: Accessor<number> = () => 1;\n",
        ),
        ("/p/view.tsx", view),
    ]);
    let mut oracle = fake(&["useCount"]);
    pass(&mut p, &mut oracle);
    assert_eq!(shown(&p, "/p/view.tsx").len(), 1);
    p.update("/p/count.ts", "export const useCount = () => 1;\n");
    assert!(shown(&p, "/p/view.tsx").is_empty());
    assert!(!p.wants_types());
}

#[test]
fn no_accessor_as_prop_asks_nothing_about_known_values() {
    // Bindings the origins know are no accessor (a literal, an arrow of its own type, a
    // function) and imports whose summary says so: no question, nothing reported.
    let files = [
        ("/p/ids.ts", "export function makeId() { return 'x'; }\n"),
        (
            "/p/view.tsx",
            "import { makeId } from './ids';
export function View(props) {
  const id = `x-${1}`;
  const f = () => 1;
  return <div data-id={id} data-f={f} data-make={makeId} data-p={props.p} />;
}
",
        ),
    ];
    let p = project(&files);
    assert!(!p.wants_types());
    assert!(shown(&p, "/p/view.tsx").is_empty());
    // A parameter is not known: asked.
    let mut p = project(&[(
        "/p/view.tsx",
        "import { For } from 'solid-js';\nexport function View(props) { return <For each={props.ids}>{(id) => <div data-id={id} />}</For>; }",
    )]);
    assert!(p.wants_types());
    let mut oracle = fake(&[]);
    assert_eq!(pass(&mut p, &mut oracle).requests.len(), 1);
}

/// A script's top-level declarations are global: its edit makes every answer stale. Its first
/// load does not (a host's background load bringing it after the open documents were asked):
/// the oracle read it from the disk already.
#[test]
fn a_scripts_first_load_is_not_an_edit() {
    let mut p = project(&[("/p/counter.ts", COUNTER), ("/p/view.tsx", VIEW)]);
    let mut oracle = fake(&["count"]);
    pass(&mut p, &mut oracle);
    assert!(!p.wants_types());
    let script = "declare var LATE: number;\n";
    p.update("/p/globals.ts", script);
    assert!(!p.wants_types());
    assert!(pass(&mut p, &mut oracle).requests.is_empty());
    // Edited: the view waits for its declarations.
    p.update("/p/globals.ts", "declare var LATE: string;\n");
    assert!(p.wants_types());
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(batch.requests.len(), 1);
    assert_eq!(batch.requests[0].because, ["/p/globals.ts"]);
}

/// What a file was decides as much as what it is (sol-pr76, follow-up): the edit that makes a
/// script a module takes its globals away from every file, and so does its removal.
#[test]
fn a_script_that_becomes_a_module_or_goes_makes_every_answer_stale() {
    let mut p = project(&[
        ("/p/counter.ts", COUNTER),
        ("/p/view.tsx", VIEW),
        ("/p/globals.ts", "declare var GLOBAL: number;\n"),
    ]);
    let mut oracle = fake(&["count"]);
    pass(&mut p, &mut oracle);
    assert!(!p.wants_types());
    // Script to module: `GLOBAL` is no longer global.
    p.update("/p/globals.ts", "declare var GLOBAL: number;\nexport {};\n");
    assert!(p.wants_types());
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(batch.requests.len(), 1);
    assert_eq!(batch.requests[0].because, ["/p/globals.ts"]);
    // A module's own edit reaches no answer that never read it.
    p.update("/p/globals.ts", "declare var GLOBAL: string;\nexport {};\n");
    assert!(!p.wants_types());
    // Module to script: it is global again.
    p.update("/p/globals.ts", "declare var GLOBAL: string;\n");
    assert!(p.wants_types());
    assert_eq!(pass(&mut p, &mut oracle).requests.len(), 1);
    // Removed: its globals go with it.
    p.remove("/p/globals.ts");
    assert!(p.wants_types());
    assert_eq!(pass(&mut p, &mut oracle).requests.len(), 1);
    // A module's removal does not (nothing imported it).
    p.update("/p/module.ts", "declare var MODULE: number;\nexport {};\n");
    pass(&mut p, &mut oracle);
    p.remove("/p/module.ts");
    assert!(!p.wants_types());
}

/// One definition of "script" (`solid_semantic::script::is_script`, #63): a dynamic `import()`
/// is not module syntax, so a file whose only import is one may still be a script, and its
/// edit makes every answer stale; an `export {}` makes a module, whose edit does not.
#[test]
fn a_dynamic_import_does_not_make_a_module() {
    let mut p = project(&[("/p/counter.ts", COUNTER), ("/p/view.tsx", VIEW)]);
    let mut oracle = fake(&["count"]);
    pass(&mut p, &mut oracle);
    p.update(
        "/p/globals.ts",
        "declare var LATE: number;\nfunction load() { return import('./counter'); }\n",
    );
    pass(&mut p, &mut oracle);
    p.update(
        "/p/globals.ts",
        "declare var LATE: string;\nfunction load() { return import('./counter'); }\n",
    );
    assert!(p.wants_types());
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(batch.requests.len(), 1);
    assert_eq!(batch.requests[0].because, ["/p/globals.ts"]);
    // A module: its edit reaches no answer that never read it.
    p.update("/p/module.ts", "declare var MODULE: number;\nexport {};\n");
    pass(&mut p, &mut oracle);
    p.update("/p/module.ts", "declare var MODULE: string;\nexport {};\n");
    assert!(!p.wants_types());
}

/// #154: `solid/no-destructure`'s array-pattern fix hangs on `array-or-tuple:<n>` and
/// `unnarrowed`, answers that read no program membership: kept in the disk cache under the
/// file's key (the environment, the outside inputs' generation, its text) with its closure, so
/// a second process shows the fix without asking, and an edit of the module declaring the
/// props' type (in the closure) asks again.
#[test]
fn an_array_pattern_fix_persists_in_the_disk_cache() {
    struct Answering(Rc<RefCell<Vec<String>>>);
    impl TypeOracle for Answering {
        fn identity(&self) -> String {
            "answering".to_owned()
        }
        fn answer(&mut self, batch: &TypeBatch) -> Result<TypeReply, String> {
            Ok(TypeReply {
                answers: batch
                    .requests
                    .iter()
                    .map(|request| {
                        Some(
                            request
                                .questions
                                .iter()
                                .map(|question| {
                                    self.0.borrow_mut().push(question.ask.as_str().into_owned());
                                    Answer::Yes
                                })
                                .collect(),
                        )
                    })
                    .collect(),
                ..TypeReply::default()
            })
        }
    }
    let props = "export type Props = { tags: string[] };\n";
    let tags = "import type { Props } from './props';\nexport function Tags(props: Props) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}\n";
    let files = [("/p/props.ts", props), ("/p/tags.tsx", tags)];
    let fixes = |project: &Project<RelativeResolver>| {
        let file = project.graph().file("/p/tags.tsx").unwrap();
        project
            .diagnostics(file)
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect::<Vec<_>>()
    };
    let store = Arc::new(MemoryStore::new());
    let mut first = Project::with_checks(RelativeResolver::default(), Checks::default());
    first.set_store(Some(store.clone()));
    first.update_many(files);
    first.set_type_env(7);
    // The fallback: reported, no fix.
    assert_eq!(fixes(&first), [0]);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let batch = first.type_plan();
    let reply = Answering(asked.clone()).answer(&batch);
    first.apply_types(&batch, reply);
    assert_eq!(*asked.borrow(), ["array-or-tuple:1", "unnarrowed"]);
    assert_eq!(fixes(&first), [1]);

    // A second process: from the cache, nothing asked.
    let mut second = Project::with_checks(RelativeResolver::default(), Checks::default());
    second.set_store(Some(store.clone()));
    second.update_many(files);
    second.set_type_env(7);
    let batch = second.type_plan();
    assert!(batch.requests.is_empty());
    // Both questions, from the cache.
    assert_eq!(batch.from_cache, 2);
    second.apply_types(&batch, Ok(TypeReply::default()));
    assert_eq!(fixes(&second), [1]);

    // The props' type edited (in the closure): asked again.
    let mut third = Project::with_checks(RelativeResolver::default(), Checks::default());
    third.set_store(Some(store));
    third.update_many([
        (
            "/p/props.ts",
            "export type Props = { tags: Set<string> };\n",
        ),
        files[1],
    ]);
    third.set_type_env(7);
    assert_eq!(third.type_plan().requests.len(), 1);
}
