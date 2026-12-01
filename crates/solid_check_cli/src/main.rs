//! `solid-check`: checks every JSX/TSX/JS/TS file of a project with the compiler's rules (D6)
//! and the cross-module rules, over the project host (`solid_project`, ARCHITECTURE.md D10).
//! See the crate README for usage.

mod report;
mod watch;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use solid_project::config::{self, Config};
use solid_project::{Project, RelativeResolver};

use crate::report::{Format, Report};

const USAGE: &str = "usage: solid-check [<dir>] [options]

Checks every .jsx/.tsx/.js/.ts file under <dir> (default: the current directory), respecting
.gitignore, with the compiler's rules and the cross-module rules.

options:
  --format human|json    output format (default: human)
  --config <file>        rule configuration (default: <dir>/solid-check.json when present)
  --rule <id>=<level>    set a rule's level: off, warn or error (repeatable; wins over --config)
  --deny-warnings        exit with 1 when there is any warning too
  --watch                keep the project loaded and recheck on every file change, printing
                         only the files whose results changed
  --timings              print load and per-edit timings to stderr
  --list-rules           list the rules and exit
  -h, --help             this text

exit code: 0 when no error (and with --deny-warnings no warning) was reported, 1 otherwise,
2 on a usage or I/O error.";

struct Args {
    root: PathBuf,
    format: Format,
    config: Option<PathBuf>,
    rules: Vec<String>,
    deny_warnings: bool,
    watch: bool,
    timings: bool,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut args = Args {
        root: PathBuf::from("."),
        format: Format::Human,
        config: None,
        rules: Vec::new(),
        deny_warnings: false,
        watch: false,
        timings: false,
    };
    let mut root = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} expects a value"));
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "--list-rules" => {
                for (id, description) in config::rule_ids() {
                    println!("{id:28} {description}");
                }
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
            "--deny-warnings" => args.deny_warnings = true,
            "--watch" => args.watch = true,
            "--timings" => args.timings = true,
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

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("solid-check: {error}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let Some(args) = parse_args()? else {
        return Ok(ExitCode::SUCCESS);
    };
    let root = std::fs::canonicalize(&args.root)
        .map_err(|error| format!("{}: {error}", args.root.display()))?;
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

    let start = Instant::now();
    let texts = walk(&root);
    let walked = start.elapsed();
    let load_start = Instant::now();
    let mut project = Project::with_checks(RelativeResolver::default(), config.checks());
    project.update_many(
        texts
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let loaded = load_start.elapsed();

    let report = Report::new(&root, args.format);
    let counts = report.print_all(&project);
    if args.timings {
        eprintln!(
            "timings: {} files, walk and read {:.1} ms, load and check {:.1} ms, total {:.1} ms",
            texts.len(),
            ms(walked),
            ms(loaded),
            ms(start.elapsed())
        );
    }
    if args.watch {
        watch::run(&root, &mut project, &report, args.timings)?;
    }
    let failed = counts.errors > 0 || (args.deny_warnings && counts.warnings > 0);
    Ok(if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

pub(crate) fn ms(duration: std::time::Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Whether the CLI checks a file of this name.
pub(crate) fn checked_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    !name.ends_with(".d.ts")
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| matches!(extension, "jsx" | "tsx" | "js" | "ts"))
}

/// The most threads the walk reads files on. Reading many small files from many threads
/// contends in the kernel: on macOS (APFS, 14 cores) walking and reading codeimage's 1,222 files
/// took 27 ms and 0.26 s of system time on every core, against 12 ms and 0.03 s on 4 threads
/// (the corpus's 5,384: 110 ms and 1.2 s against 50 ms and 0.17 s). More threads than this
/// only add system time.
const WALK_THREADS: usize = 4;

/// The files to check under `root` and their texts, sorted by path: `.gitignore`, `.ignore` and
/// hidden files respected, `node_modules` skipped even when nothing ignores it; walked and read
/// on up to [`WALK_THREADS`] threads. Unreadable or non-UTF-8 files are reported and skipped.
fn walk(root: &Path) -> Vec<(String, String)> {
    let found = std::sync::Mutex::new(Vec::new());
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
                if let Ok(entry) = entry
                    && entry.file_type().is_some_and(|kind| kind.is_file())
                    && checked_file(entry.path())
                {
                    match std::fs::read_to_string(entry.path()) {
                        Ok(text) => found
                            .lock()
                            .expect("not poisoned")
                            .push((entry.path().to_string_lossy().into_owned(), text)),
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
    files
}
