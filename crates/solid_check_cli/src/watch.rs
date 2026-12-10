//! `--watch`: the loaded project, fed by file-system notifications. Batches gather events until
//! 30 ms of quiet or 250 ms of activity. Each batch goes through `Project::update`/`remove`, whose
//! dirty set (after the summary cutoff) names the only files whose results can have changed; of
//! those, the files whose printed results did change are printed.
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
//! A directory created or moved in is read once its batch gathered, and each file under it goes
//! through as if it had its own event (`solid_project::directory_files`): inotify never reports
//! a file written in a new directory before it watched it, and a directory moved in is one event.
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

/// How long a batch waits for one more event.
const QUIET: Duration = Duration::from_millis(30);
/// How long a batch gathers at most, from its first event.
const BATCH_LIMIT: Duration = Duration::from_millis(250);

/// Gathers a batch begun at `start`: each event that comes within [`QUIET`] of the one before,
/// until [`BATCH_LIMIT`] after `start`. Without the limit, activity that never pauses (a log
/// written in a watched ancestor or under the root) would postpone the batch for as long as it
/// lasts: inotify reports each write as it happens (FSEvents delivers in bursts, with pauses).
fn gather<T>(receiver: &mpsc::Receiver<T>, start: Instant, mut take: impl FnMut(T)) {
    let deadline = start + BATCH_LIMIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        let Ok(event) = receiver.recv_timeout(left.min(QUIET)) else {
            return;
        };
        take(event);
    }
}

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

/// Whether `path`, in an event of `kind`, is a directory removed or renamed from: gone, and
/// reported as a folder or named with no extension (a backend may not say which it was).
fn gone_directory(kind: &notify::EventKind, path: &Path) -> bool {
    match kind {
        notify::EventKind::Remove(notify::event::RemoveKind::Folder) => !path.exists(),
        notify::EventKind::Remove(_)
        | notify::EventKind::Modify(notify::event::ModifyKind::Name(_)) => {
            !path.exists() && path.extension().is_none()
        }
        _ => false,
    }
}

/// The configuration as watch mode follows it.
pub struct Settings<'a> {
    /// The configuration file (it may not exist).
    pub path: PathBuf,
    /// The resolver's options in effect.
    pub resolve: ResolveOptions,
    /// Reads the configuration again, flags applied: the rules and the resolver's options.
    pub reload: &'a dyn Fn() -> Result<(Config, ResolveOptions), String>,
    /// The configuration in effect.
    pub config: Config,
    /// The program fact under a configuration, over the project as it holds its files
    /// (`solid_project::instrumentation::program`).
    pub fact: &'a dyn Fn(&Config, &Loaded) -> solid_project::instrumentation::Program,
}

/// Whether an event at `path` may move the program fact
/// (`solid_project::instrumentation`): a module, a page, a manifest or a lockfile, anywhere
/// (a package's under `node_modules` included, not the bundlers' caches there), or a directory
/// (a package installed or removed).
fn moves_program(path: &Path) -> bool {
    if path.components().any(|part| {
        let part = part.as_os_str();
        part == ".git" || part == ".vite" || part == ".cache"
    }) {
        return false;
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    match name.rsplit_once('.') {
        None => true,
        Some((_, extension)) => {
            matches!(
                extension,
                "js" | "mjs"
                    | "cjs"
                    | "jsx"
                    | "ts"
                    | "mts"
                    | "cts"
                    | "tsx"
                    | "tsrx"
                    | "html"
                    | "htm"
            ) || matches!(
                name,
                "package.json"
                    | "package-lock.json"
                    | "pnpm-lock.yaml"
                    | "yarn.lock"
                    | "bun.lock"
                    | "bun.lockb"
                    | ".gitignore"
            )
        }
    }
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
        let batch_start = Instant::now();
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
        // Whether the program fact may have moved (`moves_program`).
        let mut program_moved = false;
        // Takes an event in; the paths it created or renamed to (those that are directories
        // are read once the batch gathered, below), and the directories it removed or renamed
        // from (the project's files under them are taken as removed).
        let mut take = |event: notify::Result<notify::Event>| -> (Vec<PathBuf>, Vec<PathBuf>) {
            let mut created = Vec::new();
            let mut gone = Vec::new();
            if let Ok(event) = event {
                program_moved |= event.paths.iter().any(|path| moves_program(path));
                // The configuration file, or a file that moves what the root's Vite config
                // proves of Solid's compiles (`Config::with_vite`): a config of Vite or Vitest,
                // a manifest, a workspace's marker, an ignore file, code naming Vite (a
                // programmatic build); a directory moved in, or moved out or removed (gone, one
                // with no extension: FSEvents reports `rm -rf` of a directory as the directory
                // alone), which may bring one into or out of the walk; or a repository's `.git`
                // created or removed at the root or above it (`compile::repository`). A
                // directory created or moved in is read once the batch gathered (below). What is
                // reloaded rechecks nothing unless the checks it gives differ.
                settings_changed |= event.paths.iter().any(|path| {
                    *path == settings.path
                        || (path.file_name() == Some(std::ffi::OsStr::new(".git"))
                            && path.parent().is_some_and(|parent| root.starts_with(parent))
                            && matches!(
                                event.kind,
                                notify::EventKind::Create(_)
                                    | notify::EventKind::Remove(_)
                                    | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                            ))
                        || (path.starts_with(root)
                            && !path
                                .components()
                                .any(|part| part.as_os_str() == "node_modules")
                            && (path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .is_some_and(solid_project::builds::compile::is_host_input)
                                || solid_project::builds::compile::code_names_host(path)
                                || (matches!(
                                    event.kind,
                                    notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                                ) && path.is_dir())
                                || gone_directory(&event.kind, path)))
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
                if matches!(
                    event.kind,
                    notify::EventKind::Create(_)
                        | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                ) {
                    created.extend(event.paths.iter().cloned());
                }
                gone.extend(
                    event
                        .paths
                        .iter()
                        .filter(|path| path.starts_with(root) && gone_directory(&event.kind, path))
                        .cloned(),
                );
                paths.extend(event.paths);
            }
            (created, gone)
        };
        let (created, gone) = take(first);
        let mut created: BTreeSet<PathBuf> = created.into_iter().collect();
        let mut gone: BTreeSet<PathBuf> = gone.into_iter().collect();
        gather(&receiver, batch_start, |event| {
            let (more_created, more_gone) = take(event);
            created.extend(more_created);
            gone.extend(more_gone);
        });
        // A directory created or moved in: its files, read from the disk, go through as if
        // each had its own event, which may not have come (`solid_project::directory_files`).
        // A later write comes as its own event once the watcher watches the directory; a
        // file heard twice is read the same.
        let mut read: Vec<PathBuf> = Vec::new();
        for path in created {
            if read.iter().any(|dir| path.starts_with(dir))
                || !path.starts_with(root)
                || path
                    .components()
                    .any(|part| part.as_os_str() == "node_modules" || part.as_os_str() == ".git")
                // Not a link: the walk (`compile::sole_vite_app`) follows none.
                || !std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir())
            {
                continue;
            }
            read.push(path);
        }
        for dir in &read {
            for file in solid_project::directory_files(dir) {
                let _ = take(Ok(notify::Event::new(notify::EventKind::Create(
                    notify::event::CreateKind::File,
                ))
                .add_path(file)));
            }
        }
        // A directory removed or moved out, whose files' own events may not have come: the
        // project's files under it go through as gone (they no longer read).
        for dir in &gone {
            let graph = loaded.project.graph();
            paths.extend(
                graph
                    .files()
                    .filter_map(|file| graph.path(file))
                    .map(Path::new)
                    .filter(|file| file.starts_with(dir))
                    .map(Path::to_path_buf),
            );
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
            && !program_moved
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
                    let program = (settings.fact)(&config, loaded);
                    let checks = config
                        .checks()
                        .resolved_with(resolve.platform, resolve.conditions.as_deref())
                        .with_program(&program);
                    settings.config = config;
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
        if program_moved || !edited.is_empty() || !removed.is_empty() {
            // The program fact over the project as it now holds its files: where it moved,
            // every file is checked again under it.
            let update_start = Instant::now();
            let program = (settings.fact)(&settings.config, loaded);
            if let Some(current) = loaded.project.checks()
                && (current.render.uninstrumented != program.uninstrumented
                    || current.clone().with_program(&program) != *current)
            {
                let checks = current.clone().with_program(&program);
                loaded.project.set_checks(Some(checks));
                dirty.extend(loaded.project.graph().files());
                edited.push("(the program's instrumentation fact)".to_owned());
            }
            update_time += update_start.elapsed();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Events that never pause (one each millisecond, for up to 20 s) end the batch at the
    /// limit, not when they stop (#310: a batch waiting on a quiet that never came).
    #[test]
    fn a_batch_ends_though_its_events_never_pause() {
        let (sender, receiver) = mpsc::channel();
        // The first one before the batch, whatever the noise thread's start (under load).
        sender.send(()).unwrap();
        let (stop, stopped) = mpsc::channel::<()>();
        let noise = std::thread::spawn(move || {
            let end = Instant::now() + Duration::from_secs(20);
            while Instant::now() < end && stopped.try_recv() == Err(mpsc::TryRecvError::Empty) {
                let _ = sender.send(());
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let start = Instant::now();
        let mut events = 0;
        gather(&receiver, start, |()| events += 1);
        let took = start.elapsed();
        drop(stop);
        noise.join().unwrap();
        assert!(events > 0);
        assert!(took < Duration::from_secs(10), "{took:?}");
    }

    /// Events within the quiet of each other are one batch, in their order; the batch ends at
    /// the first quiet, before an event after it.
    #[test]
    fn a_batch_gathers_until_a_quiet() {
        let (sender, receiver) = mpsc::channel();
        for event in [1, 2, 3] {
            sender.send(event).unwrap();
        }
        let mut events = Vec::new();
        gather(&receiver, Instant::now(), |event| events.push(event));
        assert_eq!(events, [1, 2, 3]);
        sender.send(4).unwrap();
        let mut next = Vec::new();
        gather(&receiver, Instant::now(), |event| next.push(event));
        assert_eq!(next, [4]);
    }
}
