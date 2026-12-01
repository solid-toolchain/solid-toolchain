//! `--watch`: the loaded project, fed by file-system notifications. Each batch of changes (events
//! within 30 ms of each other) goes through `Project::update`/`remove`, whose dirty set (after
//! the summary cutoff) names the only files whose results can have changed; of those, the files
//! whose printed results did change are printed.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};
use solid_project::{FileId, Project, RelativeResolver};

use crate::report::{FileReport, Report};
use crate::{checked_file, ms};

pub fn run(
    root: &Path,
    project: &mut Project<RelativeResolver>,
    report: &Report,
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

    let mut last: HashMap<String, FileReport> = project
        .graph()
        .files()
        .map(|file| {
            let file_report = report.file(project, file);
            (file_report.path.clone(), file_report)
        })
        .collect();
    eprintln!("solid-check: watching {}", root.display());

    loop {
        let Ok(first) = receiver.recv() else {
            return Ok(());
        };
        let mut paths: BTreeSet<PathBuf> = BTreeSet::new();
        let mut take = |event: notify::Result<notify::Event>| {
            if let Ok(event) = event {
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
        if paths.is_empty() {
            continue;
        }

        let start = Instant::now();
        let mut dirty: BTreeSet<FileId> = BTreeSet::new();
        let mut removed = Vec::new();
        let mut edited = Vec::new();
        let mut update_time = Duration::ZERO;
        for path in &paths {
            let name = path.to_string_lossy().into_owned();
            let known = project.graph().file(&name);
            match std::fs::read_to_string(path) {
                Ok(text) => {
                    if known.is_some_and(|file| project.text(file) == Some(text.as_str())) {
                        continue;
                    }
                    let update_start = Instant::now();
                    let update = project.update(&name, &text);
                    update_time += update_start.elapsed();
                    dirty.extend(update.dirty.files);
                    edited.push(report.display(&name).to_owned());
                }
                Err(_) if known.is_some() => {
                    let update_start = Instant::now();
                    if let Some(update) = project.remove(&name) {
                        dirty.extend(update.dirty.files);
                    }
                    update_time += update_start.elapsed();
                    let shown = report.display(&name).to_owned();
                    last.remove(&shown);
                    removed.push(shown);
                }
                Err(_) => {}
            }
        }
        if edited.is_empty() && removed.is_empty() {
            continue;
        }
        let mut changed = Vec::new();
        for file in &dirty {
            if project.graph().path(*file).is_none() {
                continue;
            }
            let file_report = report.file(project, *file);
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
                "timings: {} ({} edited, {} removed): update {:.2} ms, {} dirty, {} changed, total {:.2} ms",
                edited
                    .iter()
                    .chain(&removed)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
                edited.len(),
                removed.len(),
                ms(update_time),
                dirty.len(),
                changed.len(),
                ms(start.elapsed())
            );
        }
    }
}
