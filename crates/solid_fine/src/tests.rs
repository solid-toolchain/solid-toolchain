use std::rc::Rc;

use crate::anchors::{HASHED, Kind};
use crate::parsed::Parsed;
use crate::{Doc, slice_checks};

const APP: &str = r#"import { createSignal } from "solid-js";

export function Counter(props: { label: string }) {
  const [count, setCount] = createSignal(0);
  const add = () => setCount(count() + 1);
  return <button onClick={add}>{props.label} {count()}</button>;
}

export function List(props: { items: string[] }) {
  return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>;
}
"#;

fn parse(text: &str) -> Parsed {
    Parsed::new("App.tsx", text, Rc::new(slice_checks()))
}

/// (key, kind, firewall) of every anchor, in order.
fn walls(text: &str) -> Vec<(u64, Kind, u64)> {
    let doc = Doc::new("App.tsx", text.to_owned(), Rc::new(slice_checks()), true);
    let walls = doc.firewalls();
    doc.current()
        .anchors()
        .list
        .iter()
        .map(|anchor| (anchor.key, anchor.kind, walls[&anchor.key]))
        .collect()
}

#[test]
fn typing_in_a_body_changes_only_that_function_and_its_ancestors() {
    let before = walls(APP);
    let after = walls(&APP.replace("count() + 1", "count() + 2"));
    assert_eq!(before.len(), after.len());
    let keys: Vec<u64> = before.iter().map(|a| a.0).collect();
    assert_eq!(
        keys,
        after.iter().map(|a| a.0).collect::<Vec<_>>(),
        "keys are stable"
    );
    let changed: Vec<usize> = (0..before.len())
        .filter(|&i| before[i].2 != after[i].2)
        .collect();
    // The arrow `add`, the component around it, and its item: nothing in `List`.
    let parsed = parse(APP);
    let list = &parsed.anchors().list;
    for &index in &changed {
        let span = list[index].span;
        assert!(
            span.start < APP.find("export function List").unwrap() as u32,
            "{index}"
        );
    }
    assert!(!changed.is_empty() && changed.len() <= 3, "{changed:?}");
}

#[test]
fn inserting_a_declaration_moves_nothing_else() {
    let before = walls(APP);
    let after = walls(&APP.replace(
        "export function List",
        "function helper() {\n  return 1;\n}\n\nexport function List",
    ));
    // Every old anchor keeps its key and its firewall (positions moved, nothing else did).
    for anchor in &before {
        assert!(after.contains(anchor), "{anchor:x?}");
    }
    assert!(after.len() > before.len());
}

#[test]
fn a_rename_is_a_new_identity() {
    let before = walls(APP);
    let after = walls(&APP.replace("function List", "function Items"));
    let old: Vec<u64> = before.iter().map(|a| a.0).collect();
    let renamed = after.iter().filter(|a| !old.contains(&a.0)).count();
    // The item, the component and the anchors under it are keyed under the new name.
    assert!(renamed >= 2, "{renamed}");
    // `Counter` is untouched.
    let counter = after.iter().filter(|a| old.contains(&a.0)).count();
    assert!(counter >= 3, "{counter}");
}

#[test]
fn an_edit_recomputes_the_path_to_its_anchor_only() {
    let checks = Rc::new(slice_checks());
    let mut doc = Doc::new("App.tsx", APP.to_owned(), checks.clone(), true);
    let first = doc.diagnostics();
    assert_eq!(first, crate::parsed::scratch("App.tsx", APP, &checks));
    let results = |doc: &Doc| {
        doc.stats()
            .into_iter()
            .find(|(name, _)| *name == "results")
            .unwrap()
            .1
    };
    let before = results(&doc);
    let next = APP.replace("<li>{item}</li>", "<li>{item}!</li>");
    doc.set_text(next.clone());
    assert_eq!(
        doc.diagnostics(),
        crate::parsed::scratch("App.tsx", &next, &checks)
    );
    let delta = results(&doc).since(before);
    // The path from the item to the edited anchor (`<li>`, the arrow, `<ul>`, `List`, its
    // item): their sites span the edited text. `Counter`'s five are reused.
    assert_eq!((delta.executed, delta.reused), (5, 5), "{delta:?}");
}

/// Hashed bytes for a text (the anchors only: parse and analysis not counted).
fn hashed(text: &str) -> u64 {
    let parsed = parse(text);
    assert!(parsed.error.is_none(), "{:?}", parsed.error);
    HASHED.with(|h| h.set(0));
    let rebuilt = parsed.with(|module, facts, _, _| {
        crate::anchors::Anchors::build(&module.program, module.source(), &facts.scoping)
    });
    assert!(rebuilt.is_some());
    HASHED.with(|h| h.get())
}

fn nested_arrows(depth: usize) -> String {
    format!("export const f = {}1;\n", "() => ".repeat(depth))
}

fn nested_elements(depth: usize) -> String {
    format!(
        "export const App = () => {}x{};\n",
        "<div>".repeat(depth),
        "</div>".repeat(depth)
    )
}

#[test]
fn anchor_cost_is_linear_in_the_text_at_any_depth() {
    // A large stack: the parser and the analysis recurse on nesting (the anchors' own passes
    // do not, but their walk rides the same recursive visitor).
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| {
            for make in [nested_arrows as fn(usize) -> String, nested_elements] {
                let (one, four) = (hashed(&make(100)), hashed(&make(400)));
                let ratio = four as f64 / one as f64;
                // Linear: about 4×; size × depth would be about 16×.
                assert!(ratio < 4.6, "ratio {ratio} ({one} → {four})");
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
