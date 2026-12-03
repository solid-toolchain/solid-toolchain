//! The fine-grained PoC behind `SOLID_LSP_FINE` (`src/fine.rs`): off, `check` and `serve`
//! publish the same diagnostics through a sequence of edits, and `check` finds no difference.
//!
//! On a real app (ignored by default; release build recommended):
//!
//! ```sh
//! SOLID_LSP_FINE_ROOT=/path/to/codeimage/apps/codeimage \
//!   cargo test --release -p solid_lsp --test fine -- --ignored --nocapture
//! ```

mod support;

use std::path::Path;
use std::rc::Rc;

use serde_json::{Value, json};
use support::{Client, Project, uri};

const APP: &str = r#"import { createSignal } from "solid-js";

export function Counter({ label }: { label: string }) {
  const [count, setCount] = createSignal(0);
  return (
    <div class="counter"></div>
  );
}

export function List(props: { items: string[] }) {
  return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>;
}
"#;

/// The texts the edits go through: each a whole-text change.
fn texts() -> Vec<String> {
    vec![
        APP.replace(
            "<div class=\"counter\"></div>",
            "<div class=\"counter\">{count()}</div>",
        ),
        APP.replace(
            "({ label }: { label: string })",
            "(props: { label: string })",
        ),
        APP.replace("<li>{item}</li>", "<li></li>"),
        APP.replace(
            "export function List",
            "function helper() { return 1; }\n\nexport function List",
        ),
        APP.to_owned(),
    ]
}

/// Sorted diagnostics (`serve` publishes the slice rules' after the others).
fn canonical(mut diagnostics: Vec<Value>) -> Vec<String> {
    let mut out: Vec<String> = diagnostics.drain(..).map(|d| d.to_string()).collect();
    out.sort();
    out
}

fn session(env: &[(&str, &str)]) -> (Vec<Vec<String>>, Value) {
    let project = Project::new("fine", &[("package.json", "{}"), ("src/App.tsx", APP)]);
    let path = project.path("src/App.tsx");
    let mut client = Client::start(&project.root, json!({}), env);
    client.open(&path, APP);
    let mut seen = vec![canonical(client.wait_diagnostics(&uri(&path)))];
    for text in texts() {
        client.change(&path, None, &text);
        let published = client.take_published();
        let mine: Vec<Value> = published
            .into_iter()
            .filter(|(at, _)| *at == uri(&path))
            .map(|(_, diagnostics)| diagnostics)
            .next_back()
            .unwrap_or_default();
        seen.push(canonical(mine));
    }
    let status = client.status();
    client.shutdown();
    (seen, status)
}

#[test]
fn check_and_serve_publish_what_the_default_path_publishes() {
    let (off, status) = session(&[]);
    assert!(status["fine"].is_null(), "off by default");
    assert!(
        off[0].iter().any(|d| d.contains("solid/prefer-for")),
        "{:?}",
        off[0]
    );
    let (check, status) = session(&[("SOLID_LSP_FINE", "check")]);
    assert_eq!(check, off);
    assert!(status["fine"]["compared"].as_u64().unwrap() > 0, "{status}");
    assert_eq!(status["fine"]["differed"], 0, "{status}");
    let (serve, status) = session(&[("SOLID_LSP_FINE", "serve")]);
    assert_eq!(serve, off);
    assert_eq!(status["fine"]["mode"], "Serve");
}

/// Every component file of a real app opened in `check` mode and edited with the fuzzer's
/// realistic edits (whole-text changes): the incremental documents never differ from the
/// project's per-file results.
#[test]
#[ignore]
fn real_app_in_check_mode() {
    let Ok(root) = std::env::var("SOLID_LSP_FINE_ROOT") else {
        eprintln!("SOLID_LSP_FINE_ROOT unset: skipped");
        return;
    };
    let edits_per_file: usize = std::env::var("SOLID_LSP_FINE_EDITS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(10);
    let root = Path::new(&root);
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "node_modules") {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "tsx" || e == "jsx") {
                files.push(path);
            }
        }
    }
    files.sort();
    let log = std::env::var("SOLID_LSP_FINE_LOG").unwrap_or_default();
    let settings = std::env::var("SOLID_LSP_BENCH_SETTINGS")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(json!({}));
    let mut client = Client::start(
        root,
        settings,
        &[("SOLID_LSP_FINE", "check"), ("SOLID_LSP_FINE_LOG", &log)],
    );
    let checks = Rc::new(solid_fine::slice_checks());
    let mut rng = solid_fine::edits::Rng::new(5);
    let mut edits = 0;
    for path in &files {
        let mut text = std::fs::read_to_string(path).unwrap();
        client.open(path, &text);
        client.wait_diagnostics(&uri(path));
        let name = path.to_string_lossy().to_string();
        let mut previous = None;
        for _ in 0..edits_per_file {
            let parsed = solid_fine::parsed::Parsed::new(&name, &text, checks.clone());
            let kinds = solid_fine::edits::KINDS;
            let kind = kinds[rng.below(kinds.len())];
            let Some(edit) = solid_fine::edits::make(
                kind,
                &text,
                &parsed.anchors(),
                &mut rng,
                previous.as_ref(),
            ) else {
                continue;
            };
            let next = edit.apply(&text);
            previous = Some(edit.inverse(&text));
            client.change(path, None, &next);
            client.take_published();
            text = next;
            edits += 1;
        }
        client.close(path);
    }
    let status = client.status();
    eprintln!(
        "files {} edits {edits} fine {}",
        files.len(),
        status["fine"]
    );
    client.shutdown();
    assert_eq!(status["fine"]["differed"], 0, "{status}");
}
