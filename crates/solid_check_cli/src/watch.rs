//! `--watch`: the loaded project, fed by file-system notifications. Each batch of changes (events
//! within 30 ms of each other) goes through `Project::update`/`remove`, whose dirty set (after
//! the summary cutoff) names the only files whose results can have changed; of those, the files
//! whose printed results did change are printed.
//!
//! A `package.json`, `tsconfig*.json` or `jsconfig*.json` edit, or one of a file a config
//! `extends` whatever its name, re-resolves the imports that read it (`Project::invalidate`); one
//! created, deleted or renamed to or from re-resolves every import (`Project::resolve_all`).
//! An event that can change the TypeScript coverage (`Resolver::reads_config`: a file it read, a
//! config of any name, a JSON file that now names an option, a marker, a cache tag, a directory
//! moved in or out) decides it again from scratch; a JSON write that says nothing (a build's in
//! a gitignored directory) does not. What it read outside the root is compared for edits once
//! per batch, begun at its first event (`NodeResolver::begin_refresh`) and waited for by its
//! update (`Resolver::refresh_programs`), which compares again when the batch began longer than
//! the refresh window before it.
//! Imports whose edges moved then load what they now name (packages, files outside the root)
//! and packages nothing imports any more are dropped.
//!
//! The configuration file (`--config`, else the root's `solid-check.json`; its directory is
//! watched too when it is outside the root), and the root's Vite config (the output mode it
//! declares to Solid's plugin), are read again when edited, created or removed, with the `--rule` and resolution flags applied over it as at startup: new levels
//! recompute every file's results (`Project::set_checks`), and a changed `resolve` section
//! replaces the resolver (`Project::set_resolver`). A configuration that does not read (bad
//! JSON, an unknown preset, rule or level, an explicit `--config` removed) is reported on
//! stderr and the previous one stays.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};
use solid_project::config::Config;
use solid_project::{FileId, Resolver, Update};
use solid_resolve::{NodeResolver, ResolveOptions};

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

/// The configuration as watch mode follows it.
pub struct Settings<'a> {
    /// The configuration file (it may not exist).
    pub path: PathBuf,
    /// The resolver's options in effect.
    pub resolve: ResolveOptions,
    /// Reads the configuration again, flags applied: the rules and the resolver's options.
    pub reload: &'a dyn Fn() -> Result<(Config, ResolveOptions), String>,
}

pub fn run(
    root: &Path,
    loaded: &mut Loaded,
    report: &Report,
    types: &mut Types,
    mut settings: Settings<'_>,
    timings: bool,
) -> Result<(), String> {
    let (sender, receiver) = mpsc::channel();
    // No open events: notify's default reports them on inotify (Linux), and deciding an event
    // opens files and lists directories (`Resolver::reads_config`, a directory's walk): its own
    // reads would be heard as new events, and a batch would never end (rev7-pr38 CI). A
    // close after a write is kept; every other backend reports no open anyway.
    let mut watcher = notify::RecommendedWatcher::new(
        move |event| {
            let _ = sender.send(event);
        },
        notify::Config::default()
            .with_event_kinds(notify::EventKindMask::CORE | notify::EventKindMask::ACCESS_CLOSE),
    )
    .map_err(|error| format!("watch: {error}"))?;
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|error| format!("watch {}: {error}", root.display()))?;
    // The root's ancestors, each alone: a TypeScript config created or edited there changes the
    // coverage (`Resolver::reads_config`). Best effort; an unwatchable one is still
    // checked before each update (`Resolver::refresh_programs`).
    for ancestor in root.ancestors().skip(1) {
        let _ = watcher.watch(ancestor, RecursiveMode::NonRecursive);
    }
    // The configuration's directory, by its real path (the events carry real paths).
    if let Some(dir) = settings.path.parent()
        && let Ok(dir) = std::fs::canonicalize(dir)
    {
        if let Some(name) = settings.path.file_name() {
            settings.path = dir.join(name);
        }
        if !dir.starts_with(root) {
            watcher
                .watch(&dir, RecursiveMode::NonRecursive)
                .map_err(|error| format!("watch {}: {error}", dir.display()))?;
        }
    }
    let (gitignore, _) = ignore::gitignore::Gitignore::new(root.join(".gitignore"));

    let mut last: HashMap<String, FileReport> = loaded
        .files()
        .map(|file| {
            let file_report = report.file(&loaded.project, file);
            (file_report.path.clone(), file_report)
        })
        .collect();
    eprintln!("solid-check: watching {}", root.display());
    // The last configuration error printed: one save can arrive as several events (a truncate,
    // then the write), and the same broken file is reported once.
    let mut config_error: Option<String> = None;

    loop {
        let Ok(first) = receiver.recv() else {
            return Ok(());
        };
        // What the coverage read outside the root, compared while the batch gathers: the update
        // waits for it and answers as of the batch's start, unless that start is older than the
        // refresh window (then it compares again: `Resolver::refresh_programs`).
        loaded.project.graph().resolver().begin_refresh();
        let mut paths: BTreeSet<PathBuf> = BTreeSet::new();
        // Configs edited, and whether one was created or removed.
        let mut configs: BTreeSet<PathBuf> = BTreeSet::new();
        let mut configs_moved = false;
        // The configuration file, edited, created or removed.
        let mut settings_changed = false;
        // Files the type layer's answers depend on (configurations, lockfiles, `.d.ts`).
        let mut environment: BTreeSet<PathBuf> = BTreeSet::new();
        let mut take = |event: notify::Result<notify::Event>| {
            if let Ok(event) = event {
                // The configuration file, or a file that moves what the root's Vite config
                // proves of Solid's compiles (`Config::with_vite`): a config of Vite or Vitest,
                // a manifest, a workspace's marker, an ignore file, code naming Vite (a
                // programmatic build); or a directory moved in or out (gone, one with no
                // extension), which may bring one into the walk. (A directory created is empty:
                // what is written in it comes as its own events.) What is reloaded rechecks
                // nothing unless the checks it gives differ.
                settings_changed |= event.paths.iter().any(|path| {
                    *path == settings.path
                        || (path.starts_with(root)
                            && !path
                                .components()
                                .any(|part| part.as_os_str() == "node_modules")
                            && (path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .is_some_and(solid_project::builds::compile::is_host_input)
                                || solid_project::builds::compile::code_names_vite(path)
                                || (matches!(
                                    event.kind,
                                    notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                                ) && (path.is_dir()
                                    || (!path.exists() && path.extension().is_none())))))
                });
                for path in &event.paths {
                    let name = path.to_string_lossy();
                    let resolution = resolution_config(path)
                        && !path
                            .components()
                            .any(|part| part.as_os_str() == "node_modules");
                    // A file the coverage was read from, or one that can change it (a config of
                    // any name, a marker, a directory moved in or out, a cache tag): decided
                    // again from scratch. A JSON write that says nothing (a build's) is not.
                    let resolver = loaded.project.graph().resolver();
                    if resolution || resolver.reads_config(&name) {
                        configs.insert(path.clone());
                        // Created, removed, or renamed to or from (an atomic save).
                        configs_moved |= resolution
                            && matches!(
                                event.kind,
                                notify::EventKind::Create(_)
                                    | notify::EventKind::Remove(_)
                                    | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                            );
                    }
                }
                for path in &event.paths {
                    // By name, or a config an `extends` chain reaches (`./base.json`).
                    if (path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(solid_types::is_environment_file)
                        && !path
                            .components()
                            .any(|part| part.as_os_str() == "node_modules"))
                        || types.extends_to(path)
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
        // Files outside what the project holds (`Project::disk_changed`, which reads each for
        // what it may move): a module file (a `.mjs`, a gitignored emit) beside one a constant
        // is read through can make its specifier name one file or two; an `index.html`, a
        // `package.json` or a file of an app's public directory may move which builds load a
        // module (the build fact).
        let beside: Vec<String> = paths
            .iter()
            .filter(|path| {
                path.starts_with(root)
                    && !path.components().any(|part| {
                        part.as_os_str() == "node_modules" || part.as_os_str() == ".git"
                    })
            })
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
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
            // The program reads it again (a config whose options it merged).
            loaded.project.types_changed(&path.to_string_lossy());
        }
        if paths.is_empty()
            && beside.is_empty()
            && configs.is_empty()
            && environment.is_empty()
            && !settings_changed
        {
            continue;
        }

        let start = Instant::now();
        let mut dirty: BTreeSet<FileId> = BTreeSet::new();
        let mut removed = Vec::new();
        let mut edited = Vec::new();
        let mut update_time = Duration::ZERO;
        // Files whose edges moved: they may now import something not loaded yet.
        let mut moved: Vec<FileId> = Vec::new();
        // Every file, after the resolver changed.
        let mut reresolved: Vec<FileId> = Vec::new();
        let mut absorb = |update: Update, dirty: &mut BTreeSet<FileId>| {
            moved.extend(update.change.edges.iter().map(|diff| diff.importer));
            moved.extend(update.change.roots.iter().copied());
            dirty.extend(update.dirty.files);
        };
        if settings_changed {
            // A save is often a truncate then a write, and some platforms (inotify) report the
            // truncate on its own: a failed load is retried for a moment before it is reported,
            // so a half-written file is not taken for an invalid one.
            let mut reloaded = (settings.reload)();
            for _ in 0..5 {
                if reloaded.is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
                reloaded = (settings.reload)();
            }
            match reloaded {
                Ok((config, resolve)) => {
                    config_error = None;
                    for warning in &config.warnings {
                        eprintln!("solid-check: warning: {warning}");
                    }
                    let update_start = Instant::now();
                    let checks = config
                        .checks()
                        .resolved_with(resolve.platform, resolve.conditions.as_deref());
                    // Nothing moved (a directory or a manifest written that says nothing new):
                    // nothing to check again. The checks' equality covers every field, every
                    // rule's options included.
                    if resolve == settings.resolve && loaded.project.checks() == Some(&checks) {
                        update_time += update_start.elapsed();
                    } else {
                        let all: Vec<FileId> = loaded.project.graph().files().collect();
                        if resolve != settings.resolve {
                            let update = loaded.project.set_resolver(
                                NodeResolver::new(resolve.clone()).with_observed_workspace(
                                    vec![root.to_owned()],
                                    vec![root.to_owned()],
                                ),
                            );
                            settings.resolve = resolve;
                            absorb(update, &mut dirty);
                            // Any import may now name a file to load.
                            reresolved.extend(all.iter().copied());
                        }
                        loaded.project.set_checks(Some(checks));
                        dirty.extend(all);
                        update_time += update_start.elapsed();
                        edited.push(report.display(&settings.path.to_string_lossy()).to_owned());
                    }
                }
                Err(error) => {
                    let error = error.to_string();
                    if config_error.as_ref() != Some(&error) {
                        eprintln!("solid-check: {error}; the previous configuration stays");
                        config_error = Some(error);
                    }
                }
            }
        }
        if !configs.is_empty() {
            let update_start = Instant::now();
            let names: Vec<String> = configs
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let update = if configs_moved {
                // The type layer reads them too: the next batch has it read them again.
                for name in &names {
                    loaded.project.types_changed(name);
                }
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
        {
            // What the project does not hold (the files it holds went through `update` and
            // `remove`, which ask the same).
            let others: Vec<&str> = beside
                .iter()
                .map(String::as_str)
                .filter(|path| loaded.project.graph().file(path).is_none())
                .collect();
            if !others.is_empty() {
                let update = loaded.project.disk_changed(&others);
                if !update.dirty.files.is_empty() {
                    edited.extend(others.iter().map(|name| report.display(name).to_owned()));
                }
                absorb(update, &mut dirty);
            }
        }
        if edited.is_empty() && removed.is_empty() && environment.is_empty() {
            continue;
        }
        let update_start = Instant::now();
        moved.extend(reresolved);
        moved.retain(|&file| loaded.project.graph().path(file).is_some());
        dirty.extend(loaded.complete(moved));
        update_time += update_start.elapsed();
        let types_start = Instant::now();
        dirty.extend(types.pass(loaded));
        types.notices(loaded);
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
