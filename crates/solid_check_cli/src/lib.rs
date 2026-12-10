//! `solid-check`: checks every JSX/TSX/JS/TS file of a project with the compiler's rules (D6)
//! and the cross-module rules, over the project host (`solid_project`, ARCHITECTURE.md D10).
//! See the crate README for usage.

mod report;
mod types;
mod watch;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use solid_project::config::{self, Config};
use solid_project::instrumentation;
use solid_project::{Contents, FileId, ImportKind, Project, Target};
use solid_resolve::{NodeResolver, Packages, Platform, ResolveOptions, Source};

use crate::report::{Format, Report};

const USAGE: &str = "usage: solid-check [<dir>] [options]

Checks every .jsx/.tsx/.js/.ts file (and .tsrx, in a build with TSRX) under <dir> (default: the
current directory), respecting .gitignore, with the compiler's rules and the cross-module rules.

options:
  --format human|json    output format (default: human)
  --config <file>        rule configuration (default: <dir>/solid-check.json when present;
                         without one, the solid/v2-strict preset)
  --rule <id>=<level>    set a rule's level: off, warn or error, or 0, 1 or 2 (repeatable;
                         wins over --config)
  --render <json>        what the project builds, as the configuration's `render` object
                         (e.g. '{\"hydratable\":false}'): each field it
                         sets wins over the file's and the Vite config's (repeatable)
  --server-directive <d> the directive the project's server-function pass extracts, or
                         `false` when none runs (wins over the file's `serverDirective`)
  --deny-warnings        exit with 1 when there is any warning too
  --watch                keep the project loaded and recheck on every file change, printing
                         only the files whose results changed
  --timings              print load and per-edit timings, and how imports resolved, to stderr
  --no-resolve           resolve relative imports only (packages and path aliases are external)
  --platform <name>      browser (default) or node: the default package.json exports conditions
  --conditions <a,b,..>  the package.json exports/imports conditions, replacing the platform's
  --no-packages          do not summarize the node_modules packages project files import
  --no-cache             neither read nor write the persistent cache (each file's results and
                         the packages' summaries by content, in node_modules/.cache/solid-check
                         or the platform's cache directory; SOLID_CHECK_CACHE_DIR sets it)
  --no-types             do not ask the type layer (tsrs, in process): the rules decide from
                         the compiler's facts alone, as without a type layer
  --eager-packages       resolve every import and summarize every package module project
                         files import, not only what a cross-module rule needs (the same
                         diagnostics; for comparison)
  --list-rules           list eslint-plugin-solid's rules, their level in each preset, and
                         which ones solid-check ships; then exit
  -h, --help             this text

exit code: 0 when no error (and with --deny-warnings no warning) was reported, 1 otherwise,
2 on a usage or I/O error.";

struct Args {
    root: PathBuf,
    format: Format,
    config: Option<PathBuf>,
    rules: Vec<String>,
    /// `--render` objects, in order.
    render: Vec<String>,
    server_directive: Option<String>,
    deny_warnings: bool,
    watch: bool,
    timings: bool,
    no_resolve: bool,
    platform: Option<Platform>,
    conditions: Option<Vec<String>>,
    no_packages: bool,
    eager_packages: bool,
    no_cache: bool,
    no_types: bool,
}

/// The project the CLI keeps: the store over the resolver, and the packages it loaded.
pub(crate) struct Loaded {
    pub project: Project<NodeResolver>,
    pub packages: Packages,
    /// Resolve every import and load every package module project files import
    /// (`--eager-packages`), instead of only what a cross-module rule's resolution steps
    /// through.
    pub eager: bool,
}

impl Loaded {
    /// The project's own files (not the packages' modules loaded for their summaries).
    pub fn files(&self) -> impl Iterator<Item = FileId> + '_ {
        let graph = self.project.graph();
        graph.files().filter(|&file| {
            !graph
                .path(file)
                .is_some_and(|path| self.packages.is_library(path))
        })
    }

    /// Loads what the given files' imports resolve to and the project does not hold (files
    /// outside the root or ignored, summarized without checks), the packages' modules the
    /// cross-module rules need (every one with `--eager-packages`), then drops the packages
    /// nothing imports any more; the dirty files of every edit.
    pub fn complete(&mut self, from: impl IntoIterator<Item = FileId>) -> Vec<FileId> {
        let mut updates = if self.eager {
            self.packages
                .load(&mut self.project, from, |_| Source::Library)
        } else {
            self.packages
                .load_lazy(&mut self.project, from, |_| Source::Library)
        };
        updates.extend(self.packages.prune(&mut self.project));
        updates
            .into_iter()
            .flat_map(|update| update.dirty.files)
            .collect()
    }
}

fn parse_args(given: impl IntoIterator<Item = String>) -> Result<Option<Args>, String> {
    let mut args = Args {
        root: PathBuf::from("."),
        format: Format::Human,
        config: None,
        rules: Vec::new(),
        render: Vec::new(),
        server_directive: None,
        deny_warnings: false,
        watch: false,
        timings: false,
        no_resolve: false,
        platform: None,
        conditions: None,
        no_packages: false,
        eager_packages: false,
        no_cache: false,
        no_types: false,
    };
    let mut root = None;
    let mut it = given.into_iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} expects a value"));
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "--list-rules" => {
                println!("{}", config::list_rules());
                return Ok(None);
            }
            "--format" => {
                args.format = match value("--format")?.as_str() {
                    "human" => Format::Human,
                    "json" => Format::Json,
                    other => return Err(format!("unknown format `{other}`")),
                }
            }
            "--config" => args.config = Some(PathBuf::from(value("--config")?)),
            "--rule" => args.rules.push(value("--rule")?),
            "--render" => args.render.push(value("--render")?),
            "--server-directive" => args.server_directive = Some(value("--server-directive")?),
            "--deny-warnings" => args.deny_warnings = true,
            "--watch" => args.watch = true,
            "--timings" => args.timings = true,
            "--no-resolve" => args.no_resolve = true,
            "--no-packages" => args.no_packages = true,
            "--eager-packages" => args.eager_packages = true,
            "--no-cache" => args.no_cache = true,
            "--no-types" => args.no_types = true,
            "--platform" => {
                let name = value("--platform")?;
                args.platform = Some(
                    Platform::parse(&name)
                        .ok_or_else(|| format!("unknown platform `{name}` (browser or node)"))?,
                );
            }
            "--conditions" => {
                args.conditions = Some(
                    value("--conditions")?
                        .split(',')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                        .collect(),
                );
            }
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`")),
            other => {
                if root.replace(PathBuf::from(other)).is_some() {
                    return Err("only one directory can be checked".to_owned());
                }
            }
        }
    }
    if let Some(root) = root {
        args.root = root;
    }
    Ok(Some(args))
}

/// The binary's entry: `solid-check` here, and the types workspace's (`tools/types`), which
/// links the type layer first.
pub fn main() -> ExitCode {
    main_with(std::env::args().skip(1))
}

/// [`main`] with the arguments given (the program's name left out): what crash parity runs in a
/// child process, on a thread of the main thread's stack (`solid_scaling/tests/crash_parity.rs`).
pub fn main_with(args: impl IntoIterator<Item = String>) -> ExitCode {
    match run(args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("solid-check: {error}");
            ExitCode::from(2)
        }
    }
}

fn run(args: impl IntoIterator<Item = String>) -> Result<ExitCode, String> {
    let Some(args) = parse_args(args)? else {
        return Ok(ExitCode::SUCCESS);
    };
    let root = std::fs::canonicalize(&args.root)
        .map_err(|error| format!("{}: {error}", args.root.display()))?;
    let config = load_config(&args, &root)?;
    for warning in &config.warnings {
        eprintln!("solid-check: warning: {warning}");
    }
    let options = resolve_options(&args, &config);

    let start = Instant::now();
    // The persistent cache: each file's results and the packages' summaries by content, and
    // the digests of files unchanged since they were last read (the walk reads only the
    // others).
    let cache = if args.no_cache {
        None
    } else {
        solid_cache::DiskCache::for_root(&root).map(Arc::new)
    };
    let (contents, environment, json) = walk(&root, cache.as_deref());
    // The workspace's TypeScript programs (the coverage fact), from the walk's JSON files, read
    // only when a rule asks a JavaScript file's coverage; `--watch` hears every event under the
    // root.
    let resolver = NodeResolver::new(options.clone())
        .with_walked_workspace(json, args.watch.then(|| vec![root.clone()]));
    let walked = start.elapsed();
    // Whether a module of the program reaches one of Solid's hooks (`RenderConfig::uninstrumented`,
    // refuted only so: the ruling of 2026-12-10): over the walk's files and what they load.
    let program_start = Instant::now();
    let memo = instrumentation::Memo::new();
    let program = instrumentation::program(
        &root,
        &config,
        &contents,
        &resolver,
        cache
            .as_deref()
            .map(|cache| cache as &dyn solid_project::cache::Store),
        &memo,
    );
    let programmed = program_start.elapsed();
    let load_start = Instant::now();
    let answers_types = !args.no_types && solid_types::linked().is_some();
    let mut loaded = Loaded {
        project: Project::with_checks(resolver, {
            let mut checks = program.stamp(
                config
                    .checks()
                    .resolved_with(options.platform, options.conditions.as_deref()),
            );
            // The type layer answers the type questions: the grants only it can make are asked.
            checks.answers_types = answers_types;
            checks
        }),
        packages: Packages::new(),
        eager: args.eager_packages,
    };
    // A `.tsrx` file's fixes are checked to load again (a lowering each) only when printed:
    // the JSON prints them (checked as each file is processed, so the cache keeps the
    // answer); the human format, `--watch` included, never asks.
    loaded
        .project
        .set_fix_checks_on_request(args.format != Format::Json);
    // Likewise a fix offered only where the edited file type-checks (`Ask::Verify`): typed
    // (an overlay and a check of the file each) only where printed.
    loaded.project.set_typed_fixes(args.format == Format::Json);
    loaded.project.set_reader(Some(Arc::new(|path: &str| {
        std::fs::read_to_string(path).ok()
    })));
    if let Some(cache) = &cache {
        let store: Arc<dyn solid_project::cache::Store> = cache.clone();
        loaded.project.set_store(Some(Arc::clone(&store)));
        loaded.packages.set_store(Some(store));
    }
    let file_count = contents.len();
    let unread = contents
        .iter()
        .filter(|(_, contents)| matches!(contents, Contents::Unread(_)))
        .count();
    loaded.project.update_many_contents(contents);
    let checked = load_start.elapsed();
    let packages_start = Instant::now();
    let files: Vec<FileId> = loaded.project.graph().files().collect();
    loaded.complete(files);
    let packaged = packages_start.elapsed();
    // The type layer, for what the facts could not decide (D12): created on its first question.
    let mut types = types::Types::new(!args.no_types, &root, environment);
    types.pass(&mut loaded);
    types.notices(&loaded);
    // The texts of the files with something to print, read to locate it: a file changed on
    // disk since the walk is checked again with its new text first.
    loop {
        let reported: Vec<FileId> = loaded
            .files()
            .filter(|&file| !loaded.project.diagnostics(file).is_empty())
            .collect();
        let updates = loaded.project.read_unread(&reported);
        if updates.is_empty() {
            break;
        }
        let dirty: Vec<FileId> = updates
            .into_iter()
            .flat_map(|update| update.dirty.files)
            .collect();
        loaded.complete(dirty);
    }

    let report = Report::new(&root, args.format);
    let counts = report.print_all(&loaded);
    let cache_start = Instant::now();
    let flushed = cache
        .as_ref()
        .map(|cache| (cache.path().to_owned(), cache.flush()));
    let cached = cache_start.elapsed();
    if let Some((path, Err(error))) = &flushed {
        eprintln!("solid-check: cache {}: {error}", path.display());
    }
    if args.timings {
        let cache = match &flushed {
            None => "cache off".to_owned(),
            Some((_, Ok(flushed))) if flushed.written => format!(
                "cache written {:.1} ms ({} entries, {} KB)",
                ms(cached),
                flushed.entries,
                flushed.bytes / 1024
            ),
            Some((_, Ok(flushed))) => format!("cache unchanged ({} entries)", flushed.entries),
            Some((_, Err(_))) => "cache not written".to_owned(),
        };
        eprintln!(
            "timings: {} files ({} unread), walk and read {:.1} ms, load and check {:.1} ms, packages {:.1} ms, {}, {}, total {:.1} ms",
            file_count,
            unread,
            ms(walked),
            ms(checked),
            ms(packaged),
            types.timings(),
            cache,
            ms(start.elapsed())
        );
        // The imports deferred until a question needed them are worked out to be counted
        // (after the timings: the count is not part of a check).
        let files: Vec<FileId> = loaded.files().collect();
        for file in files {
            let specifiers: Vec<String> = loaded
                .project
                .graph()
                .deferred(file)
                .map(|record| record.specifier.clone())
                .collect();
            for specifier in specifiers {
                loaded.project.resolve_deferred(file, &specifier);
            }
        }
        eprintln!("imports: {}", ImportCounts::of(&loaded));
        print_program(&program, programmed);
    }
    if args.watch {
        let reload = || {
            let config = load_config(&args, &root)?;
            let options = resolve_options(&args, &config);
            Ok((config, options))
        };
        let fact = |config: &Config, loaded: &Loaded| {
            // The project's own files as it holds them now (an edit applied), and what they
            // load, read again (a package installed or removed, a lockfile written).
            let contents: Vec<(String, Contents)> = loaded
                .files()
                .filter_map(|file| {
                    let path = loaded.project.graph().path(file)?;
                    checked_file(Path::new(path)).then(|| {
                        let text = loaded.project.text(file).unwrap_or_default();
                        (path.to_owned(), Contents::Text(text.to_owned()))
                    })
                })
                .collect();
            instrumentation::program(
                &root,
                config,
                &contents,
                loaded.project.graph().resolver(),
                None,
                &memo,
            )
        };
        let settings = watch::Settings {
            path: config_path(&args, &root),
            resolve: options,
            reload: &reload,
            config,
            fact: &fact,
        };
        watch::run(
            &root,
            &mut loaded,
            &report,
            &mut types,
            settings,
            args.timings,
        )?;
    }
    let failed = counts.errors > 0 || (args.deny_warnings && counts.warnings > 0);
    Ok(if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

/// The program fact's answer and its reasons (`--timings`).
fn print_program(program: &instrumentation::Program, took: std::time::Duration) {
    // A premise holds unless a module reaches a hook that breaks it (the owner's ruling of
    // 2026-12-10: what the host cannot read is assumed ordinary, and listed as such).
    let facts = &program.uninstrumented;
    let known = |fact: &solid_project::instrumentation::Fact| {
        if *fact == instrumentation::REFUTED_FACT {
            "refuted"
        } else {
            "holds"
        }
    };
    eprintln!(
        "uninstrumented: write {}, warn {}, read {} over {} modules ({:.1} ms)",
        known(&facts.write),
        known(&facts.warn),
        known(&facts.read),
        program.modules,
        ms(took)
    );
    for reason in &program.reasons {
        eprintln!("uninstrumented: - {reason}");
    }
    // The page's own program, where it reaches fewer hooks than the whole project (review 9 of
    // lane B, 6): the files it loads are checked under its fact.
    if let Some(page) = &program.page {
        let facts = &page.uninstrumented;
        eprintln!(
            "uninstrumented (page): write {}, warn {}, read {} for the {} files the page's program loads ({} modules)",
            known(&facts.write),
            known(&facts.warn),
            known(&facts.read),
            page.paths.len(),
            page.modules
        );
    }
}

/// The configuration file: `--config`, else `<root>/solid-check.json` (which may not exist).
fn config_path(args: &Args, root: &Path) -> PathBuf {
    match &args.config {
        Some(path) => std::path::absolute(path).unwrap_or_else(|_| path.clone()),
        None => root.join("solid-check.json"),
    }
}

/// The configuration: the file (`--config`, which must exist; else the root's
/// `solid-check.json` when there is one; else the defaults), then the `--rule` flags.
fn load_config(args: &Args, root: &Path) -> Result<Config, String> {
    let mut config = match &args.config {
        Some(path) => Config::read(path)?,
        None => {
            let default = root.join("solid-check.json");
            if default.is_file() {
                Config::read(&default)?
            } else {
                Config::default()
            }
        }
    };
    for flag in &args.rules {
        config.set_rule_flag(flag)?;
    }
    for flag in &args.render {
        config.set_render_flag(flag)?;
    }
    if let Some(flag) = &args.server_directive {
        config.set_server_directive_flag(flag)?;
    }
    // What the root's Vite config proves of Solid's compiles, where the file and the flags do
    // not say.
    config.with_vite(root);
    // Whether the server may run with DOM globals installed: the root's manifests.
    config.with_server_installs(root);
    Ok(config)
}

/// The resolver's options: the configuration's `resolve`, then the flags.
fn resolve_options(args: &Args, config: &Config) -> ResolveOptions {
    let mut options = ResolveOptions::from_config(&config.resolve);
    if args.no_resolve {
        options.enabled = false;
    }
    if let Some(platform) = args.platform {
        options.platform = platform;
    }
    if let Some(conditions) = args.conditions.clone() {
        options.conditions = Some(conditions);
    }
    if args.no_packages {
        options.packages = false;
    }
    // Non-relative imports are worked out when a cross-module rule needs them.
    options.lazy = !args.eager_packages;
    options
}

/// How the project files' imports resolved (`--timings`). An import the resolver answered with
/// a package's module counts as one whether the module was loaded or not (packages are loaded
/// on demand), so the counts do not depend on `--eager-packages`.
#[derive(Default)]
struct ImportCounts {
    project: usize,
    packages: usize,
    external: usize,
    unresolved: usize,
    libraries: usize,
}

impl ImportCounts {
    fn of(loaded: &Loaded) -> ImportCounts {
        let graph = loaded.project.graph();
        let mut counts = ImportCounts {
            libraries: loaded.packages.len(),
            ..ImportCounts::default()
        };
        // The package modules some value import names (a type-only import of one counts with
        // them, as it resolves to it once loaded).
        let imported: std::collections::HashSet<&str> = loaded
            .files()
            .flat_map(|file| graph.unloaded(file))
            .filter(|(record, _)| record.kind != ImportKind::TypeOnly)
            .map(|(_, answer)| answer)
            .collect();
        for file in loaded.files() {
            for (_, target) in graph.imports(file) {
                match target {
                    Target::File(target)
                        if graph
                            .path(target)
                            .is_some_and(|path| loaded.packages.is_library(path)) =>
                    {
                        counts.packages += 1;
                    }
                    Target::File(_) => counts.project += 1,
                    Target::External => counts.external += 1,
                    Target::Unresolved => counts.unresolved += 1,
                }
            }
            for (record, answer) in graph.unloaded(file) {
                if solid_resolve::in_node_modules(answer)
                    && (record.kind != ImportKind::TypeOnly || imported.contains(answer))
                {
                    counts.unresolved -= 1;
                    counts.packages += 1;
                }
            }
        }
        counts
    }
}

impl std::fmt::Display for ImportCounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} to project files, {} to package modules ({} loaded), {} external, {} unresolved",
            self.project, self.packages, self.libraries, self.external, self.unresolved
        )
    }
}

pub(crate) fn ms(duration: std::time::Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Whether the CLI checks a file of this name: `.jsx`, `.tsx`, `.js`, `.ts` (not `.d.ts`), and
/// `.tsrx` with the `tsrx` feature.
pub(crate) fn checked_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    !name.ends_with(".d.ts")
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                matches!(extension, "jsx" | "tsx" | "js" | "ts")
                    || (cfg!(feature = "tsrx") && extension == "tsrx")
            })
}

/// The most threads the walk reads files on. Reading many small files from many threads
/// contends in the kernel: on macOS (APFS, 14 cores) walking and reading codeimage's 1,222 files
/// took 27 ms and 0.26 s of system time on every core, against 12 ms and 0.03 s on 4 threads
/// (the corpus's 5,384: 110 ms and 1.2 s against 50 ms and 0.17 s). More threads than this
/// only add system time.
const WALK_THREADS: usize = 4;

/// The files to check under `root` and their contents, sorted by path: `.gitignore`, `.ignore`
/// and hidden files respected, `node_modules` skipped even when nothing ignores it; walked and
/// read on up to [`WALK_THREADS`] threads. With a cache, a file whose metadata is unchanged
/// since its text was last read is not read (`DiskCache::contents`). Unreadable or non-UTF-8
/// files are reported and skipped. With them, the paths of the files the type layer's answers
/// depend on ([`solid_types::is_environment_file`]: configurations, lockfiles, `.d.ts` files),
/// not read; and every file the coverage fact reads (`solid_resolve::is_json_name`: JSON, and
/// `tsconfig*`/`jsconfig*` of any extension; `solid_resolve::WalkedJson`).
fn walk(root: &Path, cache: Option<&solid_cache::DiskCache>) -> Walked {
    let found = std::sync::Mutex::new(Vec::new());
    let environment = std::sync::Mutex::new(Vec::new());
    let json = std::sync::Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism()
        .map_or(1, |threads| threads.get())
        .min(WALK_THREADS);
    ignore::WalkBuilder::new(root)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != "node_modules")
        .threads(threads)
        .build_parallel()
        .run(|| {
            Box::new(|entry| {
                if let Ok(entry) = &entry
                    && entry.file_type().is_some_and(|kind| kind.is_file())
                    && solid_resolve::is_json_name(entry.file_name())
                {
                    json.lock()
                        .expect("not poisoned")
                        .push(entry.path().to_owned());
                }
                if let Ok(entry) = &entry
                    && entry.file_type().is_some_and(|kind| kind.is_file())
                    && entry
                        .file_name()
                        .to_str()
                        .is_some_and(solid_types::is_environment_file)
                {
                    environment
                        .lock()
                        .expect("not poisoned")
                        .push(entry.path().to_owned());
                }
                if let Ok(entry) = entry
                    && entry.file_type().is_some_and(|kind| kind.is_file())
                    && checked_file(entry.path())
                {
                    let path = entry.path().to_string_lossy().into_owned();
                    let contents = match cache {
                        Some(cache) => cache.contents(&path),
                        None => std::fs::read_to_string(entry.path()).map(Contents::Text),
                    };
                    match contents {
                        Ok(contents) => found.lock().expect("not poisoned").push((path, contents)),
                        Err(error) => {
                            eprintln!("solid-check: {}: {error}", entry.path().display());
                        }
                    }
                }
                ignore::WalkState::Continue
            })
        });
    let mut files = found.into_inner().expect("not poisoned");
    files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    (
        files,
        environment.into_inner().expect("not poisoned"),
        solid_resolve::WalkedJson {
            root: root.to_owned(),
            json: json.into_inner().expect("not poisoned"),
        },
    )
}

/// What [`walk`] found: the files to check, the type layer's environment files, and the JSON
/// files the coverage fact reads.
type Walked = (
    Vec<(String, Contents)>,
    Vec<PathBuf>,
    solid_resolve::WalkedJson,
);
