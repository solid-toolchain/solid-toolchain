//! `--watch`: the loaded project, fed by file-system notifications. Each batch of changes (events
//! within 30 ms of each other) goes through `Project::update`/`remove`, whose dirty set (after
//! the summary cutoff) names the only files whose results can have changed; of those, the files
//! whose printed results did change are printed.
//!
//! A `package.json`, `tsconfig*.json` or `jsconfig*.json` edit re-resolves the imports that read
//! it (`Project::invalidate`); one created or deleted re-resolves every import
//! (`Project::resolve_all`). Imports whose edges moved then load what they now name (packages,
//! files outside the root) and packages nothing imports any more are dropped.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};
use solid_project::{FileId, Update};

use crate::report::{FileReport, Report};
use crate::types::Types;
use crate::{Loaded, checked_file, ms};

/// A file whose edit changes how imports resolve.
fn resolution_config(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    name == "package.json"
        || ((name.starts_with("tsconfig") || name.starts_with("jsconfig"))
            && name.ends_with(".json"))
}

pub fn run(
    root: &Path,
    loaded: &mut Loaded,
    report: &Report,
    types: &mut Types,
    timings: bool,
) -> Result<(), String> {
    let (sender, receiver) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = sender.send(event);
    })
    .map_err(|error| format!("watch: {error}"))?;
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|error| format!("watch {}: {error}", root.display()))?;
    let (gitignore, _) = ignore::gitignore::Gitignore::new(root.join(".gitignore"));

    let mut last: HashMap<String, FileReport> = loaded
        .files()
        .map(|file| {
            let file_report = report.file(&loaded.project, file);
            (file_report.path.clone(), file_report)
        })
        .collect();
    eprintln!("solid-check: watching {}", root.display());

    loop {
        let Ok(first) = receiver.recv() else {
            return Ok(());
        };
        let mut paths: BTreeSet<PathBuf> = BTreeSet::new();
        // Configs edited, and whether one was created or removed.
        let mut configs: BTreeSet<PathBuf> = BTreeSet::new();
        let mut configs_moved = false;
        // Files the type layer's answers depend on (configurations, lockfiles, `.d.ts`).
        let mut environment: BTreeSet<PathBuf> = BTreeSet::new();
        let mut take = |event: notify::Result<notify::Event>| {
            if let Ok(event) = event {
                for path in &event.paths {
                    if resolution_config(path)
                        && !path
                            .components()
                            .any(|part| part.as_os_str() == "node_modules")
                    {
                        configs.insert(path.clone());
                        configs_moved |= matches!(
                            event.kind,
                            notify::EventKind::Create(_) | notify::EventKind::Remove(_)
                        );
                    }
                }
                for path in &event.paths {
                    if path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(solid_types::is_environment_file)
                        && !path
                            .components()
                            .any(|part| part.as_os_str() == "node_modules")
                    {
                        environment.insert(path.clone());
                    }
                }
                paths.extend(event.paths);
            }
        };
        take(first);
        while let Ok(event) = receiver.recv_timeout(Duration::from_millis(30)) {
            take(event);
        }
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| {
                checked_file(path)
                    && path.starts_with(root)
                    && !path.components().any(|part| {
                        part.as_os_str() == "node_modules" || part.as_os_str() == ".git"
                    })
                    && !gitignore
                        .matched_path_or_any_parents(path, false)
                        .is_ignore()
            })
            .collect();
        for path in &environment {
            types.environment_changed(path);
        }
        if paths.is_empty() && configs.is_empty() && environment.is_empty() {
            continue;
        }

        let start = Instant::now();
        let mut dirty: BTreeSet<FileId> = BTreeSet::new();
        let mut removed = Vec::new();
        let mut edited = Vec::new();
        let mut update_time = Duration::ZERO;
        // Files whose edges moved: they may now import something not loaded yet.
        let mut moved: Vec<FileId> = Vec::new();
        let mut absorb = |update: Update, dirty: &mut BTreeSet<FileId>| {
            moved.extend(update.change.edges.iter().map(|diff| diff.importer));
            moved.extend(update.change.roots.iter().copied());
            dirty.extend(update.dirty.files);
        };
        if !configs.is_empty() {
            let update_start = Instant::now();
            let names: Vec<String> = configs
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let update = if configs_moved {
                loaded.project.resolve_all()
            } else {
                loaded.project.invalidate(&names)
            };
            absorb(update, &mut dirty);
            update_time += update_start.elapsed();
            edited.extend(names.iter().map(|name| report.display(name).to_owned()));
        }
        let project = &mut loaded.project;
        for path in &paths {
            let name = path.to_string_lossy().into_owned();
            let known = project.graph().file(&name);
            match std::fs::read_to_string(path) {
                Ok(text) => {
                    if known.is_some_and(|file| project.text(file) == Some(text.as_str())) {
                        continue;
                    }
                    if known.is_none() {
                        types.files_changed();
                    }
                    let update_start = Instant::now();
                    let update = project.update(&name, &text);
                    update_time += update_start.elapsed();
                    absorb(update, &mut dirty);
                    edited.push(report.display(&name).to_owned());
                }
                Err(_) if known.is_some() => {
                    types.files_changed();
                    let update_start = Instant::now();
                    if let Some(update) = project.remove(&name) {
                        absorb(update, &mut dirty);
                    }
                    update_time += update_start.elapsed();
                    let shown = report.display(&name).to_owned();
                    last.remove(&shown);
                    removed.push(shown);
                }
                Err(_) => {}
            }
        }
        if edited.is_empty() && removed.is_empty() && environment.is_empty() {
            continue;
        }
        let update_start = Instant::now();
        moved.retain(|&file| loaded.project.graph().path(file).is_some());
        dirty.extend(loaded.complete(moved));
        update_time += update_start.elapsed();
        let types_start = Instant::now();
        dirty.extend(types.pass(loaded));
        let types_time = types_start.elapsed();
        let mut changed = Vec::new();
        for file in &dirty {
            let Some(path) = loaded.project.graph().path(*file) else {
                continue;
            };
            if loaded.packages.is_library(path) {
                continue;
            }
            let file_report = report.file(&loaded.project, *file);
            let before = last.get(&file_report.path);
            let unchanged = match before {
                Some(before) => before.human == file_report.human,
                None => file_report.human.is_empty(),
            };
            if !unchanged {
                changed.push(file_report.clone());
            }
            last.insert(file_report.path.clone(), file_report);
        }
        report.print_changed(&changed, &removed);
        if timings {
            eprintln!(
                "timings: {} ({} edited, {} removed): update {:.2} ms, types {:.2} ms, {} dirty, {} changed, total {:.2} ms",
                edited
                    .iter()
                    .chain(&removed)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
                edited.len(),
                removed.len(),
                ms(update_time),
                ms(types_time),
                dirty.len(),
                changed.len(),
                ms(start.elapsed())
            );
        }
    }
}
