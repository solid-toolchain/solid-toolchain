//! Hub edits in the project store (main's per-file model): what an edit to a module many files
//! import costs today, and how many importers a per-export cutoff would still recheck.
//!
//! cargo run --release -p solid_fine --example hub -- <repo root> [--hubs 8] [--rounds 21]
//!
//! For each of the most imported project modules:
//! - (A) a body edit (a comment appended): the summary is unchanged, so propagation stops at the hub;
//! - (B) an export added that no file imports: the summary changes, so every importer is rechecked today;
//! - (C) one existing export changed: counted, not timed. Under a per-export cutoff only the
//!   importers that use that name (or import the whole namespace, forward it, or import it in a
//!   way this scan cannot name) would be rechecked.
//!
//! (B) − (A) is the importers' recheck cost; a per-export cutoff saves it for (B) entirely, and
//! for (C) in the proportion of importers that do not use the changed name.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
use solid_project::{Checks, FileId, Project, Target};
use solid_resolve::{NodeResolver, ResolveOptions};

fn collect(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name == "node_modules" || name.starts_with('.') || name == "dist" {
                continue;
            }
            collect(&path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ["jsx", "tsx", "js", "ts"].iter().any(|e| ext == *e))
            && !path.to_string_lossy().ends_with(".d.ts")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push((path.to_string_lossy().into_owned(), text));
        }
    }
}

/// What an importer reads of each specifier: named exports, or everything.
#[derive(Default, Debug)]
struct Reads {
    names: BTreeSet<String>,
    all: bool,
}

/// A string literal's value, from its source text (quotes dropped; no escapes in specifiers).
fn lit(text: &str, span: oxc_span::Span) -> String {
    text[span.start as usize + 1..span.end as usize - 1].to_owned()
}

fn reads(path: &str, text: &str) -> BTreeMap<String, Reads> {
    let allocator = oxc_allocator::Allocator::default();
    let mut out: BTreeMap<String, Reads> = BTreeMap::new();
    let Ok(front) = solid_frontend::load(&allocator, path, text, &Default::default()) else {
        return out;
    };
    for statement in &front.module.program.body {
        match statement {
            Statement::ImportDeclaration(import) => {
                let entry = out.entry(lit(text, import.source.span)).or_default();
                for specifier in import.specifiers.iter().flatten() {
                    match specifier {
                        ImportDeclarationSpecifier::ImportSpecifier(s) => {
                            entry.names.insert(s.imported.name().to_string());
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
                            entry.names.insert("default".into());
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => entry.all = true,
                    }
                }
            }
            Statement::ExportFromDeclaration(export) => {
                let entry = out.entry(lit(text, export.source.span)).or_default();
                for specifier in &export.specifiers {
                    entry.names.insert(specifier.local.name().to_string());
                }
            }
            Statement::ExportAllDeclaration(export) => {
                out.entry(lit(text, export.source.span)).or_default().all = true;
            }
            _ => {}
        }
    }
    out
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn us(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(args.first().expect("repo root"));
    let get = |flag: &str, default: usize| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .map_or(default, |v| v.parse().unwrap())
    };
    let (hub_count, rounds) = (get("--hubs", 8), get("--rounds", 21));
    let mut files = Vec::new();
    collect(&root, &mut files);
    let resolver = NodeResolver::new(ResolveOptions::default()).with_workspace(vec![root.clone()]);
    let mut project = Project::with_checks(resolver, Checks::default());
    let clock = Instant::now();
    project.update_many(files.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let load = clock.elapsed();
    let texts: BTreeMap<String, String> = files.iter().cloned().collect();
    let graph = project.graph();
    let ids: Vec<FileId> = graph.files().collect();
    let edges: usize = ids
        .iter()
        .map(|&id| {
            graph
                .imports(id)
                .filter(|(_, t)| matches!(t, Target::File(_)))
                .count()
        })
        .sum();
    println!(
        "{} files loaded in {:.0} ms; {edges} imports resolved to project files",
        ids.len(),
        load.as_secs_f64() * 1e3
    );

    // The most imported project modules.
    let mut hubs: Vec<(usize, FileId)> = ids
        .iter()
        .filter(|&&id| graph.path(id).is_some_and(|p| texts.contains_key(p)))
        .map(|&id| (graph.importers(id).len(), id))
        .collect();
    hubs.sort_by(|a, b| b.cmp(a));
    hubs.truncate(hub_count);

    println!();
    println!(
        "| hub | importers | exports | (A) body edit | (B) export added | (B)−(A) importer rechecks | dirty (A) / (B) | (C) importers rechecked per changed export, mean (max) |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- |");
    let mut total_saved = 0.0;
    let mut total_recheck = 0.0;
    for (importers, hub) in hubs {
        let path = project.graph().path(hub).unwrap().to_owned();
        let text = texts[&path].clone();
        let exports: Vec<String> = project.exports(hub).keys().cloned().collect();
        // Per importer: which names it reads of the hub.
        let mut uses: Vec<Reads> = Vec::new();
        for &importer in project.graph().importers(hub) {
            let ipath = project.graph().path(importer).unwrap().to_owned();
            let parsed = texts
                .get(&ipath)
                .map(|t| reads(&ipath, t))
                .unwrap_or_default();
            let mut merged = Reads::default();
            let mut found = false;
            for (record, target) in project.graph().imports(importer) {
                if matches!(target, Target::File(f) if f == hub) {
                    match parsed.get(&record.specifier) {
                        Some(r) => {
                            found = true;
                            merged.all |= r.all;
                            merged.names.extend(r.names.iter().cloned());
                        }
                        // A dynamic `import()` or `require`: counted as reading everything.
                        None => merged.all = true,
                    }
                }
            }
            if !found {
                merged.all = true;
            }
            uses.push(merged);
        }
        let per_export: Vec<usize> = exports
            .iter()
            .map(|name| {
                uses.iter()
                    .filter(|u| u.all || u.names.contains(name))
                    .count()
            })
            .collect();
        let mean = per_export.iter().sum::<usize>() as f64 / per_export.len().max(1) as f64;
        let max = per_export.iter().copied().max().unwrap_or(0);

        let body = format!("{text}\n// probe\n");
        let export = format!("{text}\nexport const __probe_hub = 1;\n");
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let (mut dirty_a, mut dirty_b) = (0, 0);
        for _ in 0..rounds {
            let clock = Instant::now();
            let update = project.update(&path, &body);
            a.push(clock.elapsed());
            dirty_a = update.dirty.files.len();
            project.update(&path, &text);
            let clock = Instant::now();
            let update = project.update(&path, &export);
            b.push(clock.elapsed());
            dirty_b = update.dirty.files.len();
            project.update(&path, &text);
        }
        let (a, b) = (median(a), median(b));
        let recheck = (us(b) - us(a)).max(0.0);
        total_recheck += recheck;
        // Per export: the share of importers a per-export cutoff would not recheck.
        total_saved += recheck * (1.0 - mean / importers.max(1) as f64);
        let short = path
            .strip_prefix(root.to_string_lossy().as_ref())
            .unwrap_or(&path);
        println!(
            "| `{short}` | {importers} | {} | {:.0} µs | {:.0} µs | {recheck:.0} µs | {dirty_a} / {dirty_b} | {mean:.1} ({max}) |",
            exports.len(),
            us(a),
            us(b)
        );
    }
    println!();
    println!(
        "importer rechecks over these hubs: {total_recheck:.0} µs per export change; a per-export cutoff would save all of it for an added export and about {total_saved:.0} µs for a changed one"
    );
}
