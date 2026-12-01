//! Measurements on a real project (ignored by default; release build recommended):
//!
//! ```sh
//! SOLID_LSP_BENCH_ROOT=/path/to/codeimage \
//! SOLID_LSP_BENCH_OPEN=apps/codeimage/src/pages/UnifiedEditor/shell/sections.tsx \
//! SOLID_LSP_BENCH_HUB=apps/codeimage/src/i18n/index.ts \
//! SOLID_LSP_BENCH_TSRX=apps/codeimage/src/RenameBench.tsrx \
//!   cargo test --release --manifest-path tools/types/Cargo.toml --test measure -- --ignored --nocapture
//! ```
//!
//! (The types workspace's build, with the type layer; `-p solid_lsp` in the main workspace
//! measures the server without it.)
//!
//! `SOLID_LSP_BENCH_BIN=/path/to/solid-lsp` measures another build of the server with the same
//! client (two builds interleaved). `SOLID_LSP_BENCH_SETTINGS='{"types": false}'` passes
//! settings (the type layer off, for comparison).
//!
//! With the type layer (D12): the time to the type-refined diagnostics (the debounced second
//! pass) after the first ones, what it asked, and the type pass after an edit.
//!
//! Prints: the time from spawning the server to the opened file's first diagnostics (and the
//! server's own count from `initialized`), the background load's end, per-keystroke latency
//! (a body edit answered by the next request, which flushes it; and an edit that changes a
//! diagnostic until its publication arrives), an export change in a hub module, and the
//! server's resident memory; `prepareRename` at each identifier of the opened file and, with
//! `SOLID_LSP_BENCH_TSRX` (a `.tsrx` file under the root), on it: the first request (its table
//! built), the next ones, a rename, and the first request after an edit; code actions at the
//! opened file's first diagnostic after an edit, again, and a "fix all" resolved.

mod support;

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;
use support::{Client, uri};

fn rss_mb(pid: u32) -> f64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
        / 1024.0
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn summary(name: &str, mut samples: Vec<Duration>) {
    samples.sort();
    let at = |q: f64| ms(samples[((samples.len() - 1) as f64 * q).round() as usize]);
    println!(
        "{name}: n={} median {:.2} ms, p90 {:.2} ms, max {:.2} ms",
        samples.len(),
        at(0.5),
        at(0.9),
        at(1.0)
    );
}

#[test]
#[ignore]
fn measure() {
    let (Ok(root), Ok(open)) = (
        std::env::var("SOLID_LSP_BENCH_ROOT"),
        std::env::var("SOLID_LSP_BENCH_OPEN"),
    ) else {
        eprintln!("set SOLID_LSP_BENCH_ROOT and SOLID_LSP_BENCH_OPEN");
        return;
    };
    let root = std::fs::canonicalize(root).unwrap();
    let path = root.join(&open);
    let text = std::fs::read_to_string(&path).unwrap();

    let start = Instant::now();
    let no_background = std::env::var("SOLID_LSP_NO_BACKGROUND_LOAD").is_ok();
    let env: &[(&str, &str)] = if no_background {
        &[("SOLID_LSP_NO_BACKGROUND_LOAD", "1")]
    } else {
        &[]
    };
    let settings = std::env::var("SOLID_LSP_BENCH_SETTINGS")
        .ok()
        .map_or_else(|| json!({}), |text| serde_json::from_str(&text).unwrap());
    // A client that resolves a code action's edit (VS Code does).
    let mut client = Client::start_with(
        &root,
        settings,
        env,
        json!({
            "publishDiagnostics": { "relatedInformation": true },
            "codeAction": { "resolveSupport": { "properties": ["edit"] } },
        }),
    );
    client.open(&path, &text);
    let diagnostics = client.wait_diagnostics(&uri(&path));
    let first = start.elapsed();
    let status = client.status();
    println!(
        "first diagnostics of {open}: {:.1} ms from spawn ({} diagnostics; {:.1} ms from `initialized` in the server; {} files in the store then)",
        ms(first),
        diagnostics.len(),
        status["firstDiagnosticsMs"].as_f64().unwrap_or(0.0),
        status["files"],
    );
    let settle = |client: &mut Client| loop {
        let status = client.status();
        let types = &status["types"];
        if types["enabled"] != true || (types["wanted"] == false && types["inFlight"] == false) {
            return status;
        }
        std::thread::sleep(Duration::from_micros(200));
    };
    let status = settle(&mut client);
    let types = &status["types"];
    if types["enabled"] == true {
        println!(
            "type-refined diagnostics: {:.1} ms from spawn ({:.1} ms from `initialized`; {} questions in {} files, {} from the cache; session started {}, in {:.1} ms; busy {:.1} ms)",
            ms(start.elapsed()),
            types["firstRefinedMs"].as_f64().unwrap_or(0.0),
            types["questions"],
            types["files"],
            types["fromCache"],
            types["started"],
            types["startMs"].as_f64().unwrap_or(0.0),
            types["busyMs"].as_f64().unwrap_or(0.0),
        );
        println!(
            "memory after the type pass: {:.1} MB RSS",
            rss_mb(client.child.id())
        );
    }
    if no_background {
        client.shutdown();
        return;
    }
    while client.status()["backgroundLoaded"] != true {
        std::thread::sleep(Duration::from_millis(1));
    }
    let status = client.status();
    println!(
        "background load done: {:.1} ms from spawn, {:.1} ms from `initialized`; {} files",
        ms(start.elapsed()),
        status["backgroundMs"].as_f64().unwrap(),
        status["files"]
    );
    println!("memory after load: {:.1} MB RSS", rss_mb(client.child.id()));
    let status = settle(&mut client);
    let types = &status["types"];
    if types["enabled"] == true {
        // Everything the type layer was asked once the load is in (the whole project's
        // questions with `diagnostics.workspace`, else the open document's).
        println!(
            "type passes settled: last reply {:.1} ms from `initialized`; {} questions in {} files, {} background batches, {} files waiting; busy {:.1} ms; {:.1} MB RSS",
            types["lastReplyMs"].as_f64().unwrap_or(0.0),
            types["questions"],
            types["files"],
            types["backgroundBatches"],
            types["background"],
            types["busyMs"].as_f64().unwrap_or(0.0),
            rss_mb(client.child.id()),
        );
    }

    // Keystrokes in a comment at the end of the file: each answered by `solid/status`, which
    // flushes first (store update, cross-module recheck, publication).
    // The empty line after the last line break (the files end with one).
    let lines = text.lines().count() as u32;
    client.change(&path, Some([[lines, 0], [lines, 0]]), "//\n");
    client.status();
    let mut samples = Vec::new();
    for column in 0..60u32 {
        let started = Instant::now();
        client.change(&path, Some([[lines, 2 + column], [lines, 2 + column]]), "x");
        client.status();
        samples.push(started.elapsed());
    }
    summary(
        "keystroke (body edit, until the next request is answered)",
        samples,
    );
    let mut flushes = Vec::new();
    for _ in 0..20 {
        let letter = if flushes.len() % 2 == 0 { "y" } else { "z" };
        client.change(&path, Some([[lines, 2], [lines, 3]]), letter);
        flushes.push(Duration::from_secs_f64(
            client.status()["lastFlushMs"].as_f64().unwrap() / 1000.0,
        ));
    }
    summary("keystroke (body edit, flush in the server)", flushes);
    client.take_published();

    // A keystroke that adds then removes a diagnostic: until the publication arrives.
    let mut samples = Vec::new();
    let toggle = "function Probe(props) { const { a } = props; return <p>{a}</p>; }\n";
    for round in 0..20 {
        let started = Instant::now();
        if round % 2 == 0 {
            client.change(&path, Some([[lines + 1, 0], [lines + 1, 0]]), toggle);
        } else {
            client.change(&path, Some([[lines + 1, 0], [lines + 2, 0]]), "");
        }
        client.wait_diagnostics(&uri(&path));
        samples.push(started.elapsed());
    }
    summary(
        "keystroke changing a diagnostic (until it is published)",
        samples,
    );

    // Code actions at the opened file's first diagnostic with a fix, after an edit: listing
    // them (its quick fixes checked), the same request again, and resolving a "fix all" (its
    // fixes checked). A `.tsrx` fix is checked to load again (a lowering) when shown.
    // (The opened file's diagnostics: the edits since were at its end.)
    let fixable = diagnostics
        .first()
        .map(|diagnostic| diagnostic["range"].clone());
    if let Some(range) = fixable {
        let request = |client: &mut Client| {
            client.request(
                "textDocument/codeAction",
                json!({
                    "textDocument": { "uri": uri(&path) },
                    "range": range,
                    "context": { "diagnostics": [] },
                }),
            )
        };
        let (mut first, mut again, mut resolve) = (Vec::new(), Vec::new(), Vec::new());
        for round in 0..10u32 {
            client.change(
                &path,
                Some([[lines + 1, 0], [lines + 1, 0]]),
                &format!("// {round}\n"),
            );
            client.status();
            let started = Instant::now();
            let actions = request(&mut client);
            first.push(started.elapsed());
            let started = Instant::now();
            request(&mut client);
            again.push(started.elapsed());
            let fix_all = actions.as_array().and_then(|actions| {
                actions
                    .iter()
                    .find(|action| {
                        action["title"]
                            .as_str()
                            .is_some_and(|t| t.starts_with("Fix all"))
                    })
                    .cloned()
            });
            if let Some(fix_all) = fix_all.filter(|action| action["edit"].is_null()) {
                let started = Instant::now();
                client.request("codeAction/resolve", fix_all);
                resolve.push(started.elapsed());
            }
        }
        summary("code actions at a diagnostic after an edit", first);
        summary("code actions at the same diagnostic again", again);
        if !resolve.is_empty() {
            summary("a \"fix all\" resolved (its fixes checked)", resolve);
        }
        println!("fixes checked: {}", client.status()["fixLoads"]);
        client.take_published();
    }

    // The type pass after an edit (a line added at the end: the file's own questions are asked
    // again, its importers wait for its unchanged declarations): from the keystroke until no
    // pass is wanted or in flight, and the worker's round trip.
    if settle(&mut client)["types"]["enabled"] == true {
        let mut settled = Vec::new();
        let mut passes = Vec::new();
        for round in 0..10u32 {
            let started = Instant::now();
            client.change(
                &path,
                Some([[lines + 1, 0], [lines + 1, 0]]),
                &format!("// {round}\n"),
            );
            client.status();
            let status = settle(&mut client);
            settled.push(started.elapsed());
            passes.push(Duration::from_secs_f64(
                status["types"]["lastPassMs"].as_f64().unwrap_or(0.0) / 1000.0,
            ));
        }
        summary(
            "edit until its type pass is done (60 ms debounce included)",
            settled,
        );
        summary(
            "the last type pass on the worker after an edit (the open document's, or with `diagnostics.workspace` the background batch after it)",
            passes,
        );
        client.take_published();
    }

    // Rename (`.tsrx` shorthand-bound bindings only, `rename.rs`): `prepareRename` at every
    // identifier of the opened file (a script answers `null` without loading anything), then on
    // `SOLID_LSP_BENCH_TSRX` (a `.tsrx` file under the root): the first request (one load:
    // lowering, scoping) and the next ones, which read the version's table, and a rename.
    let identifiers = |text: &str| -> Vec<[u32; 2]> {
        let mut found = Vec::new();
        for (line, content) in text.lines().enumerate() {
            let mut previous = None;
            for (column, ch) in content.chars().enumerate() {
                let word = ch.is_ascii_alphanumeric() || ch == '_' || ch == '$';
                if word
                    && !previous
                        .is_some_and(|p: char| p.is_ascii_alphanumeric() || p == '_' || p == '$')
                    && !ch.is_ascii_digit()
                {
                    found.push([line as u32, column as u32]);
                }
                previous = Some(ch);
            }
        }
        found
    };
    let prepare = |client: &mut Client, path: &Path, [line, character]: [u32; 2]| {
        client.request(
            "textDocument/prepareRename",
            json!({ "textDocument": { "uri": uri(path) }, "position": { "line": line, "character": character } }),
        )
    };
    // A build before rename (`SOLID_LSP_BENCH_BIN`) does not handle it.
    let renames = client
        .try_request(
            "textDocument/prepareRename",
            json!({ "textDocument": { "uri": uri(&path) }, "position": { "line": 0, "character": 0 } }),
        )
        .is_ok();
    let mut samples = Vec::new();
    for at in identifiers(&text).into_iter().filter(|_| renames) {
        let started = Instant::now();
        prepare(&mut client, &path, at);
        samples.push(started.elapsed());
    }
    if renames {
        summary(
            &format!("prepareRename at each identifier of {open}"),
            samples,
        );
    }
    if let Some(tsrx) = std::env::var("SOLID_LSP_BENCH_TSRX")
        .ok()
        .filter(|_| renames)
    {
        let tsrx_path = root.join(&tsrx);
        let tsrx_text = std::fs::read_to_string(&tsrx_path).unwrap();
        client.open(&tsrx_path, &tsrx_text);
        client.take_published();
        let positions = identifiers(&tsrx_text);
        let started = Instant::now();
        prepare(&mut client, &tsrx_path, positions[0]);
        println!(
            "prepareRename, first on {tsrx} ({} KB): {:.2} ms (the version's table built)",
            tsrx_text.len() / 1024,
            ms(started.elapsed())
        );
        let mut samples = Vec::new();
        let mut taken = Vec::new();
        for &at in &positions {
            let started = Instant::now();
            let range = prepare(&mut client, &tsrx_path, at);
            samples.push(started.elapsed());
            if !range.is_null() {
                taken.push(at);
            }
        }
        summary(
            &format!(
                "prepareRename at each identifier of {tsrx} ({} of {} solid-lsp's)",
                taken.len(),
                positions.len()
            ),
            samples,
        );
        if let Some(&[line, character]) = taken.first() {
            let mut samples = Vec::new();
            for _ in 0..20 {
                let started = Instant::now();
                client.request(
                    "textDocument/rename",
                    json!({
                        "textDocument": { "uri": uri(&tsrx_path) },
                        "position": { "line": line, "character": character },
                        "newName": "renamed",
                    }),
                );
                samples.push(started.elapsed());
            }
            summary(&format!("rename on {tsrx}"), samples);
            // After an edit, the first request builds the new version's table.
            let mut samples = Vec::new();
            let lines = tsrx_text.lines().count() as u32;
            for round in 0..10 {
                client.change(
                    &tsrx_path,
                    Some([[lines, 0], [lines, 0]]),
                    &format!("// {round}\n"),
                );
                let started = Instant::now();
                prepare(&mut client, &tsrx_path, [line, character]);
                samples.push(started.elapsed());
            }
            summary(
                &format!("prepareRename after an edit of {tsrx} (flush + table)"),
                samples,
            );
        }
    }

    if let Ok(hub) = std::env::var("SOLID_LSP_BENCH_HUB") {
        let hub_path = root.join(&hub);
        let hub_text = std::fs::read_to_string(&hub_path).unwrap();
        client.open(&hub_path, &hub_text);
        client.take_published();
        let hub_lines = hub_text.lines().count() as u32;
        let mut body = Vec::new();
        let mut export = Vec::new();
        for round in 0..10 {
            let started = Instant::now();
            client.change(&hub_path, Some([[hub_lines, 0], [hub_lines, 0]]), "// x\n");
            client.status();
            body.push(started.elapsed());
            let started = Instant::now();
            let line = format!("export const probe{round} = {round};\n");
            client.change(&hub_path, Some([[hub_lines, 0], [hub_lines, 0]]), &line);
            client.status();
            export.push(started.elapsed());
        }
        let importers = Path::new(&hub).display();
        summary(&format!("body edit of the hub {importers}"), body);
        summary(&format!("export added to the hub {importers}"), export);
    }
    println!("memory at the end: {:.1} MB RSS", rss_mb(client.child.id()));
    client.shutdown();
}
