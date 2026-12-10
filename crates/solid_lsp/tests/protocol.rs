//! The language server over its real transport: the `solid-lsp` binary driven over stdio by a
//! minimal client (`support`), on scratch projects.

mod support;

use std::path::Path;

use serde_json::{Value, json};
use support::{Client, Project, apply_edits, codes, uri};

const STATE: &str = "import { createSignal } from \"solid-js\";\nexport const [count, setCount] = createSignal(0);\n";
const APP: &str = "import { count } from \"./state\";\nexport function App() {\n  return <div data-title={count}>{count()}</div>;\n}\n";
const OTHER: &str =
    "export function Other(props) {\n  const { a } = props;\n  return <p>{a}</p>;\n}\n";
/// Two `solid/prefer-for` cases over receivers the facts prove arrays (`Array.from`): the rule
/// reports nothing over an unproven one without a type layer.
const LIST: &str = "export function List(props) {\n  return (\n    <div>\n      <ul>{Array.from(props.items).map((item) => <li>-</li>)}</ul>\n      <ol>{Array.from(props.rows).map((row) => <li>+</li>)}</ol>\n    </div>\n  );\n}\n";

fn app() -> Project {
    Project::new(
        "app",
        &[
            ("src/state.ts", STATE),
            ("src/App.tsx", APP),
            ("src/Other.tsx", OTHER),
            ("src/List.tsx", LIST),
        ],
    )
}

#[test]
fn diagnostics_with_rule_ids_and_related_information() {
    let project = app();
    let mut client = Client::start(&project.root, json!({}), &[]);
    let app = project.path("src/App.tsx");
    client.open(&app, APP);
    let diagnostics = client.wait_diagnostics(&uri(&app));
    assert_eq!(codes(&diagnostics), ["solid/no-accessor-as-prop"]);
    let diagnostic = &diagnostics[0];
    assert_eq!(diagnostic["source"], "solid");
    // An error under the default preset (`solid/v2-strict`).
    assert_eq!(diagnostic["severity"], 1);
    assert_eq!(
        diagnostic["range"],
        json!({ "start": { "line": 2, "character": 26 }, "end": { "line": 2, "character": 31 } })
    );
    let related = &diagnostic["relatedInformation"][0];
    assert_eq!(
        related["location"]["uri"],
        uri(&project.path("src/state.ts"))
    );
    // `count` in `export const [count, setCount]`.
    assert_eq!(
        related["location"]["range"],
        json!({ "start": { "line": 1, "character": 14 }, "end": { "line": 1, "character": 19 } })
    );
    assert!(related["message"].as_str().unwrap().contains("signal"));
    client.shutdown();
}

#[test]
fn an_edit_republishes_only_the_files_it_affects() {
    let project = app();
    let mut client = Client::start(&project.root, json!({}), &[]);
    let (app, other) = (project.path("src/App.tsx"), project.path("src/Other.tsx"));
    client.open(&app, APP);
    client.open(&other, OTHER);
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&app))),
        ["solid/no-accessor-as-prop"]
    );
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&other))),
        ["solid/no-destructure"]
    );
    client.take_published();

    // Fix the destructuring in Other.tsx: only Other.tsx is published again.
    client.change(
        &other,
        Some([[1, 0], [2, 20]]),
        "  return <p>{props.a}</p>;",
    );
    let published = client.take_published();
    assert_eq!(published, [(uri(&other), vec![])]);

    // An edit that changes no diagnostic (nor its position) publishes nothing.
    client.change(&app, Some([[4, 0], [4, 0]]), "// the end\n");
    assert_eq!(client.take_published(), []);

    client.shutdown();
}

#[test]
fn an_export_kind_change_reaches_the_importers() {
    let project = app();
    let mut client = Client::start(&project.root, json!({}), &[]);
    let (app, state) = (project.path("src/App.tsx"), project.path("src/state.ts"));
    client.open(&app, APP);
    client.open(&state, STATE);
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&app))),
        ["solid/no-accessor-as-prop"]
    );
    client.take_published();

    // `count` becomes a plain value: App.tsx loses the diagnostic.
    client.change(&state, None, "export const count = 1;\n");
    assert_eq!(client.take_published(), [(uri(&app), vec![])]);
    // A body edit of state.ts keeps its summary: nothing is published.
    client.change(&state, None, "export const count = 2;\n");
    assert_eq!(client.take_published(), []);
    // Back to a signal.
    client.change(&state, None, STATE);
    let published = client.take_published();
    assert_eq!(published.len(), 1);
    assert_eq!(published[0].0, uri(&app));
    assert_eq!(codes(&published[0].1), ["solid/no-accessor-as-prop"]);

    // Closed, the file follows the disk: a watched-file change does the same.
    client.wait_loaded();
    client.close(&state);
    project.write("src/state.ts", "export function count() { return 1; }\n");
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&state), "type": 2 }] }),
    );
    assert_eq!(client.take_published(), [(uri(&app), vec![])]);
    // Deleted: the import resolves to nothing.
    std::fs::remove_file(&state).unwrap();
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&state), "type": 3 }] }),
    );
    assert_eq!(client.take_published(), []);
    assert_eq!(client.status()["files"], 3);
    client.shutdown();
}

#[test]
fn a_code_action_applies_and_clears_the_diagnostic() {
    let project = app();
    // A list read from props may be another on the server, and rows showing an item not
    // proven a primitive may show another value: the fix is withheld unless the project
    // attests no hydration, and the rows show no item (#232).
    project.write(
        "solid-check.json",
        "{ \"render\": { \"hydratable\": false } }\n",
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let list = project.path("src/List.tsx");
    client.open(&list, LIST);
    let diagnostics = client.wait_diagnostics(&uri(&list));
    assert_eq!(
        codes(&diagnostics),
        ["solid/prefer-for", "solid/prefer-for"]
    );

    let actions = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": uri(&list) },
            "range": diagnostics[0]["range"],
            "context": { "diagnostics": [diagnostics[0]] },
        }),
    );
    let titles: Vec<&str> = actions
        .as_array()
        .unwrap()
        .iter()
        .map(|action| action["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert_eq!(
        titles[1],
        "Fix all `solid/prefer-for` problems in this file"
    );
    let quick = &actions[0];
    assert_eq!(quick["kind"], "quickfix");
    assert_eq!(quick["isPreferred"], true);
    assert_eq!(quick["diagnostics"][0]["code"], "solid/prefer-for");
    let change = &quick["edit"]["documentChanges"][0];
    assert_eq!(change["textDocument"]["version"], 1);

    // Apply the quick fix: one diagnostic left.
    let text = apply_edits(LIST, change["edits"].as_array().unwrap());
    assert!(
        text.contains("<For each={Array.from(props.items)}>{(item) => <li>-</li>}</For>"),
        "{text}"
    );
    client.change(&list, None, &text);
    let published = client.take_published();
    assert_eq!(published.len(), 1);
    assert_eq!(codes(&published[0].1), ["solid/prefer-for"]);

    // `source.fixAll.solid` (what editor.codeActionsOnSave asks) fixes the rest.
    let actions = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": uri(&list) },
            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
            "context": { "diagnostics": [], "only": ["source.fixAll"] },
        }),
    );
    assert_eq!(actions.as_array().unwrap().len(), 1, "{actions}");
    assert_eq!(actions[0]["kind"], "source.fixAll.solid");
    let change = &actions[0]["edit"]["documentChanges"][0];
    let text = apply_edits(&text, change["edits"].as_array().unwrap());
    client.change(&list, None, &text);
    assert_eq!(client.take_published(), [(uri(&list), vec![])]);
    client.shutdown();
}

#[test]
fn fix_all_of_a_rule_applies_every_fix_at_once() {
    let project = app();
    // A list read from props may be another on the server, and rows showing an item not
    // proven a primitive may show another value: the fix is withheld unless the project
    // attests no hydration, and the rows show no item (#232).
    project.write(
        "solid-check.json",
        "{ \"render\": { \"hydratable\": false } }\n",
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let list = project.path("src/List.tsx");
    client.open(&list, LIST);
    let diagnostics = client.wait_diagnostics(&uri(&list));
    let actions = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": uri(&list) },
            "range": diagnostics[1]["range"],
            "context": { "diagnostics": [diagnostics[1]], "only": ["quickfix"] },
        }),
    );
    let fix_all = actions
        .as_array()
        .unwrap()
        .iter()
        .find(|action| action["title"].as_str().unwrap().starts_with("Fix all"))
        .unwrap();
    let text = apply_edits(
        LIST,
        fix_all["edit"]["documentChanges"][0]["edits"]
            .as_array()
            .unwrap(),
    );
    assert_eq!(text.matches("<For each=").count(), 2, "{text}");
    // Both fixes import `For`: the one edit they share is written once.
    assert_eq!(
        text.matches("import { For } from \"solid-js\";\n").count(),
        1,
        "{text}"
    );
    client.change(&list, None, &text);
    assert_eq!(client.take_published(), [(uri(&list), vec![])]);
    client.shutdown();
}

fn hover(client: &mut Client, path: &std::path::Path, line: u32, character: u32) -> String {
    let result = client.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": uri(path) },
            "position": { "line": line, "character": character },
        }),
    );
    if result.is_null() {
        return String::new();
    }
    result["contents"]["value"].as_str().unwrap().to_owned()
}

#[test]
fn hover_shows_what_the_compiler_decided() {
    let project = Project::new(
        "hover",
        &[
            ("src/state.ts", STATE),
            (
                "src/index.ts",
                "export { count as total } from \"./state\";\nexport * from \"./ui\";\n",
            ),
            (
                "src/ui.tsx",
                "export function Button(props) { return <button>{props.children}</button>; }\n",
            ),
        ],
    );
    let text = "import { total, Button } from \"./index\";\nconst label = \"Go\";\nexport function App(props) {\n  return <div class={props.kind} title={label}>{total()}<Button onClick={() => 1}>{label}</Button><i onClick={() => 2} /></div>;\n}\n";
    project.write("src/App.tsx", text);
    let mut client = Client::start(&project.root, json!({}), &[]);
    let app = project.path("src/App.tsx");
    client.open(&app, text);
    client.wait_diagnostics(&uri(&app));
    let line = 3;
    let column = |needle: &str| text.lines().nth(3).unwrap().find(needle).unwrap() as u32;

    // A reactive attribute: an effect, and its read.
    let found = hover(&mut client, &app, line, column("props.kind") + 7);
    assert!(found.contains("`class` attribute of `<div>`"), "{found}");
    assert!(found.contains("**reactive**"), "{found}");
    assert!(found.contains("Evaluation: `Effect`"), "{found}");
    assert!(found.contains("`props.kind` (member)"), "{found}");

    // A module constant: static, folded.
    let found = hover(&mut client, &app, line, column("label}") + 1);
    assert!(found.contains("Evaluation: `Static`"), "{found}");
    assert!(found.contains("Folded value: `\"Go\"`"), "{found}");

    // An imported signal through a re-export: the child's facts and the binding's kind.
    let found = hover(&mut client, &app, line, column("total()") + 2);
    assert!(
        found.contains("`count()`") || found.contains("`total()` (call)"),
        "{found}"
    );
    assert!(found.contains("`total`: **signal**"), "{found}");
    assert!(found.contains("Exported as `count`"), "{found}");
    assert!(found.contains("through `./index.ts`"), "{found}");

    // A component tag imported through `export *`.
    let found = hover(&mut client, &app, line, column("Button onClick") + 1);
    assert!(found.contains("`<Button>`: component"), "{found}");
    assert!(found.contains("`Button`: **component**"), "{found}");
    assert!(found.contains("./index.ts (export *)"), "{found}");

    // A component's `onClick` is a prop; a native element's is a handler.
    let found = hover(&mut client, &app, line, column("() => 1") + 1);
    assert!(found.contains("`onClick` prop of `<Button>`"), "{found}");
    let found = hover(&mut client, &app, line, column("() => 2") + 1);
    assert!(found.contains("`onClick` handler of `<i>`"), "{found}");
    assert!(found.contains("Evaluation: `Handler`"), "{found}");

    // Outside JSX and bindings: nothing.
    assert_eq!(hover(&mut client, &app, 2, 1), "");
    client.shutdown();
}

#[test]
fn open_documents_load_their_imports_before_the_workspace() {
    let project = app();
    let mut client = Client::start(
        &project.root,
        json!({}),
        &[("SOLID_LSP_NO_BACKGROUND_LOAD", "1")],
    );
    let app = project.path("src/App.tsx");
    client.open(&app, APP);
    // The dependency's summary is read, so the cross-module rule decides.
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&app))),
        ["solid/no-accessor-as-prop"]
    );
    let status = client.status();
    assert_eq!(status["files"], 2, "{status}");
    assert_eq!(status["backgroundLoaded"], false);
    client.shutdown();

    // With the background load, every file is in the store.
    let mut client = Client::start(&project.root, json!({}), &[]);
    client.wait_loaded();
    assert_eq!(client.status()["files"], 4);
    client.shutdown();
}

#[test]
fn rules_come_from_solid_check_json_and_settings() {
    let project = app();
    project.write(
        "solid-check.json",
        r#"{ "rules": { "solid/no-accessor-as-prop": "off", "solid/no-destructure": "error" } }"#,
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let (app, other) = (project.path("src/App.tsx"), project.path("src/Other.tsx"));
    client.open(&app, APP);
    client.open(&other, OTHER);
    assert_eq!(client.wait_diagnostics(&uri(&app)), Vec::<Value>::new());
    let diagnostics = client.wait_diagnostics(&uri(&other));
    assert_eq!(diagnostics[0]["severity"], 1);

    // Settings win over the file.
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "solid": { "rules": { "solid/no-accessor-as-prop": "warn", "solid/no-destructure": "off" } } } }),
    );
    let mut published = client.take_published();
    published.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(published.len(), 2, "{published:?}");
    assert_eq!(codes(&published[0].1), ["solid/no-accessor-as-prop"]);
    assert_eq!(published[0].1[0]["severity"], 2);
    assert_eq!(published[1], (uri(&other), vec![]));

    // The file changes: watched, reread.
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": {} }),
    );
    client.take_published();
    project.write(
        "solid-check.json",
        r#"{ "rules": { "solid/no-destructure": "off" } }"#,
    );
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("solid-check.json")), "type": 2 }] }),
    );
    let mut published = client.take_published();
    published.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(published.len(), 2, "{published:?}");
    assert_eq!(codes(&published[0].1), ["solid/no-accessor-as-prop"]);
    assert_eq!(published[1], (uri(&other), vec![]));

    // A preset from the settings: `solid/recommended` has no `solid/no-accessor-as-prop`; a
    // level as the plugin's number, with options.
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "solid": {
            "extends": "solid/recommended",
            "rules": { "solid/no-destructure": [1, {}] }
        } } }),
    );
    let mut published = client.take_published();
    published.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(published.len(), 2, "{published:?}");
    assert_eq!(published[0], (uri(&app), vec![]));
    assert_eq!(codes(&published[1].1), ["solid/no-destructure"]);
    assert_eq!(published[1].1[0]["severity"], 2);
    client.shutdown();
}

/// #130: the cross-module rule reads Solid's identity as the single-file checks do: where a
/// `tsconfig.json` `paths` mapping sends `solid-js` to a wrapper (the resolver's redirect, which
/// silences those checks), or `solid-check.json`'s `render.aliases` does, a report resting on a
/// module it reaches is not published; the same project without it reports.
#[test]
fn accessor_as_prop_follows_a_redirected_solid() {
    let paths = r#"{ "compilerOptions": { "jsx": "preserve", "paths": { "solid-js": ["./wrapper.js"] } } }"#;
    let plain = r#"{ "compilerOptions": { "jsx": "preserve" } }"#;
    for (name, tsconfig, config, expected) in [
        (
            "identity-plain",
            plain,
            "{}",
            &["solid/no-accessor-as-prop"][..],
        ),
        ("identity-paths", paths, "{}", &[][..]),
        (
            "identity-render-alias",
            plain,
            r#"{ "render": { "aliases": { "solid-js": "./wrapper.js" } } }"#,
            &[][..],
        ),
    ] {
        let project = Project::new(
            name,
            &[
                (
                    "node_modules/solid-js/package.json",
                    r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": { ".": "./dist/solid.js" } }"#,
                ),
                (
                    "node_modules/solid-js/dist/solid.js",
                    "export function createSignal() {}\n",
                ),
                (
                    "wrapper.js",
                    "export * from './node_modules/solid-js/dist/solid.js';\n",
                ),
                ("tsconfig.json", tsconfig),
                ("solid-check.json", config),
                ("src/state.ts", STATE),
                ("src/App.tsx", APP),
            ],
        );
        let mut client = Client::start(&project.root, json!({}), &[]);
        let app = project.path("src/App.tsx");
        client.open(&app, APP);
        let diagnostics = client.wait_diagnostics(&uri(&app));
        assert_eq!(codes(&diagnostics), expected, "{name}");
        client.shutdown();
    }
}

#[test]
fn workspace_diagnostics_cover_closed_files() {
    let project = app();
    let mut client = Client::start(
        &project.root,
        json!({ "diagnostics": { "workspace": true } }),
        &[],
    );
    let mut seen = std::collections::BTreeMap::new();
    let deadline = std::time::Instant::now() + support::TIMEOUT;
    while seen.len() < 3 {
        assert!(std::time::Instant::now() < deadline, "{seen:?}");
        for (uri, diagnostics) in client.take_published() {
            seen.insert(uri, codes(&diagnostics));
        }
    }
    assert_eq!(
        seen[&uri(&project.path("src/App.tsx"))],
        ["solid/no-accessor-as-prop"]
    );
    assert_eq!(
        seen[&uri(&project.path("src/Other.tsx"))],
        ["solid/no-destructure"]
    );
    assert_eq!(seen[&uri(&project.path("src/List.tsx"))].len(), 2);
    client.shutdown();
}

#[test]
fn inlay_hints_mark_reactive_expressions_when_enabled() {
    let project = app();
    let request = json!({
        "textDocument": { "uri": uri(&project.path("src/App.tsx")) },
        "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 9, "character": 0 } },
    });
    let mut client = Client::start(&project.root, json!({}), &[]);
    client.open(&project.path("src/App.tsx"), APP);
    assert_eq!(
        client.request("textDocument/inlayHint", request.clone()),
        json!([])
    );
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "solid": { "inlayHints": { "reactivity": true } } } }),
    );
    let hints = client.request("textDocument/inlayHint", request);
    let labels: Vec<&str> = hints
        .as_array()
        .unwrap()
        .iter()
        .map(|hint| hint["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["effect"], "{hints}");
    assert_eq!(hints[0]["position"], json!({ "line": 2, "character": 41 }));
    client.shutdown();
}

#[test]
fn incremental_changes_count_utf16() {
    let project = app();
    let mut client = Client::start(&project.root, json!({}), &[]);
    let other = project.path("src/Other.tsx");
    let text = "// 🚀 é\nexport function Other(props) {\n  const { a } = props;\n  return <p>{a}</p>;\n}\n";
    client.open(&other, text);
    let diagnostics = client.wait_diagnostics(&uri(&other));
    assert_eq!(codes(&diagnostics), ["solid/no-destructure"]);
    // Replace `é` (after a surrogate pair) on the first line, then the destructuring.
    client.change(&other, Some([[0, 6], [0, 7]]), "e");
    client.change(
        &other,
        Some([[2, 0], [3, 20]]),
        "  return <p>{props.a}</p>;",
    );
    assert_eq!(client.take_published(), [(uri(&other), vec![])]);
    let hover = hover(&mut client, &other, 2, 15);
    assert!(hover.contains("child of `<p>`"), "{hover}");
    client.shutdown();
}

/// A `.tsrx` document is a file of the store like any other (D11): the D6 rules and the
/// cross-module rule on its authored code only (the `@switch` discriminant's copies reported
/// once, with no fix: #241), their reports cleared by an edit, hovers and inlay hints from its analysis (none on the
/// code the front end generated), its imports loaded, and its compile errors.
#[cfg(feature = "tsrx")]
#[test]
fn tsrx_documents_are_checked_like_any_file() {
    // The lowering writes `@switch` as unbound `<Switch>`/`<Match>`, Solid's only under the
    // build's `builtIns`, which a project host must be told (W4).
    let project = Project::new(
        "tsrx",
        &[
            ("src/state.ts", STATE),
            (
                "solid-check.json",
                "{ \"builtIns\": [\"For\", \"Show\", \"Switch\", \"Match\", \"Loading\", \"Reveal\", \"Portal\", \"Repeat\", \"Dynamic\", \"Errored\"] }",
            ),
        ],
    );
    let mut client = Client::start(
        &project.root,
        json!({}),
        &[("SOLID_LSP_NO_BACKGROUND_LOAD", "1")],
    );
    let view = project.path("src/View.tsrx");
    let text = "import { count } from \"./state\";\n\nexport function View(props) @{\n  const kind = props.kind; const label = props.label;\n  <section data-class={count} title={label}>\n    @switch (kind) {\n      @case 1: {\n        <b title={props.title}>one</b>\n      }\n      @case 2: {\n        <i>two</i>\n      }\n    }\n  </section>\n}\n";
    client.open(&view, text);
    let diagnostics = client.wait_diagnostics(&uri(&view));
    assert_eq!(
        codes(&diagnostics),
        [
            "solid/no-accessor-as-prop",
            "solid/reactivity",
            "solid/reactivity"
        ],
        "{diagnostics:?}"
    );
    // The imported signal, with the declaration it read (the import was loaded first).
    assert_eq!(
        diagnostics[0]["range"],
        json!({ "start": { "line": 4, "character": 23 }, "end": { "line": 4, "character": 28 } })
    );
    assert_eq!(
        diagnostics[0]["relatedInformation"][0]["location"]["uri"],
        uri(&project.path("src/state.ts"))
    );
    // `kind` in the discriminant, once (the lowering reads it in each case's `===`).
    assert_eq!(
        diagnostics[2]["range"],
        json!({ "start": { "line": 5, "character": 13 }, "end": { "line": 5, "character": 17 } })
    );
    // No fix there: each case's test is a prop of a generated `<Match>`, a component (#241).
    let action = |client: &mut Client, diagnostic: &Value| {
        client.request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": uri(&view) },
                "range": diagnostic["range"],
                "context": { "diagnostics": [diagnostic] },
            }),
        )
    };
    let actions = action(&mut client, &diagnostics[2]);
    assert!(
        actions.as_array().is_none_or(|actions| actions.is_empty()),
        "{actions}"
    );

    // `label` on the `<section>`: no fix either, the module is not closed (the generated
    // `<Switch>` and `<Match>` are names it does not bind, #241). Read where it is used by
    // hand, it clears.
    let actions = action(&mut client, &diagnostics[1]);
    assert!(
        actions.as_array().is_none_or(|actions| actions.is_empty()),
        "{actions}"
    );
    let fixed = text.replace("title={label}>", "title={props.label}>");
    client.change(&view, None, &fixed);
    let published = client.take_published();
    assert_eq!(published.len(), 1, "{published:?}");
    assert_eq!(
        codes(&published[0].1),
        ["solid/no-accessor-as-prop", "solid/reactivity"]
    );

    // Hover: an authored attribute's facts, and the imported binding's kind.
    let found = hover(&mut client, &view, 7, 20);
    assert!(found.contains("`title` attribute of `<b>`"), "{found}");
    assert!(found.contains("**reactive**"), "{found}");
    let tables = |client: &mut Client| {
        client.request("solid/status", json!(null))["bindingTables"]
            .as_u64()
            .unwrap()
    };
    let before = tables(&mut client);
    let found = hover(&mut client, &view, 0, 10);
    assert!(found.contains("`count`: **signal**"), "{found}");
    // The import's answer reads the document's syntax once per version: hovering again (on
    // the import, or on its use) lowers nothing.
    let found = hover(&mut client, &view, 4, 25);
    assert!(found.contains("`count`: **signal**"), "{found}");
    let found = hover(&mut client, &view, 0, 10);
    assert!(found.contains("`count`: **signal**"), "{found}");
    assert_eq!(tables(&mut client), before);
    // Nothing on a `@case` block (a generated `<Match>` borrows its span).
    let found = hover(&mut client, &view, 6, 6);
    assert!(!found.contains("Match"), "{found}");

    // Inlay hints: one per authored expression, none twice.
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "solid": { "inlayHints": { "reactivity": true } } } }),
    );
    let hints = client.request(
        "textDocument/inlayHint",
        json!({
            "textDocument": { "uri": uri(&view) },
            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 15, "character": 0 } },
        }),
    );
    let hints = hints.as_array().unwrap();
    let positions: Vec<&Value> = hints.iter().map(|hint| &hint["position"]).collect();
    let mut unique = positions.clone();
    unique.dedup();
    assert_eq!(unique.len(), positions.len(), "{hints:?}");
    assert!(
        positions.contains(&&json!({ "line": 7, "character": 29 })),
        "{hints:?}"
    );

    // A compile error is not published by default: the `.tsrx` content mapper reports the
    // compiler's error in the editor, so publishing it here would show it twice.
    client.change(
        &view,
        None,
        "export function View() @{\n  const a = 1;\n}\n",
    );
    let published = client.take_published();
    assert_eq!(published.len(), 1, "{published:?}");
    assert!(published[0].1.is_empty(), "{published:?}");
    // `diagnostics.tsrxCompileErrors` publishes it.
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "solid": { "diagnostics": { "tsrxCompileErrors": true } } } }),
    );
    let published = client.wait_diagnostics(&uri(&view));
    assert_eq!(published.len(), 1, "{published:?}");
    assert_eq!(published[0]["severity"], 1);
    client.change(&view, None, &fixed);
    assert_eq!(
        codes(&client.take_published()[0].1),
        ["solid/no-accessor-as-prop", "solid/reactivity"]
    );
    client.shutdown();
}

/// A monorepo: the app imports a workspace package through its `node_modules` link (whose
/// `exports` point at an unbuilt `dist/`) and a published Solid package. The open document's
/// workspace closure and the package modules its rule needs are loaded before its first
/// diagnostics, the cross-module rule decides across both, and hover follows the re-exports.
#[cfg(unix)]
/// `textDocument/prepareRename` at `line`:`character` of `path`.
#[cfg(feature = "tsrx")]
fn prepare_rename(client: &mut Client, path: &std::path::Path, line: u32, character: u32) -> Value {
    client.request(
        "textDocument/prepareRename",
        json!({ "textDocument": { "uri": uri(path) }, "position": { "line": line, "character": character } }),
    )
}

/// `textDocument/rename` at `line`:`character` of `path` to `new`.
#[cfg(feature = "tsrx")]
fn rename(
    client: &mut Client,
    path: &std::path::Path,
    line: u32,
    character: u32,
    new: &str,
) -> Result<Value, Value> {
    client.try_request(
        "textDocument/rename",
        json!({
            "textDocument": { "uri": uri(path) },
            "position": { "line": line, "character": character },
            "newName": new,
        }),
    )
}

/// A `.tsrx` file's fixes are checked to load again as TSRX (a lowering each) when a code action
/// shows them, never on an edit: listing the actions checks the range's fixes only, a "fix all"
/// action's edit is computed when the client resolves it, and a version's verdicts are kept.
#[cfg(feature = "tsrx")]
#[test]
fn tsrx_fixes_are_checked_when_a_code_action_shows_them() {
    let project = Project::new("tsrx-fixes", &[]);
    let mut client = Client::start_with(
        &project.root,
        json!({}),
        &[("SOLID_LSP_NO_BACKGROUND_LOAD", "1")],
        json!({
            "publishDiagnostics": { "relatedInformation": true },
            "codeAction": { "resolveSupport": { "properties": ["edit"] } },
        }),
    );
    let view = project.path("src/Views.tsrx");
    let text: String = (0..6)
        .map(|i| format!("export function View{i}(props) @{{\n  const t{i} = props.t{i};\n  <p>{{t{i}}}</p>\n}}\n"))
        .collect();
    client.open(&view, &text);
    let diagnostics = client.wait_diagnostics(&uri(&view));
    assert_eq!(
        codes(&diagnostics),
        ["solid/reactivity"; 6],
        "{diagnostics:?}"
    );
    let loads = |client: &mut Client| client.status()["fixLoads"].as_u64().unwrap();
    // Edits check no fix.
    let lines = text.lines().count() as u32;
    for round in 0..3 {
        client.change(
            &view,
            Some([[lines, 0], [lines, 0]]),
            &format!("// {round}\n"),
        );
        client.status();
    }
    let text = format!("{text}// 0\n// 1\n// 2\n");
    assert_eq!(loads(&mut client), 0);

    // The actions at one diagnostic: its quick fix, checked (one load), and the rule's "fix
    // all", its edit left to `codeAction/resolve`.
    let at = |client: &mut Client, range: &Value, only: Value| {
        client.request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": uri(&view) },
                "range": range,
                "context": { "diagnostics": [], "only": only },
            }),
        )
    };
    let actions = at(&mut client, &diagnostics[2]["range"], json!(null));
    let actions = actions.as_array().unwrap();
    assert_eq!(actions.len(), 2, "{actions:?}");
    assert_eq!(actions[0]["title"], "Read `props.t2` here");
    assert!(actions[0]["edit"].is_object());
    assert_eq!(
        actions[1]["title"],
        "Fix all `solid/reactivity` problems in this file"
    );
    assert!(actions[1]["edit"].is_null(), "{}", actions[1]);
    assert_eq!(loads(&mut client), 1);
    // Asked again for the same version: nothing is checked again.
    at(&mut client, &diagnostics[2]["range"], json!(null));
    assert_eq!(loads(&mut client), 1);

    // Resolved, the "fix all" checks the other five and applies the six.
    let resolved = client.request("codeAction/resolve", actions[1].clone());
    assert_eq!(loads(&mut client), 6);
    let edits = resolved["edit"]["documentChanges"][0]["edits"]
        .as_array()
        .unwrap();
    assert_eq!(edits.len(), 6);
    let fixed = apply_edits(&text, edits);
    // The file's own "fix all" (`source.fixAll.solid`): the same edit, nothing checked again.
    let all = at(
        &mut client,
        &json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } }),
        json!(["source.fixAll"]),
    );
    assert_eq!(all.as_array().unwrap().len(), 1, "{all}");
    let resolved_all = client.request("codeAction/resolve", all[0].clone());
    assert_eq!(resolved_all["edit"], resolved["edit"]);
    assert_eq!(loads(&mut client), 6);

    client.change(&view, None, &fixed);
    assert_eq!(client.take_published(), [(uri(&view), vec![])]);
    // An action listed for an older version resolves to no edit.
    let stale = client.request("codeAction/resolve", actions[1].clone());
    assert!(stale["edit"].is_null(), "{stale}");
    client.shutdown();
}

#[cfg(feature = "tsrx")]
#[test]
fn tsrx_renames_typescript_cannot_spell() {
    const VIEW: &str = "import { count } from \"./state\";\nexport function View(props: { items: string[] }) @{\n  const title = \"é\";\n  const copy = { title };\n  <div>\n    <input {title} />\n    <p>{title}{copy.title}</p>\n    <{title}>x</{title}>\n    <b {count} />\n    @for (const item of props.items) {\n      <i>{item}</i>\n    }\n  </div>\n}\n";
    let project = Project::new("rename", &[("src/state.ts", STATE), ("src/App.tsx", APP)]);
    let mut client = Client::start(
        &project.root,
        json!({}),
        &[("SOLID_LSP_NO_BACKGROUND_LOAD", "1")],
    );
    let view = project.path("src/View.tsrx");
    client.open(&view, VIEW);
    client.wait_diagnostics(&uri(&view));

    // `title` from every occurrence (UTF-16 columns after the `é`), the import `count` too.
    for (line, character) in [(2, 8), (2, 13), (3, 17), (5, 12), (6, 9), (7, 6), (7, 18)] {
        let range = prepare_rename(&mut client, &view, line, character);
        assert_eq!(
            range["start"]["line"],
            json!(line),
            "{line}:{character} {range}"
        );
        assert_eq!(
            range["end"]["character"].as_u64().unwrap()
                - range["start"]["character"].as_u64().unwrap(),
            5,
            "{line}:{character} {range}"
        );
    }
    assert!(prepare_rename(&mut client, &view, 8, 8).is_object());
    // TypeScript's: a prop, the `@for` item (no shorthand reads it), `copy.title`, a component
    // file, a `.ts` file.
    for (line, character) in [(1, 32), (9, 16), (6, 22), (3, 9)] {
        assert_eq!(
            prepare_rename(&mut client, &view, line, character),
            Value::Null,
            "{line}:{character}"
        );
    }
    let app = project.path("src/App.tsx");
    client.open(&app, APP);
    assert_eq!(prepare_rename(&mut client, &app, 0, 10), Value::Null);
    assert_eq!(rename(&mut client, &app, 0, 10, "n"), Ok(Value::Null));

    let edit = rename(&mut client, &view, 5, 13, "label").unwrap();
    let changes = &edit["documentChanges"][0];
    assert_eq!(changes["textDocument"]["uri"], json!(uri(&view)));
    let renamed = apply_edits(VIEW, changes["edits"].as_array().unwrap());
    assert_eq!(
        renamed,
        VIEW.replace("const title", "const label")
            .replace("{ title }", "{ title: label }")
            .replace("<input {title} />", "<input title={label} />")
            .replace("<p>{title}", "<p>{label}")
            .replace("<{title}>x</{title}>", "<{label}>x</{label}>"),
    );
    let edit = rename(&mut client, &view, 8, 8, "total").unwrap();
    let renamed = apply_edits(
        VIEW,
        edit["documentChanges"][0]["edits"].as_array().unwrap(),
    );
    assert!(
        renamed.starts_with("import { count as total }") && renamed.contains("<b count={total} />"),
        "{renamed}"
    );
    // A name a binding cannot take.
    let error = rename(&mut client, &view, 5, 13, "class").unwrap_err();
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("not a valid identifier"),
        "{error}"
    );

    // After an edit, the table is the new text's: one table per version.
    let before = client.status()["renameTables"].as_u64().unwrap();
    let edited = VIEW.replace("<input {title} />", "<input title={title} />");
    client.change(&view, None, &edited);
    prepare_rename(&mut client, &view, 2, 8);
    prepare_rename(&mut client, &view, 2, 8);
    assert_eq!(
        client.status()["renameTables"].as_u64().unwrap(),
        before + 1
    );
    // `title` is still read by `<{title}>`, no shorthand any more: TypeScript's.
    assert_eq!(prepare_rename(&mut client, &view, 2, 8), Value::Null);
    client.shutdown();
}

#[test]
fn imports_resolve_across_workspace_packages_and_node_modules() {
    let text = "import { total } from \"@ws/state\";\nimport { theme } from \"themes\";\nimport { Icon } from \"icons\";\nexport const App = () => <div data-class={total} data-title={theme}><Icon /></div>;\n";
    let project = Project::new(
        "monorepo",
        &[
            ("package.json", r#"{ "name": "root", "private": true }"#),
            ("apps/web/package.json", r#"{ "name": "web" }"#),
            ("apps/web/src/app.tsx", text),
            (
                "packages/state/package.json",
                r#"{ "name": "@ws/state", "exports": { ".": { "types": "./dist/index.d.ts", "import": "./dist/index.js" } } }"#,
            ),
            (
                "packages/state/src/index.ts",
                "export { count as total } from \"./signals\";\n",
            ),
            ("packages/state/src/signals.ts", STATE),
            (
                "node_modules/themes/package.json",
                r#"{ "name": "themes", "version": "1.0.0", "exports": { "solid": "./src/index.js", "default": "./dist/index.cjs" } }"#,
            ),
            (
                "node_modules/themes/src/index.js",
                "export * from \"./theme.js\";\n",
            ),
            (
                "node_modules/themes/src/theme.js",
                "import { createSignal } from \"solid-js\";\nexport const [theme, setTheme] = createSignal(\"dark\");\n",
            ),
            (
                "node_modules/icons/package.json",
                r#"{ "name": "icons", "version": "2.0.0", "module": "./index.jsx" }"#,
            ),
            (
                "node_modules/icons/index.jsx",
                "export const Icon = (props) => <svg>{props.children}</svg>;\n",
            ),
        ],
    );
    std::fs::create_dir_all(project.path("apps/web/node_modules/@ws")).unwrap();
    std::os::unix::fs::symlink(
        "../../../../packages/state",
        project.path("apps/web/node_modules/@ws/state"),
    )
    .unwrap();
    let mut client = Client::start(
        &project.root,
        json!({}),
        &[("SOLID_LSP_NO_BACKGROUND_LOAD", "1")],
    );
    let app = project.path("apps/web/src/app.tsx");
    client.open(&app, text);
    // The first diagnostics see the workspace package and the published package's modules
    // the rule's resolution steps through (read on demand, before the publication).
    let diagnostics = client.wait_diagnostics(&uri(&app));
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .unwrap()
            .contains("`total`")
    );
    assert_eq!(
        codes(&diagnostics),
        ["solid/no-accessor-as-prop", "solid/no-accessor-as-prop"]
    );
    assert_eq!(
        diagnostics[0]["relatedInformation"][0]["location"]["uri"],
        uri(&project.path("packages/state/src/signals.ts"))
    );
    assert_eq!(
        diagnostics[1]["relatedInformation"][0]["location"]["uri"],
        uri(&project.path("node_modules/themes/src/theme.js"))
    );
    let status = client.status();
    assert_eq!(status["files"], 3, "{status}");
    assert_eq!(status["packageModules"], 2, "{status}");

    let found = hover(&mut client, &app, 0, 10);
    assert!(found.contains("`total`: **signal**"), "{found}");
    assert!(found.contains("Exported as `count`"), "{found}");
    assert!(found.contains("packages/state/src/index.ts"), "{found}");
    let found = hover(&mut client, &app, 1, 10);
    assert!(found.contains("`theme`: **signal**"), "{found}");
    assert!(found.contains("(export *)"), "{found}");
    // `Icon` is no attribute value: no rule needed its module, which the hover reads.
    let found = hover(&mut client, &app, 2, 10);
    assert!(found.contains("`Icon`: **component**"), "{found}");
    assert_eq!(client.status()["packageModules"], 3);

    // The workspace package's manifest changes: its importers resolve again.
    project.write(
        "packages/state/package.json",
        r#"{ "name": "@ws/state", "exports": { ".": "./dist/signals.js" } }"#,
    );
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("packages/state/package.json")), "type": 2 }] }),
    );
    // `total` is no export of `signals.ts`: one diagnostic left.
    let diagnostics = client.wait_diagnostics(&uri(&app));
    assert_eq!(codes(&diagnostics), ["solid/no-accessor-as-prop"]);
    client.shutdown();
}

/// The persistent cache: a session started over a warm cache publishes what a session without
/// it publishes, after files changed on disk between the sessions (one of the same size with
/// its modification time put back), takes the unchanged files' results from the cache without
/// reading them, and publishes an open document's unsaved text over a file it did not read.
#[test]
fn a_warm_cache_publishes_what_a_cold_start_publishes() {
    let project = app();
    let cache = project.path(".cache-dir");
    let cache_env = cache.to_string_lossy().into_owned();
    // Files are trusted by their metadata once a tick old (not 5 s).
    let env = [
        ("SOLID_CHECK_CACHE_DIR", cache_env.as_str()),
        ("SOLID_CHECK_CACHE_RACY_MS", "0"),
    ];
    let tick = || std::thread::sleep(std::time::Duration::from_millis(30));
    tick();
    // Waits for the background load (a batch load: through the cache), then opens every file
    // (with an unsaved text for some); each one's diagnostics and the server's status.
    let session = |options: Value, unsaved: &[(&str, &str)]| {
        let mut client = Client::start(&project.root, options, &env);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while client.status()["backgroundLoaded"] != json!(true) {
            assert!(std::time::Instant::now() < deadline, "background load");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let status = client.status();
        let mut all = Vec::new();
        for path in [
            "src/state.ts",
            "src/App.tsx",
            "src/Other.tsx",
            "src/List.tsx",
        ] {
            let text = unsaved
                .iter()
                .find(|(unsaved, _)| *unsaved == path)
                .map_or_else(|| project.read(path), |(_, text)| (*text).to_owned());
            let path = project.path(path);
            client.open(&path, &text);
            all.push(client.wait_diagnostics(&uri(&path)));
        }
        client.shutdown();
        (all, status)
    };
    let (cold, off) = session(json!({ "cache": false }), &[]);
    assert!(off["cache"].is_null(), "{off}");
    assert_eq!(codes(&cold[1]), ["solid/no-accessor-as-prop"]);
    let (first, status) = session(json!({}), &[]);
    assert_eq!(first, cold);
    assert_eq!(status["backgroundUnread"], 0, "{status}");
    assert!(cache.is_dir(), "written at exit");
    // Every file of the background load from the cache, none read.
    let (warm, status) = session(json!({}), &[]);
    assert_eq!(warm, cold);
    assert_eq!(status["cache"]["hits"], 4, "{status}");
    assert_eq!(status["cache"]["misses"], 0, "{status}");
    assert_eq!(status["backgroundUnread"], 4, "{status}");

    // An unsaved buffer over a file the background load did not read: its text is the editor's.
    let unsaved = [(
        "src/Other.tsx",
        "export function Other(props) {\n  return <p>{props.a}</p>;\n}\n",
    )];
    let (cold, _) = session(json!({ "cache": false }), &unsaved);
    assert!(codes(&cold[2]).is_empty(), "{cold:?}");
    let (warm, status) = session(json!({}), &unsaved);
    assert_eq!(warm, cold);
    assert_eq!(status["backgroundUnread"], 4, "{status}");

    // Changed on disk between sessions: the state is no longer a signal; the list is edited to
    // a text of the same size, its modification time put back.
    project.write("src/state.ts", "export const count = 1;\n");
    let list = project.path("src/List.tsx");
    let modified = std::fs::metadata(&list).unwrap().modified().unwrap();
    project.write("src/List.tsx", &LIST.replace("props.rows", "props.cols"));
    std::fs::File::options()
        .write(true)
        .open(&list)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    tick();
    let (cold, _) = session(json!({ "cache": false }), &[]);
    assert!(codes(&cold[1]).is_empty(), "{cold:?}");
    let (warm, status) = session(json!({}), &[]);
    assert_eq!(warm, cold);
    assert_eq!(status["cache"]["misses"], 2, "{status}");
    assert_eq!(status["backgroundUnread"], 2, "{status}");

    // Workspace diagnostics over files the background load did not read: positions from their
    // texts, read to publish.
    let published = |options: Value| {
        let mut client = Client::start(&project.root, options, &env);
        let mut seen = std::collections::BTreeMap::new();
        let deadline = std::time::Instant::now() + support::TIMEOUT;
        while seen.len() < 2 {
            assert!(std::time::Instant::now() < deadline, "{seen:?}");
            for (uri, diagnostics) in client.take_published() {
                seen.insert(uri, diagnostics);
            }
        }
        // Everything the load published (a request is answered after the pending flush).
        while client.status()["backgroundLoaded"] != json!(true) {
            assert!(std::time::Instant::now() < deadline, "background load");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let status = client.status();
        for (uri, diagnostics) in client.take_published() {
            seen.insert(uri, diagnostics);
        }
        client.shutdown();
        (seen, status)
    };
    let (cold, _) = published(json!({ "cache": false, "diagnostics": { "workspace": true } }));
    let (warm, status) = published(json!({ "diagnostics": { "workspace": true } }));
    assert_eq!(warm, cold);
    assert_eq!(status["backgroundUnread"], 4, "{status}");
}

/// A project whose rule asks the type layer (D12): a custom primitive's accessor set bare as an
/// attribute, with a minimal `solid-js` type package for its alias.
fn typed() -> Project {
    Project::new(
        "typed",
        &[
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "strict": true, "jsx": "preserve", "module": "esnext", "moduleResolution": "bundler", "noEmit": true }, "include": ["src"] }"#,
            ),
            (
                "node_modules/solid-js/package.json",
                r#"{ "name": "solid-js", "version": "2.0.0", "types": "./index.d.ts" }"#,
            ),
            (
                "node_modules/solid-js/index.d.ts",
                "export type Accessor<T> = () => T;\nexport declare function createSignal<T>(value: T): [Accessor<T>, (value: T) => T];\n",
            ),
            (
                "src/counter.ts",
                "import { createSignal, type Accessor } from 'solid-js';\nexport function useCounter(): Accessor<number> { const [c] = createSignal(0); return c; }\n",
            ),
            ("src/view.tsx", TYPED_VIEW),
        ],
    )
}

const TYPED_VIEW: &str = "import { useCounter } from './counter';\nexport function View() {\n  const count = useCounter();\n  return <div data-title={count} />;\n}\n";

/// Waits until no type pass is wanted, due or in flight.
#[cfg(feature = "types")]
fn wait_typed(client: &mut Client) -> Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let status = client.status();
        let types = &status["types"];
        if types["wanted"] == false && types["inFlight"] == false {
            return status;
        }
        assert!(std::time::Instant::now() < deadline, "{status}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(feature = "types")]
#[test]
fn type_refined_diagnostics_follow_the_fast_ones() {
    let project = typed();
    let mut client = Client::start(&project.root, json!({ "cache": false }), &[]);
    let view = project.path("src/view.tsx");
    client.open(&view, TYPED_VIEW);
    // The compiler's facts first: they cannot tell `count` is an accessor.
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&view))),
        Vec::<String>::new()
    );
    // Then the type pass: proven, with the `count()` fix.
    let refined = client.wait_diagnostics(&uri(&view));
    assert_eq!(codes(&refined), ["solid/no-accessor-as-prop"]);
    let status = wait_typed(&mut client);
    assert_eq!(status["types"]["started"], true, "{status}");
    assert!(status["types"]["firstRefinedMs"].is_number(), "{status}");

    // A line added above: the typed result is carried with the text, never dropped while the
    // pass runs again (no publication without it).
    client.change(&view, Some([[0, 0], [0, 0]]), "// note\n");
    wait_typed(&mut client);
    let published = client.take_published();
    assert!(!published.is_empty());
    for (_, diagnostics) in &published {
        assert_eq!(
            codes(diagnostics),
            ["solid/no-accessor-as-prop"],
            "{published:?}"
        );
    }
    assert_eq!(published.last().unwrap().1[0]["range"]["start"]["line"], 4);

    // Turned off: back to the facts.
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "solid": { "types": false, "cache": false } } }),
    );
    let status = client.status();
    assert_eq!(status["types"]["enabled"], false);
    let published = client.take_published();
    assert_eq!(
        published.last().map(|(_, d)| codes(d)),
        Some(vec![]),
        "{published:?}"
    );
    client.shutdown();
}

/// A watched config edit asks the type layer again (fable-pr50 E2) and publishes what it
/// answers, also an answer equal to the facts' result (E1): an untyped `this` in a server
/// function is reported unless TypeScript rejects it (TS2683 under `noImplicitThis`), which
/// `strict` decides, in both directions and twice. The edited file is `tsconfig.json` itself,
/// or an `extends` base of another name (fable2-pr50 E2b: `base.json`, `config/strict.json`).
#[cfg(feature = "types")]
#[test]
fn a_watched_config_edit_asks_again() {
    let options =
        |strict: bool| format!(r#""compilerOptions": {{ "strict": {strict}, "noEmit": true }}"#);
    const SERVER: &str =
        "export function f() { return async () => { \"use server\"; return this.x; }; }\n";
    for (name, base) in [
        ("typed-config-edit", None),
        ("typed-config-base", Some(("base.json", "./base.json"))),
        (
            "typed-config-nested-base",
            Some(("config/strict.json", "./config/strict.json")),
        ),
    ] {
        let (edited, write): (&str, Box<dyn Fn(bool) -> String>) = match base {
            None => (
                "tsconfig.json",
                Box::new(move |strict| format!(r#"{{ {}, "include": ["src"] }}"#, options(strict))),
            ),
            Some((path, _)) => (
                path,
                Box::new(move |strict| format!("{{ {} }}", options(strict))),
            ),
        };
        let mut files = vec![
            ("src/server.ts".to_owned(), SERVER.to_owned()),
            // The project says its server-function pass runs: without it the rule is silent (#88).
            (
                "solid-check.json".to_owned(),
                r#"{ "serverDirective": "use server" }"#.to_owned(),
            ),
        ];
        files.push((edited.to_owned(), write(true)));
        if let Some((_, extends)) = base {
            files.push((
                "tsconfig.json".to_owned(),
                format!(r#"{{ "extends": "{extends}", "include": ["src"] }}"#),
            ));
        }
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let project = Project::new(name, &files);
        let mut client = Client::start(&project.root, json!({ "cache": false }), &[]);
        let server = project.path("src/server.ts");
        client.open(&server, SERVER);
        wait_typed(&mut client);
        let last = |published: &[(String, Vec<Value>)]| {
            published
                .iter()
                .rev()
                .find(|(path, _)| *path == uri(&server))
                .map(|(_, diagnostics)| codes(diagnostics))
        };
        assert_eq!(last(&client.take_published()), Some(vec![]), "{name}");
        for strict in [false, true, false, true] {
            project.write(edited, &write(strict));
            client.notify(
                "workspace/didChangeWatchedFiles",
                json!({ "changes": [{ "uri": uri(&project.path(edited)), "type": 2 }] }),
            );
            wait_typed(&mut client);
            let expected: Vec<String> = if strict {
                vec![]
            } else {
                vec!["solid/no-invalid-server-capture".to_owned()]
            };
            let published = client.take_published();
            assert_eq!(
                last(&published),
                Some(expected),
                "{name}, strict {strict}: {published:?}"
            );
        }
        client.shutdown();
    }
}

/// `typed()` with a second file asking the type layer, `src/other.tsx`.
#[cfg(feature = "types")]
fn typed_two() -> Project {
    let project = typed();
    project.write("src/other.tsx", TYPED_OTHER);
    project
}

#[cfg(feature = "types")]
const TYPED_OTHER: &str = "import { useCounter } from './counter';\nexport function Other() {\n  const total = useCounter();\n  return <span data-total={total} />;\n}\n";

/// The published diagnostics' codes per publication, in order, for `path`.
#[cfg(feature = "types")]
fn publications(published: &[(String, Vec<Value>)], path: &std::path::Path) -> Vec<Vec<String>> {
    published
        .iter()
        .filter(|(published, _)| *published == uri(path))
        .map(|(_, diagnostics)| codes(diagnostics))
        .collect()
}

#[cfg(feature = "types")]
#[test]
fn open_documents_are_typed_before_the_workspace() {
    let project = typed_two();
    let mut client = Client::start(
        &project.root,
        json!({ "cache": false, "diagnostics": { "workspace": true } }),
        &[],
    );
    let view = project.path("src/view.tsx");
    let other = project.path("src/other.tsx");
    client.open(&view, TYPED_VIEW);
    client.wait_loaded();
    let status = wait_typed(&mut client);
    let types = &status["types"];
    // The first batch asked the open document alone; the other file came in a background
    // batch after it.
    assert_eq!(
        types["firstBatch"],
        json!([view.to_string_lossy()]),
        "{status}"
    );
    assert_eq!(types["files"], 2, "{status}");
    assert!(types["backgroundBatches"].as_u64() >= Some(1), "{status}");
    assert_eq!(types["background"], 0, "{status}");
    let published = client.take_published();
    let refined = ["solid/no-accessor-as-prop".to_owned()];
    assert_eq!(
        publications(&published, &view).last().map(Vec::as_slice),
        Some(&refined[..]),
        "{published:?}"
    );
    assert_eq!(
        publications(&published, &other).last().map(Vec::as_slice),
        Some(&refined[..]),
        "{published:?}"
    );
    // The open document's refined diagnostics were published before the other file's.
    let position = |path: &std::path::Path| {
        published
            .iter()
            .position(|(published, diagnostics)| {
                *published == uri(path) && codes(diagnostics) == refined
            })
            .unwrap()
    };
    assert!(position(&view) < position(&other), "{published:?}");

    // The hook's declaration changes (no longer Solid's accessor): the open document asks
    // first, and the batch carrying the change leaves the other file's stale answers without
    // a declaration to compare against; it asks again in the background, not skipped.
    let counter = project.path("src/counter.ts");
    let source = project.read("src/counter.ts");
    client.open(&counter, &source);
    wait_typed(&mut client);
    client.take_published();
    client.change(
        &counter,
        None,
        &source.replace("Accessor<number>", "() => number"),
    );
    let status = wait_typed(&mut client);
    assert_eq!(status["types"]["background"], 0, "{status}");
    let published = client.take_published();
    for path in [&view, &other] {
        assert_eq!(
            publications(&published, path).last().cloned(),
            Some(vec![]),
            "{published:?}"
        );
    }
    client.shutdown();
}

/// `typed()` with the hook behind a `tsconfig` `paths` alias (an import lazy resolution
/// defers) and a relative import below it, and a second file asking the type layer.
#[cfg(feature = "types")]
fn typed_aliased() -> Project {
    let project = typed_two();
    project.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "strict": true, "jsx": "preserve", "module": "esnext", "moduleResolution": "bundler", "noEmit": true, "paths": { "@lib/*": ["./lib/*"] } }, "include": ["src", "lib"] }"#,
    );
    project.write(
        "lib/signal.ts",
        "import { createSignal, type Accessor } from 'solid-js';\nexport function signal(): Accessor<number> { const [c] = createSignal(0); return c; }\n",
    );
    project.write(
        "lib/counter.ts",
        "import { signal } from './signal';\nexport function useCounter() { return signal(); }\n",
    );
    project.write(
        "src/view.tsx",
        &TYPED_VIEW.replace("./counter", "@lib/counter"),
    );
    project
}

/// During a background load slower than the open document's type batch, the document's
/// closure (through the deferred alias and the relative import below it) is loaded ahead and
/// its type-refined diagnostics published before the load ends; the files the load brings
/// later leave its answers as they are (it is not asked again), and the end result is the one
/// a whole store gives.
#[cfg(feature = "types")]
#[test]
fn open_documents_are_typed_during_the_background_load() {
    let project = typed_aliased();
    let view = project.path("src/view.tsx");
    let text = project.read("src/view.tsx");
    let refined = vec!["solid/no-accessor-as-prop".to_owned()];
    let mut client = Client::start(
        &project.root,
        json!({ "cache": false }),
        &[("SOLID_LSP_BACKGROUND_DELAY_MS", "1500")],
    );
    client.open(&view, &text);
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&view))),
        Vec::<String>::new()
    );
    assert_eq!(codes(&client.wait_diagnostics(&uri(&view))), refined);
    let status = client.status();
    assert!(status["backgroundMs"].is_null(), "{status}");
    assert_eq!(
        status["types"]["firstBatch"],
        json!([view.to_string_lossy()]),
        "{status}"
    );
    client.wait_loaded();
    let status = wait_typed(&mut client);
    // Asked once: the load's files did not reset its answers.
    assert_eq!(status["types"]["files"], 1, "{status}");
    let published = client.take_published();
    assert!(
        publications(&published, &view)
            .iter()
            .all(|codes| *codes == refined),
        "{published:?}"
    );
    client.shutdown();

    // A whole store first (no delay): the same.
    let mut client = Client::start(&project.root, json!({ "cache": false }), &[]);
    client.open(&view, &text);
    client.wait_loaded();
    wait_typed(&mut client);
    let published = client.take_published();
    assert_eq!(
        publications(&published, &view).last(),
        Some(&refined),
        "{published:?}"
    );
    client.shutdown();
}

/// A `.tsrx` document in a project whose `tsconfig` maps `.tsrx` (`contentMappers`, the mapper
/// package's manifest installed): its questions go through the content mapper the type layer
/// serves in process, and its custom primitive's accessor is proven as in the `.tsx`.
#[cfg(all(feature = "types", feature = "tsrx"))]
#[test]
fn tsrx_documents_are_typed_through_the_content_mapper() {
    let project = typed();
    project.write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "strict": true, "jsx": "preserve", "module": "esnext", "moduleResolution": "bundler", "noEmit": true }, "contentMappers": [{ "package": "@yumemi-thomas/solid-toolchain-tsrx-mapper", "extensions": [".tsrx"] }], "include": ["src"] }"#,
    );
    project.write(
        "node_modules/@yumemi-thomas/solid-toolchain-tsrx-mapper/package.json",
        r#"{ "name": "@yumemi-thomas/solid-toolchain-tsrx-mapper", "version": "0.0.5", "typescript": { "contentMapper": { "exec": ["./bin/solid-tsrx-mapper"] } } }"#,
    );
    let text = "import { useCounter } from './counter';\nexport function View() @{\n  const count = useCounter();\n  <div data-title={count} />\n}\n";
    project.write("src/View.tsrx", text);
    let view = project.path("src/View.tsrx");
    let mut client = Client::start(&project.root, json!({ "cache": false }), &[]);
    client.open(&view, text);
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&view))),
        Vec::<String>::new()
    );
    let refined = client.wait_diagnostics(&uri(&view));
    assert_eq!(codes(&refined), ["solid/no-accessor-as-prop"]);
    assert_eq!(refined[0]["range"]["start"]["line"], 3, "{refined:?}");
    let status = wait_typed(&mut client);
    assert_eq!(status["types"]["files"], 1, "{status}");
    client.shutdown();
}

#[cfg(feature = "types")]
#[test]
fn a_closed_file_is_typed_when_opened() {
    let project = typed_two();
    let mut client = Client::start(&project.root, json!({ "cache": false }), &[]);
    let view = project.path("src/view.tsx");
    let other = project.path("src/other.tsx");
    client.open(&view, TYPED_VIEW);
    client.wait_loaded();
    let status = wait_typed(&mut client);
    // Only the open document was asked: the other file's diagnostics are not published.
    assert_eq!(status["types"]["files"], 1, "{status}");
    assert_eq!(status["types"]["background"], 1, "{status}");
    assert_eq!(status["types"]["backgroundBatches"], 0, "{status}");
    let published = client.take_published();
    assert!(publications(&published, &other).is_empty(), "{published:?}");

    // Opened: asked, and its refined diagnostic published.
    client.open(&other, TYPED_OTHER);
    let status = wait_typed(&mut client);
    assert_eq!(status["types"]["files"], 2, "{status}");
    assert_eq!(status["types"]["background"], 0, "{status}");
    let published = client.take_published();
    assert_eq!(
        publications(&published, &other).last().cloned(),
        Some(vec!["solid/no-accessor-as-prop".to_owned()]),
        "{published:?}"
    );
    client.shutdown();
}

#[test]
fn types_off_publishes_the_facts_only() {
    let project = typed();
    let mut client = Client::start(
        &project.root,
        json!({ "types": false, "cache": false }),
        &[],
    );
    let view = project.path("src/view.tsx");
    client.open(&view, TYPED_VIEW);
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&view))),
        Vec::<String>::new()
    );
    let status = client.status();
    assert_eq!(status["types"]["enabled"], false);
    assert_eq!(status["types"]["passes"], 0);
    client.shutdown();
}

/// rev4-pr38 L2: a client that registers no file watcher (no `didChangeWatchedFiles`
/// `dynamicRegistration`) never reports a config edit, so the server observes nothing: a
/// JavaScript file's coverage is unknown, never proven unchecked.
#[test]
fn coverage_is_unknown_without_watchers() {
    const UNASSIGNED: &str = "let n;\nexport const f = () => n;\n";
    let project = Project::new(
        "coverage-no-watchers",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true }, "include": ["src"] }"#,
            ),
            ("src/a.js", UNASSIGNED),
        ],
    );
    let mut client = Client::start_capabilities(
        &project.root,
        json!({}),
        &[],
        json!({ "publishDiagnostics": { "relatedInformation": true } }),
        json!({ "workspaceEdit": { "documentChanges": true } }),
    );
    let a = project.path("src/a.js");
    client.open(&a, UNASSIGNED);
    assert!(codes(&client.wait_diagnostics(&uri(&a))).is_empty());
    client.shutdown();
}

/// The coverage fact follows the configs it reads (rev-pr38 U10, U9): an edit of a file a
/// config extends under another name (`base.json`, watched through `**/*.json`), and a config
/// created after the start. `solid/no-unassigned-vars` reports only where TypeScript is known not
/// to check the file.
#[test]
fn coverage_follows_extended_and_created_configs() {
    const UNASSIGNED: &str = "let n;\nexport const f = () => n;\n";
    let project = Project::new(
        "coverage-configs",
        &[
            // A repository: with no config checking JavaScript, the search proves unchecked.
            (".git/HEAD", "ref: refs/heads/main\n"),
            (
                "tsconfig.json",
                r#"{ "extends": "./base.json", "include": ["src"] }"#,
            ),
            ("base.json", r#"{ "compilerOptions": { "allowJs": true } }"#),
            ("src/a.js", UNASSIGNED),
        ],
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let a = project.path("src/a.js");
    client.open(&a, UNASSIGNED);
    assert_eq!(
        codes(&client.wait_diagnostics(&uri(&a))),
        ["solid/no-unassigned-vars"]
    );
    client.wait_loaded();
    client.take_published();
    let watched = |client: &mut Client, path: &std::path::Path, kind: u32| {
        client.notify(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": uri(path), "type": kind }] }),
        );
    };
    // `base.json` turns `checkJs` on.
    project.write("base.json", r#"{ "compilerOptions": { "checkJs": true } }"#);
    watched(&mut client, &project.path("base.json"), 2);
    assert_eq!(client.take_published(), [(uri(&a), vec![])]);
    // And off again.
    project.write("base.json", r#"{ "compilerOptions": { "allowJs": true } }"#);
    watched(&mut client, &project.path("base.json"), 2);
    let published = client.take_published();
    assert_eq!(published.len(), 1, "{published:?}");
    assert_eq!(codes(&published[0].1), ["solid/no-unassigned-vars"]);
    // A config created after the start.
    project.write(
        "tsconfig.lib.json",
        r#"{ "compilerOptions": { "checkJs": true }, "include": ["src"] }"#,
    );
    watched(&mut client, &project.path("tsconfig.lib.json"), 1);
    assert_eq!(client.take_published(), [(uri(&a), vec![])]);
    // Removed, then a config of any name (`tsc -p project.json`) created (rev2-pr38): the
    // coverage is decided again on the event of a JSON file that names an option.
    std::fs::remove_file(project.path("tsconfig.lib.json")).unwrap();
    watched(&mut client, &project.path("tsconfig.lib.json"), 3);
    let published = client.take_published();
    assert_eq!(published.len(), 1, "{published:?}");
    assert_eq!(codes(&published[0].1), ["solid/no-unassigned-vars"]);
    project.write(
        "project.json",
        r#"{ "compilerOptions": { "checkJs": true }, "include": ["src"] }"#,
    );
    watched(&mut client, &project.path("project.json"), 1);
    assert_eq!(client.take_published(), [(uri(&a), vec![])]);
    client.shutdown();
}

/// sol-pr32 3: a JavaScript file no `tsconfig.json`/`jsconfig.json` holds is in the editor's
/// inferred TypeScript project, whose `checkJs` is an editor setting no file holds (VS Code's
/// `js/ts.implicitProjectConfig.checkJs`). With it on, TypeScript reports TS2305 at the 1.x
/// import and TS2322 at `classList` (recorded from `typescript@6.0.3`'s `tsserver`), so the
/// server must not report the same tokens. Not told: unknown, silent. Told off (the
/// `typescript.inferredCheckJs` setting, or the editor's own section synchronized beside
/// `solid`): reported. A file a `jsconfig.json` holds is that project's whatever the editor
/// infers.
#[test]
fn an_editors_inferred_check_js_decides_a_loose_javascript_file() {
    const ENTRY: &str = "import { equalFn } from \"solid-js\";\nexport const eq = equalFn;\nexport const v = <div classList={{ a: true }} />;\n";
    const REPORTS: [&str; 2] = ["solid/removed-api", "solid/removed-api"];
    let project = Project::new(
        "inferred-check-js",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("package.json", r#"{ "type": "module" }"#),
            (
                "solid-check.json",
                r#"{ "extends": "solid/v2", "render": { "generate": "dom" } }"#,
            ),
            (
                "node_modules/solid-js/package.json",
                r#"{ "name": "solid-js", "version": "2.0.4", "type": "module", "exports": { ".": "./index.js" } }"#,
            ),
            (
                "node_modules/solid-js/index.js",
                "export const isEqual = (a, b) => a === b;\n",
            ),
            ("entry.jsx", ENTRY),
            ("held/jsconfig.json", r#"{ "include": ["."] }"#),
            ("held/entry.jsx", ENTRY),
        ],
    );
    let (loose, held) = (project.path("entry.jsx"), project.path("held/entry.jsx"));
    // The editor said nothing.
    let mut client = Client::start(&project.root, json!({}), &[]);
    client.open(&loose, ENTRY);
    client.open(&held, ENTRY);
    assert!(codes(&client.wait_diagnostics(&uri(&loose))).is_empty());
    assert_eq!(codes(&client.wait_diagnostics(&uri(&held))), REPORTS);
    client.wait_loaded();
    client.take_published();
    // It says its inferred project does not check JavaScript (VS Code's default).
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "solid": {}, "js/ts": { "implicitProjectConfig": { "checkJs": false } } } }),
    );
    let published = client.take_published();
    let of = |published: &[(String, Vec<Value>)], path: &std::path::Path| {
        published
            .iter()
            .rev()
            .find(|(file, _)| *file == uri(path))
            .map(|(_, diagnostics)| codes(diagnostics))
    };
    assert_eq!(
        of(&published, &loose).as_deref(),
        Some(&REPORTS.map(String::from)[..])
    );
    // It checks JavaScript: TypeScript's to report.
    client.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "solid": {}, "js/ts": { "implicitProjectConfig": { "checkJs": true } } } }),
    );
    let published = client.take_published();
    assert_eq!(of(&published, &loose).as_deref(), Some(&[][..]));
    // The file a `jsconfig.json` holds never moved.
    assert!(of(&published, &held).is_none_or(|codes| codes == REPORTS));
    client.shutdown();
    // The server's own setting, from the start; the older editor section turns it on too.
    for (options, reports) in [
        (json!({ "typescript": { "inferredCheckJs": false } }), 2),
        (json!({ "typescript": { "inferredCheckJs": true } }), 0),
        (
            json!({ "solid": {}, "javascript": { "implicitProjectConfig": { "checkJs": true } }, "js/ts": { "implicitProjectConfig": { "checkJs": false } } }),
            0,
        ),
    ] {
        let mut client = Client::start(&project.root, options.clone(), &[]);
        client.open(&loose, ENTRY);
        assert_eq!(
            client.wait_diagnostics(&uri(&loose)).len(),
            reports,
            "{options}"
        );
        client.shutdown();
    }
}

/// The build fact in the editor (opus-pr139 B2, `pd`): an edit that moves which build loads
/// another open file (`main.js` stops using `h.js`'s import, so no build is proven to load
/// `h.js`) republishes that file, though its text and its own edges did not change.
#[test]
fn an_edit_republishes_a_file_whose_build_moved() {
    const EFFECT: &str = "solid/no-single-arg-create-effect";
    let used = "// @ts-nocheck\nimport { h } from './h.js';\nh();\n";
    let helper = "// @ts-nocheck\nimport { createEffect } from 'solid-js';\nexport function h() {}\ncreateEffect(() => 0);\n";
    let project = Project::new(
        "build-fact",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            (
                "package.json",
                r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
            ),
            ("vite.config.js", "export default {};\n"),
            (
                "index.html",
                r#"<script type="module" src="/src/main.js"></script>"#,
            ),
            ("src/main.js", used),
            ("src/h.js", helper),
        ],
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let (main, h) = (project.path("src/main.js"), project.path("src/h.js"));
    client.open(&main, used);
    client.open(&h, helper);
    client.wait_loaded();
    // Settled once the whole project is loaded: `h.js` is the client build's.
    let published = client.take_published();
    let reported = |published: &[(String, Vec<Value>)]| {
        published
            .iter()
            .rev()
            .find(|(at, _)| *at == uri(&h))
            .map(|(_, diagnostics)| codes(diagnostics).contains(&EFFECT.to_owned()))
    };
    assert_eq!(reported(&published), Some(true), "{published:#?}");
    // The only use goes: `h.js` is published again, without the report.
    client.change(
        &main,
        None,
        "// @ts-nocheck\nimport { h } from './h.js';\nvoid 0;\n",
    );
    let published = client.take_published();
    assert_eq!(reported(&published), Some(false), "{published:#?}");
    // And back.
    client.change(&main, None, used);
    let published = client.take_published();
    assert_eq!(reported(&published), Some(true), "{published:#?}");
    client.shutdown();
}

/// The build fact in the editor (opus-pr139-fix C3, `r-watch`): an `index.html` edited on disk,
/// and a public file created that shadows the page's script, republish the files whose answer
/// moved. The server watches `*.html` for it.
#[test]
fn a_page_or_public_file_change_republishes() {
    const EFFECT: &str = "solid/no-single-arg-create-effect";
    let probe =
        "// @ts-nocheck\nimport { createEffect } from 'solid-js';\ncreateEffect(() => 0);\n";
    let project = Project::new(
        "build-page",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            (
                "package.json",
                r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
            ),
            ("vite.config.js", "export default {};\n"),
            (
                "index.html",
                r#"<script type="module" src="/src/main.js"></script>"#,
            ),
            ("src/main.js", probe),
            ("src/other.js", probe),
        ],
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let (main, other) = (project.path("src/main.js"), project.path("src/other.js"));
    client.open(&main, probe);
    client.open(&other, probe);
    client.wait_loaded();
    let reported = |published: &[(String, Vec<Value>)], file: &std::path::Path| {
        published
            .iter()
            .rev()
            .find(|(at, _)| *at == uri(file))
            .map(|(_, diagnostics)| codes(diagnostics).contains(&EFFECT.to_owned()))
    };
    let published = client.take_published();
    assert_eq!(reported(&published, &main), Some(true), "{published:#?}");
    // The page now loads `other.js`.
    project.write(
        "index.html",
        r#"<script type="module" src="/src/other.js"></script>"#,
    );
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("index.html")), "type": 2 }] }),
    );
    let published = client.take_published();
    assert_eq!(reported(&published, &main), Some(false), "{published:#?}");
    assert_eq!(reported(&published, &other), Some(true), "{published:#?}");
    // A public file now shadows `/src/other.js`.
    project.write("public/src/other.js", "console.log(1);\n");
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("public/src/other.js")), "type": 1 }] }),
    );
    let published = client.take_published();
    assert_eq!(reported(&published, &other), Some(false), "{published:#?}");
    client.shutdown();
}

/// A rule's options changed in `solid-check.json` (`solid/self-closing-comp`'s `html`): the
/// checks differ, so the file is checked again (the reload's comparison covers every rule's
/// options).
#[test]
fn a_rule_s_options_changed_check_again() {
    const RULE: &str = "solid/self-closing-comp";
    let app = "export const A = () => <div></div>;\n";
    let config =
        |html: &str| format!(r#"{{ "rules": {{ "{RULE}": ["warn", {{ "html": "{html}" }}] }} }}"#);
    let all = config("all");
    let project = Project::new(
        "rule-options",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("solid-check.json", all.as_str()),
            ("src/App.jsx", app),
        ],
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let file = project.path("src/App.jsx");
    client.open(&file, app);
    client.wait_loaded();
    let reported = |published: &[(String, Vec<Value>)]| {
        published
            .iter()
            .rev()
            .find(|(at, _)| *at == uri(&file))
            .map(|(_, diagnostics)| codes(diagnostics).contains(&RULE.to_owned()))
    };
    let published = client.take_published();
    assert_eq!(reported(&published), Some(true), "{published:#?}");
    // Only the rule's options change: the checks differ, so every file is checked again.
    project.write("solid-check.json", &config("none"));
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("solid-check.json")), "type": 2 }] }),
    );
    let published = client.take_published();
    assert_eq!(reported(&published), Some(false), "{published:#?}");
    client.shutdown();
}

/// H1 in the editor: the root's Vite config attests what Solid's plugin compiles
/// (`solid/style-prop` needs the output mode), and a second Vite config created anywhere in
/// the workspace withdraws it (another app may compile the same modules otherwise), as removing
/// it brings it back.
#[test]
fn a_second_vite_app_withdraws_what_the_root_s_config_proves() {
    const STYLE: &str = "solid/style-prop";
    let app = "// @ts-nocheck\nexport const A = () => <div style=\"color: red\" />;\n";
    let project = Project::new(
        "vite-attests",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("package.json", r#"{ "type": "module" }"#),
            (
                "node_modules/@solidjs/vite-plugin/package.json",
                r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
            ),
            (
                "vite.config.js",
                "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };\n",
            ),
            ("src/App.jsx", app),
        ],
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let file = project.path("src/App.jsx");
    client.open(&file, app);
    client.wait_loaded();
    let reported = |published: &[(String, Vec<Value>)]| {
        published
            .iter()
            .rev()
            .find(|(at, _)| *at == uri(&file))
            .map(|(_, diagnostics)| codes(diagnostics).contains(&STYLE.to_owned()))
    };
    let published = client.take_published();
    assert_eq!(reported(&published), Some(true), "{published:#?}");
    project.write("web/vite.config.ts", "export default {};\n");
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("web/vite.config.ts")), "type": 1 }] }),
    );
    let published = client.take_published();
    assert_eq!(reported(&published), Some(false), "{published:#?}");
    std::fs::remove_file(project.path("web/vite.config.ts")).unwrap();
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("web/vite.config.ts")), "type": 3 }] }),
    );
    let published = client.take_published();
    assert_eq!(reported(&published), Some(true), "{published:#?}");
    client.shutdown();
}

/// H1: a folder created or moved in is one event (a client's `**/*` watcher), and its contents
/// may never be reported (inotify misses what was written in a new directory before it watched
/// it): the server reads the folder. A second app's config deep in it withdraws what the root's
/// config proves; the folder removed (one event again) brings the root's back.
#[test]
fn a_folder_created_with_a_second_vite_app_withdraws_the_root_s() {
    const STYLE: &str = "solid/style-prop";
    let app = "// @ts-nocheck\nexport const A = () => <div style=\"color: red\" />;\n";
    let project = Project::new(
        "vite-attests-folder",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("package.json", r#"{ "type": "module" }"#),
            (
                "node_modules/@solidjs/vite-plugin/package.json",
                r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
            ),
            (
                "vite.config.js",
                "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };\n",
            ),
            ("src/App.jsx", app),
        ],
    );
    let mut client = Client::start(&project.root, json!({}), &[]);
    let file = project.path("src/App.jsx");
    client.open(&file, app);
    client.wait_loaded();
    let reported = |published: &[(String, Vec<Value>)], file: &std::path::Path| {
        published
            .iter()
            .rev()
            .find(|(at, _)| *at == uri(file))
            .map(|(_, diagnostics)| codes(diagnostics).contains(&STYLE.to_owned()))
    };
    let published = client.take_published();
    assert_eq!(reported(&published, &file), Some(true), "{published:#?}");
    // `mkdir -p web/app`, then the config: only the folder is reported.
    project.write("web/app/vite.config.ts", "export default {};\n");
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("web")), "type": 1 }] }),
    );
    let published = client.take_published();
    assert_eq!(reported(&published, &file), Some(false), "{published:#?}");
    std::fs::remove_dir_all(project.path("web")).unwrap();
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&project.path("web")), "type": 3 }] }),
    );
    let published = client.take_published();
    assert_eq!(reported(&published, &file), Some(true), "{published:#?}");
    client.shutdown();
}

/// H1, B2: two workspace folders, two Vite apps whose configs differ. The first folder's
/// config (the one read) proves its own modules' compile and nothing of the second's: there a
/// class with three outcomes stays silent (its build, `effectWrapper: false`, writes it once),
/// while the first folder's copy (bound in an effect, nothing hydrating) is reported.
#[test]
fn a_workspace_folder_s_vite_config_holds_only_there() {
    const CLASS: &str = "solid/prefer-structured-class";
    let view = "// @ts-nocheck\nimport { createSignal } from 'solid-js';\nconst [kind, setKind] = createSignal('a');\nexport function A() { return <div class={`base ${kind() === 'a' ? 'x' : kind() === 'b' ? 'y' : 'z'}`} onClick={() => setKind('b')} />; }\n";
    let app = |name: &str, wrapper: &str| {
        let config = format!(
            "import solid from '@solidjs/vite-plugin';\nexport default {{ plugins: [solid({{ solid: {{ effectWrapper: {wrapper} }} }})] }};\n"
        );
        Project::new(
            name,
            &[
                (".git/HEAD", "ref: refs/heads/main\n"),
                (
                    "package.json",
                    r#"{ "type": "module", "scripts": { "build": "vite build" } }"#,
                ),
                (
                    "node_modules/@solidjs/vite-plugin/package.json",
                    r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
                ),
                ("vite.config.mjs", config.as_str()),
                ("src/view.jsx", view),
            ],
        )
    };
    let (a, b) = (app("vite-folder-a", "true"), app("vite-folder-b", "false"));
    let mut client = Client::start_folders(&[&a.root, &b.root], json!({}));
    let (in_a, in_b) = (a.path("src/view.jsx"), b.path("src/view.jsx"));
    client.open(&in_a, view);
    client.open(&in_b, view);
    client.wait_loaded();
    let published = client.take_published();
    let reported = |file: &Path| {
        published
            .iter()
            .rev()
            .find(|(at, _)| *at == uri(file))
            .map(|(_, diagnostics)| codes(diagnostics).contains(&CLASS.to_owned()))
    };
    assert_eq!(reported(&in_a), Some(true), "{published:#?}");
    assert_eq!(reported(&in_b), Some(false), "{published:#?}");
    client.shutdown();
}

/// #148: a folder no repository holds (an extracted archive): `solid/no-unassigned-vars` stays
/// silent in its JavaScript (a config beside it may check the file), and one
/// `window/showMessage` says why, names the rule and says what lifts it. Once per session:
/// turning the `types` setting off and on (which recreates the type pass) and editing do not
/// show it again.
#[test]
fn a_folder_with_no_repository_is_noted_once() {
    const UNASSIGNED: &str = "let n;\nexport const f = () => n;\n";
    let project = Project::new(
        "no-repository",
        &[
            ("package.json", r#"{ "name": "app" }"#),
            (
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "noEmit": true } }"#,
            ),
            ("lib/x.js", UNASSIGNED),
        ],
    );
    let notices = |client: &mut Client| {
        client.request("solid/status", json!(null));
        let notices: Vec<String> = client
            .notifications
            .iter()
            .filter(|message| message["method"] == "window/showMessage")
            .filter_map(|message| message["params"]["message"].as_str())
            .filter(|message| message.contains("which files TypeScript checks"))
            .map(str::to_owned)
            .collect();
        client.notifications.clear();
        notices
    };
    let x = project.path("lib/x.js");
    let mut client = Client::start(&project.root, json!({}), &[]);
    client.open(&x, UNASSIGNED);
    assert!(codes(&client.wait_diagnostics(&uri(&x))).is_empty());
    let mut seen = notices(&mut client);
    for (types, edit) in [(false, "let m;\n"), (true, "let k;\n")] {
        client.notify(
            "workspace/didChangeConfiguration",
            json!({ "settings": { "solid": { "types": types } } }),
        );
        client.change(&x, None, &format!("{edit}{UNASSIGNED}"));
        seen.extend(notices(&mut client));
    }
    assert_eq!(seen.len(), 1, "{seen:#?}");
    assert!(
        seen[0].contains("no repository (`.git`)")
            && seen[0].contains("solid/no-unassigned-vars")
            && seen[0].contains("git init"),
        "{seen:#?}"
    );
    client.shutdown();
}

/// Review F1 (pr2-a review 1): a file the cross-module props fact reads on disk (a Babel config,
/// `deno.json`, an import map, an `.htm` page, a TypeScript config another extends), created or
/// edited in place, settles the answer again: a change that opens the world brings `Row`'s
/// report back without a restart. A Babel config opens it whatever it holds (Babel is
/// detected, never modelled), so its case creates one.
#[test]
fn an_edit_of_a_text_the_props_fact_reads_settles_again() {
    const RULE: &str = "solid/reactivity";
    let row = "export function Row(props) {\n  const label = props.label;\n  return <div>{label}</div>;\n}\n";
    let app = "import { Row } from './Row';\nexport const App = () => <Row label=\"a\" />;\n";
    let extending = r#"{ "extends": "./config/paths.json" }"#;
    for (name, extra, before, after) in [
        (".babelrc.json", None, None, "{}"),
        (".babelrc", None, None, "{}"),
        (".babelrc.js", None, None, "module.exports = {};\n"),
        ("babel.config.cjs", None, None, "module.exports = {};\n"),
        (
            "deno.json",
            None,
            Some("{}"),
            r#"{ "imports": { "rowlib": "./src/Row.jsx" } }"#,
        ),
        (
            "import_map.json",
            None,
            Some("{}"),
            r#"{ "imports": { "rowlib": "./src/Row.jsx" } }"#,
        ),
        (
            "page.htm",
            None,
            Some("<p>hi</p>\n"),
            "<script type=\"module\">import { Row } from './src/Row.jsx';</script>\n",
        ),
        (
            "config/paths.json",
            Some(("tsconfig.json", extending)),
            Some("{}"),
            r#"{ "compilerOptions": { "paths": { "rowlib": ["../src/Row.jsx"] } } }"#,
        ),
    ] {
        let mut files = vec![
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("package.json", r#"{ "name": "app", "private": true }"#),
            ("src/Row.jsx", row),
            ("src/App.jsx", app),
        ];
        files.extend(extra);
        files.extend(before.map(|before| (name, before)));
        let project = Project::new("props-text", &files);
        let mut client = Client::start(&project.root, json!({}), &[]);
        let file = project.path("src/Row.jsx");
        client.open(&file, row);
        client.wait_loaded();
        let reported = |published: &[(String, Vec<Value>)]| {
            published
                .iter()
                .rev()
                .find(|(at, _)| *at == uri(&file))
                .map(|(_, diagnostics)| codes(diagnostics).contains(&RULE.to_owned()))
        };
        let published = client.take_published();
        assert_eq!(reported(&published), Some(false), "{name}: {published:#?}");
        project.write(name, after);
        let typ = if before.is_some() { 2 } else { 1 };
        client.notify(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": uri(&project.path(name)), "type": typ }] }),
        );
        let published = client.take_published();
        assert_eq!(reported(&published), Some(true), "{name}: {published:#?}");
        client.shutdown();
    }
}

/// Review 2 A (pr2-a): the language server's resolver defers bare imports, and one may name a
/// project file (a TypeScript config's `paths`, here in a config the root's `tsconfig.json`
/// extends): the props answer stands only once they are worked out. A changing site through
/// one keeps `Row`'s report. With constant sites and only a package's deferred import (the
/// control), the world closes once the server works it out; an edit adding another deferred
/// import is worked out too, and one making a site change brings the report back.
#[test]
fn a_deferred_import_naming_a_project_file_is_an_importer() {
    const RULE: &str = "solid/reactivity";
    let row = "export function Row(props) {\n  const label = props.label;\n  return <div>{label}</div>;\n}\n";
    let app = "import { Row } from './Row';\nexport const App = () => <Row label=\"a\" />;\n";
    let through = "import { createSignal } from 'solid-js';\nimport { Row } from 'ui';\nexport const [n, setN] = createSignal(0);\nexport function Other() { return <Row label={n()} />; }\n";
    let constant = "import { createSignal } from 'solid-js';\nimport { Row } from './Row';\nexport const [n, setN] = createSignal(0);\nexport function Other() { return <Row label=\"b\" />; }\n";
    let more = "import { createSignal } from 'solid-js';\nimport { createStore } from 'solid-js/store';\nimport { Row } from './Row';\nexport const [n, setN] = createSignal(createStore);\nexport function Other() { return <Row label=\"b\" />; }\n";
    let changing = "import { createSignal } from 'solid-js';\nimport { Row } from './Row';\nexport const [n, setN] = createSignal(0);\nexport function Other() { return <Row label={n()} />; }\n";
    for (other, expected) in [(through, true), (constant, false)] {
        // The mapping's text names `Row` (watched): only the changing case has it.
        let paths = if expected {
            r#"{ "compilerOptions": { "paths": { "ui": ["../src/Row.jsx"] } } }"#
        } else {
            "{}"
        };
        let project = Project::new(
            "props-deferred",
            &[
                (".git/HEAD", "ref: refs/heads/main\n"),
                ("package.json", r#"{ "name": "app", "private": true }"#),
                (
                    "tsconfig.json",
                    r#"{ "extends": "./config/paths.json", "compilerOptions": { "allowJs": true, "jsx": "preserve", "jsxImportSource": "solid-js" }, "include": ["src"] }"#,
                ),
                ("config/paths.json", paths),
                (
                    "node_modules/solid-js/package.json",
                    r#"{ "name": "solid-js", "type": "module", "exports": { ".": "./index.js", "./store": "./store.js" } }"#,
                ),
                (
                    "node_modules/solid-js/index.js",
                    "export const createSignal = (v) => [() => v, () => {}];\n",
                ),
                (
                    "node_modules/solid-js/store.js",
                    "export const createStore = (v) => [v, () => {}];\n",
                ),
                ("src/Row.jsx", row),
                ("src/App.jsx", app),
                ("src/Other.jsx", other),
            ],
        );
        let mut client = Client::start(&project.root, json!({}), &[]);
        let file = project.path("src/Row.jsx");
        client.open(&file, row);
        client.wait_loaded();
        let reported = |published: &[(String, Vec<Value>)]| {
            published
                .iter()
                .rev()
                .find(|(at, _)| *at == uri(&file))
                .map(|(_, diagnostics)| codes(diagnostics).contains(&RULE.to_owned()))
        };
        let published = client.take_published();
        assert_eq!(reported(&published), Some(expected), "{published:#?}");
        if !expected {
            let path = project.path("src/Other.jsx");
            client.open(&path, constant);
            client.change(&path, None, more);
            let published = client.take_published();
            assert_ne!(reported(&published), Some(true), "{published:#?}");
            client.change(&path, None, changing);
            let published = client.take_published();
            assert_eq!(reported(&published), Some(true), "{published:#?}");
        }
        client.shutdown();
    }
}

/// Review 4, blocker 8 (pr2-a): a file a `package.json` script hands a runtime as a preload
/// (`node --require ./preload.config.mjs`) is asked about on disk, there or not: deleting it
/// (a named file found nowhere opens the world, review 8) brings `Row`'s report back, creating
/// it (a config the walk reads) settles it again. Each direction starts from a fresh server,
/// whose first answer is the disk's.
#[test]
fn a_named_preload_created_or_deleted_settles_again() {
    const RULE: &str = "solid/reactivity";
    let row = "export function Row(props) {\n  const label = props.label;\n  return <div>{label}</div>;\n}\n";
    let app = "import { Row } from './Row';\nexport const App = () => <Row label=\"a\" />;\n";
    let manifest = r#"{ "name": "app", "private": true, "scripts": { "test": "node --require ./preload.config.mjs --test" } }"#;
    for (present, typ) in [(false, 1), (true, 3)] {
        let mut files = vec![
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("package.json", manifest),
            ("src/Row.jsx", row),
            ("src/App.jsx", app),
        ];
        if present {
            files.push(("preload.config.mjs", "export default {};\n"));
        }
        let project = Project::new("props-preload", &files);
        let mut client = Client::start(&project.root, json!({}), &[]);
        let file = project.path("src/Row.jsx");
        client.open(&file, row);
        client.wait_loaded();
        let reported = |published: &[(String, Vec<Value>)]| {
            published
                .iter()
                .rev()
                .find(|(at, _)| *at == uri(&file))
                .map(|(_, diagnostics)| codes(diagnostics).contains(&RULE.to_owned()))
        };
        let published = client.take_published();
        assert_eq!(
            reported(&published),
            Some(!present),
            "{present}: {published:#?}"
        );
        let preload = project.path("preload.config.mjs");
        if present {
            std::fs::remove_file(&preload).unwrap();
        } else {
            project.write("preload.config.mjs", "export default {};\n");
        }
        client.notify(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": uri(&preload), "type": typ }] }),
        );
        let published = client.take_published();
        assert_eq!(
            reported(&published),
            Some(present),
            "{present}: {published:#?}"
        );
        client.shutdown();
    }
}
