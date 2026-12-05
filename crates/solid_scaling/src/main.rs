//! `solid-scaling`: the scaling gate's command line (see the crate documentation).
//!
//! ```text
//! solid-scaling work [--filter <text>] [--jobs <k>] [--twice] [--record [--off-ci-platform]] [--report <md>]
//!     [--tsv <file>]
//!     the exact meters, counters and allocations, at n, 2n, 4n: the gate against
//!     pins/counters.tsv and pins/allocations.tsv. The counter meter's build only
//!     (coverage/cargo; see the README): the cases are sharded over <k> processes of one thread
//!     (the coverage counters are the process's). --twice measures everything again over k−1
//!     processes and fails on any count that differs.
//! solid-scaling instructions [--filter <text>] [--jobs <k>] [--record [--off-ci-platform]] [--report <md>]
//!     [--tsv <file>] [--dumps <dir>] [--unjudged]
//!     the same with the instructions callgrind counts (Linux, valgrind on the PATH; the plain
//!     release build): runs itself under valgrind, one process per case, <k> at a time, then
//!     the gate against pins/instructions.tsv.
//! solid-scaling list
//!     every case.
//! solid-scaling cover
//!     prints the per-PR instruction cover (src/cover.rs: generated from the catalog and the
//!     instruction pins, never committed); --cover limits work,
//!     instructions and list to its shapes.
//! solid-scaling corpus [--instructions] [--tsv <file>] [--against <file>] [--report <md>]
//!     the corpus gate's sample (src/corpus.rs) by the counters (the counter meter's build) or by
//!     instructions: --tsv writes the measurement, --against judges it against another (the
//!     base's; scripts/corpus-gate.sh measures both sides).
//! solid-scaling corpus-noise <measurement>... [--report <md>]
//!     the corpus measurements of consecutive commits (oldest first, each holding both meters'
//!     lines), each pair's change by workload and meter: the instruction counts' noise where the
//!     counters did not move (scripts/corpus-noise.sh measures them).
//! solid-scaling run <workload> <shape> <size>
//!     one case at one size, once (for a profiler).
//! ```
//!
//! Every run prints one summary line per meter (`counters: 3829 cases, 3759 linear, 70 pinned,
//! 0 NEW super-linear, …`). `--verbose` prints every case's counts (n / 2n / 4n | ratios).
//! `--report` writes the Markdown report (totals, the super-linear cases by cause, every
//! super-linear case), `--tsv` every case's line. `--record` writes the pins of every
//! super-linear case instead of failing: into pins/counters.tsv and pins/allocations.tsv (review
//! the diff; a new super-linear case is a bug to fix, not a pin to add), with every measured
//! case's curvature that must change into baseline/<pattern>/<construct>.tsv (past its
//! tolerance, new, or moved by more than half of it; only the files that change are written,
//! printing what moved past its tolerance and the drift it refreshed), or for the instruction meter on stdout. With `--filter`, the cases left out keep
//! their pins and baseline entries, and a new shape is written once all its workloads are
//! measured. It refuses to run off arm64 Linux, CI's platform, unless `--off-ci-platform`.
//! Exit status 1 when the gate fails.

use std::path::{Path, PathBuf};
use std::process::Command;

use solid_scaling::baseline::Baseline;
use solid_scaling::{Case, Growth, Meter, Pins, STACK, meter, report, valgrind};

const LABEL: &str = "solid-scaling";

/// Fixed bytes for every random seed this binary asks for (std's `RandomState` reads them
/// through libc's `getrandom`; this definition takes the symbol): a hash table's probe sequence
/// depends on its seed, so with random seeds the same module costs a different number of
/// instructions in each run. The binary only measures; nothing in it needs real randomness.
///
/// # Safety
///
/// `buf` holds `len` writable bytes, as libc's contract requires of the caller.
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getrandom(buf: *mut u8, len: usize, _flags: u32) -> isize {
    // SAFETY: the caller's contract.
    unsafe { std::ptr::write_bytes(buf, 0x5a, len) };
    len as isize
}

/// [`getrandom`]'s twin (`getentropy`, the other way libc's callers read random bytes).
///
/// # Safety
///
/// `buf` holds `len` writable bytes.
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getentropy(buf: *mut u8, len: usize) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { std::ptr::write_bytes(buf, 0x5a, len) };
    0
}

/// The Valgrind the instruction pins are counted with (`scripts/valgrind.sh` builds it).
const VALGRIND: &str = "valgrind-3.28.0";

/// How many times each size runs under callgrind (the fewest instructions count: the first run
/// after a run at another size can pay for the state that run left, the lazy tables and the
/// addresses it moved; the second matches a third within 1%).
const RUNS: usize = 2;

/// The main thread's stack under valgrind, where the cases run (the nesting shapes recurse).
const MAIN_STACK: usize = 256 << 20;

fn main() {
    meter::quiet();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|at| args.get(at + 1))
            .cloned()
    };
    let filter = value("--filter");
    // `--cover`: the per-PR instruction cover's shapes only (generated from the catalog and the
    // instruction pins, src/cover.rs).
    let cover: Option<Vec<String>> = args.iter().any(|arg| arg == "--cover").then(|| {
        solid_scaling::cover::generate()
            .iter()
            .map(solid_scaling::shapes::Shape::name)
            .collect()
    });
    let cases: Vec<Case> = Case::all()
        .into_iter()
        .filter(|case| {
            filter
                .as_ref()
                .is_none_or(|filter| case.name().contains(filter.as_str()))
                && cover
                    .as_ref()
                    .is_none_or(|cover| cover.contains(&case.shape.name()))
        })
        .collect();
    let jobs = value("--jobs")
        .map(|jobs| jobs.parse().expect("--jobs <count>"))
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |jobs| jobs.get()));
    match args.first().map(String::as_str) {
        Some("run") => {
            // One case at one size, once: for a profiler (`valgrind --tool=callgrind
            // solid-scaling run <workload> <shape> <size>`).
            let [_, workload, shape, size] = &args[..4] else {
                panic!("run <workload> <shape> <size>");
            };
            let workload = solid_scaling::workloads::Workload::named(workload).expect("a workload");
            let shape = solid_scaling::shapes::named(shape).expect("a shape");
            let source = shape.source(size.parse().expect("a size"));
            // The allocator the instruction meter measures with (src/bump.rs): a profile of
            // this run is the gate's count.
            solid_scaling::bump::switch_on();
            std::thread::Builder::new()
                .stack_size(STACK)
                .spawn(move || std::hint::black_box(workload.run(&source)))
                .unwrap()
                .join()
                .unwrap();
        }
        Some("cover") => print!("{}", solid_scaling::cover::file()),
        Some("list") => {
            for case in &cases {
                println!("{}", case.name());
            }
        }
        Some("work") => {
            if !meter::BUILT {
                eprintln!(
                    "solid-scaling work needs the counter meter's build: crates/solid_scaling/coverage/cargo run -p solid_scaling --release -- work (see crates/solid_scaling/README.md)"
                );
                std::process::exit(2);
            }
            let measured = work(&cases, filter.as_deref(), cover.is_some(), jobs);
            if args.iter().any(|arg| arg == "--twice") {
                // Determinism, on this machine: the same cases again, sharded differently.
                let other = if jobs > 1 { jobs - 1 } else { 2 };
                let again = work(&cases, filter.as_deref(), cover.is_some(), other);
                let differ: Vec<String> = measured
                    .iter()
                    .flatten()
                    .zip(again.iter().flatten())
                    .filter(|((_, a), (_, b))| a.counts != b.counts)
                    .map(|((case, a), (_, b))| format!("{}: {a} then {b}", case.name()))
                    .collect();
                if !differ.is_empty() {
                    eprintln!(
                        "NOT DETERMINISTIC: {} counts differ between {jobs} and {other} processes:\n{}",
                        differ.len(),
                        differ.join("\n")
                    );
                    std::process::exit(1);
                }
                eprintln!(
                    "deterministic: every count of {} cases identical in two runs ({jobs} and {other} processes)",
                    cases.len()
                );
            }
            let [counters, allocations, output] = measured;
            gate(
                &[
                    (Meter::Counters, counters),
                    (Meter::Allocations, allocations),
                    (Meter::Output, output),
                ],
                &args,
            );
        }
        Some("work-shard") => {
            // One process of `work`: the cases `shard`, `shard + shards`, … on one thread (the
            // coverage counters are the process's), each as its index and its nine counts.
            let shard: usize = value("--shard")
                .and_then(|at| at.parse().ok())
                .expect("--shard <i>");
            let shards: usize = value("--shards")
                .and_then(|at| at.parse().ok())
                .expect("--shards <k>");
            let lines = std::thread::Builder::new()
                .stack_size(STACK)
                .spawn(move || {
                    let mut lines = String::new();
                    for (at, case) in cases.iter().enumerate().skip(shard).step_by(shards) {
                        lines += &format!("{at}");
                        for count in case.count_exact().as_flattened() {
                            lines += &format!("\t{count}");
                        }
                        lines.push('\n');
                    }
                    lines
                })
                .expect("the shard's thread")
                .join()
                .expect("the shard");
            print!("{lines}");
        }
        Some("instructions") => {
            // A directory of this run's own, inside `--dumps` (removed at the end): nothing that
            // was there before is touched.
            let dumps = value("--dumps")
                .map_or_else(std::env::temp_dir, PathBuf::from)
                .join(format!("solid-scaling-{}", std::process::id()));
            let measured = instructions(&cases, jobs, &dumps);
            gate(&[(Meter::Instructions, measured)], &args);
        }
        Some("instructions-run") => {
            assert!(
                valgrind::running(),
                "instructions-run runs under valgrind's callgrind"
            );
            let at: usize = value("--case")
                .and_then(|at| at.parse().ok())
                .expect("--case <index>");
            // The index in the whole catalog: `cases` is unfiltered here (the parent passes no
            // filter).
            let case = cases[at];
            // From here every allocation is a pointer bump and every free a no-op
            // (src/bump.rs): glibc malloc's work depends on the heap state the work before it
            // left (#101), and it is not ours to judge.
            solid_scaling::bump::switch_on();
            // On the main thread (valgrind's `--main-stacksize` gives it the room): callgrind
            // counts every thread, and a second one (the main thread waiting in `join`, a spawned
            // thread's start) would add instructions that depend on the host's scheduling.
            // Once before measuring: what runs once per process (lazy tables, the allocator's
            // first pages) is no cost of the module.
            std::hint::black_box(case.workload.run(&case.shape.source(case.sizes()[0])));
            for (size_index, size) in case.sizes().into_iter().enumerate() {
                let source = case.shape.source(size);
                for run in 0..RUNS {
                    valgrind::zero();
                    std::hint::black_box(case.workload.run(&source));
                    valgrind::dump(&format!("{LABEL}:{size_index}:{run}"));
                }
            }
        }
        Some("corpus") => corpus_gate(&args, jobs),
        Some("corpus-noise") => corpus_noise(&args),
        Some("corpus-pick") => print!(
            "{}",
            solid_scaling::corpus::pick(&solid_scaling::corpus::cache())
        ),
        Some("corpus-run") => {
            assert!(
                valgrind::running(),
                "corpus-run runs under valgrind's callgrind"
            );
            let workload = value("--workload")
                .and_then(|name| solid_scaling::workloads::Workload::named(&name))
                .expect("--workload <name>");
            let files = solid_scaling::corpus::load(&solid_scaling::corpus::cache())
                .unwrap_or_else(|problem| panic!("{problem}"));
            // The bump allocator, as `instructions-run` (src/bump.rs).
            solid_scaling::bump::switch_on();
            // On the main thread, as `instructions-run`; every file once before measuring.
            for file in &files {
                std::hint::black_box(workload.run(&file.code));
            }
            for (at, file) in files.iter().enumerate() {
                for run in 0..RUNS {
                    valgrind::zero();
                    std::hint::black_box(workload.run(&file.code));
                    valgrind::dump(&format!("{LABEL}:corpus:{at}:{run}"));
                }
            }
        }
        _ => {
            eprintln!(
                "usage: solid-scaling work|instructions|corpus|corpus-pick|list|run [--filter <text>] [--jobs <k>] [--record] [--report <md>] [--tsv <file>]"
            );
            std::process::exit(2);
        }
    }
}

/// CI's counts are arm64 Linux's (`ubuntu-24.04-arm`): pins and baselines recorded anywhere
/// else hold another platform's constants (and, for instructions, its thresholds). Exits 2
/// unless on arm64 Linux or `--off-ci-platform`.
fn refuse_off_ci_platform(args: &[String]) {
    if !(cfg!(target_os = "linux") && cfg!(target_arch = "aarch64"))
        && !args.iter().any(|arg| arg == "--off-ci-platform")
    {
        eprintln!(
            "--record writes CI's numbers, which are arm64 Linux's: record in the arm64 container or on the runner (crates/solid_scaling/README.md, \"Pins\"; `gh workflow run scaling-report.yml -f record=true`), or pass --off-ci-platform to write this platform's anyway"
        );
        std::process::exit(2);
    }
}

/// The pins and baselines are one Valgrind's counts: another version counts other instructions.
fn require_valgrind(what: &str) {
    let version = Command::new("valgrind")
        .arg("--version")
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default();
    if version != VALGRIND {
        eprintln!(
            "solid-scaling {what} needs {VALGRIND} on the PATH (found {:?}): crates/solid_scaling/scripts/valgrind.sh <prefix> builds it (see crates/solid_scaling/README.md)",
            version
        );
        std::process::exit(2);
    }
}

/// The callgrind command every measuring child runs under, its dumps in `directory`.
fn callgrind(directory: &Path) -> Command {
    let mut command = Command::new("valgrind");
    command
        .arg("--tool=callgrind")
        .arg(format!(
            "--callgrind-out-file={}/out.%p",
            directory.display()
        ))
        .arg("--dump-instr=no")
        .arg("--dump-line=no")
        .arg("--compress-strings=no")
        .arg("--quiet")
        .arg(format!("--main-stacksize={MAIN_STACK}"))
        .arg(std::env::current_exe().expect("this binary"));
    command
}

/// Each dump's label (after `solid-scaling:`) and total in `directory`.
fn dumps(directory: &Path, printed: &str) -> Vec<(String, u64)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(directory).expect("the dumps") {
        let text = std::fs::read_to_string(entry.expect("a dump").path()).expect("a dump's text");
        let label = text.lines().find_map(|line| {
            line.strip_prefix("desc: Trigger: Client Request: ")
                .and_then(|label| label.strip_prefix(&format!("{LABEL}:")))
        });
        let Some(label) = label else { continue };
        // `totals:` is the dump's cost since the zero request; `summary:`, since the last dump.
        let total = text
            .lines()
            .find_map(|line| line.strip_prefix("totals: "))
            .and_then(|total| total.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or_else(|| panic!("a dump without a total: {label}\n{printed}"));
        found.push((label.to_owned(), total));
    }
    found
}

/// The corpus gate (`src/corpus.rs`): the sample's counts by the counters (the counter meter's
/// build) or by instructions (`--instructions`); `--tsv <file>` writes them, `--against <file>`
/// judges them against that measurement (the base commit's: `scripts/corpus-gate.sh`). Exits 1
/// when the gate fails, 2 when the sample is not available.
fn corpus_gate(args: &[String], jobs: usize) {
    use solid_scaling::corpus;
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let value = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|at| args.get(at + 1))
    };
    let instructions = flag("--instructions");
    let meter = if instructions {
        Meter::Instructions
    } else {
        Meter::Counters
    };
    if flag("--record") {
        eprintln!(
            "the corpus gate has no committed baseline: it compares against the base commit's measurement (crates/solid_scaling/scripts/corpus-gate.sh)"
        );
        std::process::exit(2);
    }
    let files = corpus::load(&corpus::cache()).unwrap_or_else(|problem| {
        eprintln!("{problem}");
        std::process::exit(2);
    });
    let measured = if instructions {
        require_valgrind("corpus --instructions");
        corpus_instructions(files.len(), jobs)
    } else {
        if !meter::BUILT {
            eprintln!(
                "solid-scaling corpus needs the counter meter's build: crates/solid_scaling/coverage/cargo run -p solid_scaling --release -- corpus (or --instructions, under valgrind)"
            );
            std::process::exit(2);
        }
        corpus::count_exact(&files)
    };
    if let Some(path) = value("--tsv") {
        std::fs::write(path, corpus::write_counts(&measured)).expect("the measurement");
    }
    let Some(against) = value("--against") else {
        let total: u64 = measured.values().sum();
        eprintln!(
            "corpus ({}): {} file-workload pairs, total {total} (not judged: --against <the base's --tsv>)",
            meter.name(),
            measured.len()
        );
        return;
    };
    let base = corpus::parse_counts(
        &std::fs::read_to_string(against)
            .unwrap_or_else(|error| panic!("--against {against}: {error}")),
    );
    let judgement = corpus::judge(&base, meter, &measured);
    eprintln!("{}", judgement.summary);
    if let Some(path) = value("--report") {
        std::fs::write(path, &judgement.report).expect("the report");
    }
    if judgement.failed {
        eprint!("{}", judgement.report);
        eprintln!(
            "the corpus gate fails: this change makes the sample costlier than its base past a limit ({}; the total's is +{}%, each workload's +{}%; the largest moves by file above)",
            judgement.rose.join(", "),
            corpus::RISE_PERCENT,
            corpus::WORKLOAD_RISE_PERCENT
        );
        std::process::exit(1);
    }
}

/// The noise report of consecutive measurements (`corpus::noise`): every argument that is not
/// `--report <md>` is a measurement, oldest first, labelled by its file's stem.
fn corpus_noise(args: &[String]) {
    let mut series = Vec::new();
    let mut report = None;
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        if arg == "--report" {
            report = rest.next();
            continue;
        }
        let path = Path::new(arg);
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let label = path
            .file_stem()
            .map_or_else(|| arg.clone(), |stem| stem.to_string_lossy().into_owned());
        series.push((label, solid_scaling::corpus::parse_counts(&text)));
    }
    if series.len() < 2 {
        eprintln!("solid-scaling corpus-noise <measurement> <measurement>... [--report <md>]");
        std::process::exit(2);
    }
    let text = solid_scaling::corpus::noise(&series);
    print!("{text}");
    if let Some(path) = report {
        std::fs::write(path, &text).expect("the report");
    }
}

/// The sample's instruction counts: one callgrind process per workload (`corpus-run`), `jobs`
/// at a time, each file's count the fewer of [`RUNS`].
fn corpus_instructions(files: usize, jobs: usize) -> solid_scaling::corpus::Counts {
    let root = std::env::temp_dir().join(format!("solid-scaling-corpus-{}", std::process::id()));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workloads = solid_scaling::workloads::Workload::ALL;
    let labels: Vec<String> = solid_scaling::corpus::sample()
        .iter()
        .map(|file| file.label())
        .collect();
    let measured: Vec<(String, String, u64)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..jobs.clamp(1, workloads.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(workload) = workloads.get(at) else {
                            break;
                        };
                        let directory = root.join(workload.name());
                        std::fs::create_dir_all(&directory).expect("a workload's dumps");
                        let output = callgrind(&directory)
                            .arg("corpus-run")
                            .arg("--workload")
                            .arg(workload.name())
                            .stderr(std::process::Stdio::piped())
                            .stdout(std::process::Stdio::piped())
                            .output()
                            .expect("valgrind runs (is it on the PATH?)");
                        let printed = format!(
                            "{}{}",
                            String::from_utf8_lossy(&output.stdout),
                            String::from_utf8_lossy(&output.stderr)
                        );
                        assert!(
                            output.status.success(),
                            "callgrind on the corpus ({}) failed: {}\n{printed}",
                            workload.name(),
                            output.status
                        );
                        let mut counts: Vec<Option<u64>> = vec![None; files];
                        for (label, total) in dumps(&directory, &printed) {
                            let Some(file) = label
                                .strip_prefix("corpus:")
                                .and_then(|rest| rest.split(':').next()?.parse::<usize>().ok())
                            else {
                                continue;
                            };
                            counts[file] =
                                Some(counts[file].map_or(total, |count| count.min(total)));
                        }
                        let _ = std::fs::remove_dir_all(&directory);
                        eprintln!("corpus under callgrind: {} done", workload.name());
                        for (file, count) in counts.into_iter().enumerate() {
                            let count = count.unwrap_or_else(|| {
                                panic!(
                                    "no dump for corpus file {file} ({})\n{printed}",
                                    workload.name()
                                )
                            });
                            done.push((workload.name().to_owned(), labels[file].clone(), count));
                        }
                    }
                    done
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a corpus measure"))
            .collect()
    });
    let _ = std::fs::remove_dir_all(&root);
    measured
        .into_iter()
        .map(|(workload, file, count)| {
            (
                (Meter::Instructions.name().to_owned(), workload, file),
                count,
            )
        })
        .collect()
}

/// Runs each case under callgrind in a process of its own, `jobs` at a time, dumps in `dumps`;
/// the counts by case.
fn instructions(cases: &[Case], jobs: usize, dumps: &Path) -> Vec<(Case, Growth)> {
    require_valgrind("instructions");
    std::fs::create_dir_all(dumps).expect("the dumps' directory");
    let me = std::env::current_exe().expect("this binary");
    // Each case's index in the whole catalog (what `instructions-run --case` takes).
    let all: Vec<String> = Case::all().iter().map(Case::name).collect();
    let global: Vec<usize> = cases
        .iter()
        .map(|case| {
            let name = case.name();
            all.iter()
                .position(|other| *other == name)
                .expect("a case of the catalog")
        })
        .collect();
    // One process per case, `jobs` at a time: a case's count depends on the state the work
    // before it left (under glibc's malloc, up to about 10% after other cases; on the bump
    // allocator, src/bump.rs, the lazy tables and the addresses), so each starts from a fresh
    // process, the same on every machine and at any `--jobs`.
    let measure = |at: usize| -> [u64; 3] {
        let directory = dumps.join(at.to_string());
        std::fs::create_dir_all(&directory).expect("a case's dumps");
        let mut command = Command::new("valgrind");
        command
            .arg("--tool=callgrind")
            .arg(format!(
                "--callgrind-out-file={}/out.%p",
                directory.display()
            ))
            .arg("--dump-instr=no")
            .arg("--dump-line=no")
            .arg("--compress-strings=no")
            .arg("--quiet")
            .arg(format!("--main-stacksize={MAIN_STACK}"))
            .arg(&me)
            .arg("instructions-run")
            .arg("--case")
            .arg(global[at].to_string());
        // The case by its index in the whole catalog, and no filter: the child runs the same
        // whatever selected it (`--filter`, `--cover`), so its count is the full run's (a
        // child's allocations before the measure shift the count by up to about 10%).
        // Valgrind's own notes (3.22 prints "Using source line as position." for every process)
        // stay out of the log unless the case fails.
        let output = command
            .stderr(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .output()
            .expect("valgrind runs (is it on the PATH?)");
        let status = output.status;
        // What valgrind and the case printed: shown with any failure of the case's measure (a
        // nonzero exit, a dump missing or unreadable).
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            status.success(),
            "callgrind on {} failed: {status}\n{printed}",
            cases[at].name()
        );
        let mut counts: [Option<u64>; 3] = [None; 3];
        for entry in std::fs::read_dir(&directory).expect("the case's dumps") {
            let text =
                std::fs::read_to_string(entry.expect("a dump").path()).expect("a dump's text");
            let label = text.lines().find_map(|line| {
                line.strip_prefix("desc: Trigger: Client Request: ")
                    .and_then(|label| label.strip_prefix(&format!("{LABEL}:")))
            });
            let Some(label) = label else { continue };
            let size: usize = label
                .split(':')
                .next()
                .and_then(|size| size.parse().ok())
                .unwrap_or_else(|| {
                    panic!("a dump without a size: {}\n{printed}", cases[at].name())
                });
            // `totals:` is the dump's cost since the zero request; `summary:`, since the last
            // dump.
            let total = text
                .lines()
                .find_map(|line| line.strip_prefix("totals: "))
                .and_then(|total| total.split_whitespace().next()?.parse::<u64>().ok())
                .unwrap_or_else(|| {
                    panic!("a dump without a total: {}\n{printed}", cases[at].name())
                });
            if std::env::var_os("SOLID_SCALING_DUMPS").is_some() {
                eprintln!("{} {label} {total}", cases[at].name());
            }
            // The fewer of the runs: a run pays for the state the run before left.
            counts[size] = Some(counts[size].map_or(total, |count| count.min(total)));
        }
        let _ = std::fs::remove_dir_all(&directory);
        counts.map(|count| {
            count.unwrap_or_else(|| panic!("no dump for {}\n{printed}", cases[at].name()))
        })
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let progress = Progress::new(cases.len());
    let measured: Vec<(usize, [u64; 3])> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..jobs.max(1))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if at >= cases.len() {
                            break;
                        }
                        let counts = measure(at);
                        progress.done(
                            &cases[at],
                            &Growth {
                                counts,
                                meter: Meter::Instructions,
                                n: 0,
                            },
                        );
                        done.push((at, counts));
                    }
                    done
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a measure"))
            .collect()
    });
    let mut counts = vec![[0; 3]; cases.len()];
    for (at, measured) in measured {
        counts[at] = measured;
    }
    cases
        .iter()
        .zip(counts)
        .map(|(case, counts)| {
            (
                *case,
                Growth {
                    counts,
                    meter: Meter::Instructions,
                    n: 0,
                },
            )
        })
        .collect()
}

/// The exact meters over `cases`, sharded over `jobs` processes of one thread
/// (`work-shard`): `[counters, allocations, output]`, in the order of `cases`.
fn work(
    cases: &[Case],
    filter: Option<&str>,
    cover: bool,
    jobs: usize,
) -> [Vec<(Case, Growth)>; 3] {
    let me = std::env::current_exe().expect("this binary");
    let shards = jobs.clamp(1, cases.len().max(1));
    let children: Vec<std::process::Child> = (0..shards)
        .map(|shard| {
            let mut command = Command::new(&me);
            command
                .arg("work-shard")
                .arg("--shard")
                .arg(shard.to_string())
                .arg("--shards")
                .arg(shards.to_string())
                .stdout(std::process::Stdio::piped());
            // The shard selects the same cases as this process: it reports them by index.
            if let Some(filter) = filter {
                command.arg("--filter").arg(filter);
            }
            if cover {
                command.arg("--cover");
            }
            command.spawn().expect("a shard")
        })
        .collect();
    let mut counts = vec![None; cases.len()];
    for child in children {
        let output = child.wait_with_output().expect("a shard");
        assert!(output.status.success(), "a shard failed: {}", output.status);
        for line in String::from_utf8(output.stdout)
            .expect("a shard's lines")
            .lines()
        {
            let fields: Vec<u64> = line
                .split('\t')
                .map(|field| field.parse().expect("a count"))
                .collect();
            let [at, c0, c1, c2, a0, a1, a2, o0, o1, o2] = fields[..] else {
                panic!("a shard's line: {line}");
            };
            counts[at as usize] = Some([[c0, c1, c2], [a0, a1, a2], [o0, o1, o2]]);
        }
    }
    let counts: Vec<[[u64; 3]; 3]> = counts
        .into_iter()
        .enumerate()
        .map(|(at, counts)| counts.unwrap_or_else(|| panic!("no counts for {}", cases[at].name())))
        .collect();
    let meters = [Meter::Counters, Meter::Allocations, Meter::Output];
    [0, 1, 2].map(|at| {
        cases
            .iter()
            .zip(&counts)
            .map(|(case, counts)| {
                (
                    *case,
                    Growth {
                        counts: counts[at],
                        meter: meters[at],
                        n: case.sizes()[0] as u64,
                    },
                )
            })
            .collect()
    })
}

/// The gate over each meter's measures: a summary line each; `--verbose`, `--report`, `--tsv`,
/// `--record` (see the module documentation). Exits 1 when a meter fails.
fn gate(meters: &[(Meter, Vec<(Case, Growth)>)], args: &[String]) {
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let value = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|at| args.get(at + 1))
            .cloned()
    };
    let record = flag("--record");
    if record {
        refuse_off_ci_platform(args);
    }
    let mut report_text = String::new();
    let mut tsv_text = format!("{}\n", report::TSV_HEADER);
    let mut failed = false;
    let baseline = Baseline::committed();
    // The baselined meters' measures, for `--record`'s baseline (counters, allocations).
    let mut exact: Vec<&[(Case, Growth)]> = Vec::new();
    for (meter, measured) in meters {
        let meter = *meter;
        let pins = Pins::of(meter);
        let judgement = pins.judge(measured);
        // The work meters: every case's curvature against its baseline as well.
        let (checks, baseline_failures) = if meter.baselined() {
            exact.push(measured);
            baseline.judge(meter, measured)
        } else {
            (Vec::new(), Vec::new())
        };
        if !meter.exact() {
            let unjudged: Vec<&(Case, Growth)> = measured
                .iter()
                .filter(|(_, growth)| !growth.judged())
                .collect();
            eprintln!(
                "{}: {} cases grow by under {}% of their count (their marginal ratio is not judged, the two doubling ratios are; --unjudged lists them)",
                meter.name(),
                unjudged.len(),
                solid_scaling::NEGLIGIBLE * 100.0
            );
            if flag("--unjudged") {
                for (case, growth) in unjudged {
                    eprintln!("unjudged {}\t{growth}", case.name());
                }
            }
        }
        if flag("--verbose") {
            for ((case, growth), verdict) in measured.iter().zip(&judgement.verdicts) {
                println!(
                    "{}\t{}\t{growth}\t{}",
                    meter.name(),
                    case.name(),
                    verdict.label()
                );
            }
        }
        report_text += &report::markdown(&pins, measured, &judgement);
        tsv_text += &report::tsv(&pins, measured, &judgement);
        if meter.baselined() {
            eprintln!(
                "{}; {}",
                judgement.summary(meter),
                Baseline::summary(&checks)
            );
        } else {
            eprintln!("{}", judgement.summary(meter));
        }
        if record {
            let lines = pins.record(measured);
            if meter.exact() {
                // The file's comments kept, its pins replaced.
                let mut text: String = meter
                    .pins_text()
                    .lines()
                    .take_while(|line| line.starts_with('#'))
                    .map(|line| format!("{line}\n"))
                    .collect();
                for line in &lines {
                    text += line;
                    text.push('\n');
                }
                std::fs::write(meter.pins_path(), text).expect("the pins file");
                eprintln!(
                    "{}: {} pins written to {}",
                    meter.name(),
                    lines.len(),
                    meter.pins_path().display()
                );
            } else {
                for line in &lines {
                    println!("{line}");
                }
            }
            continue;
        }
        for failure in judgement.failures.iter().chain(&baseline_failures) {
            eprintln!("FAIL {failure}");
        }
        failed |= !judgement.failures.is_empty() || !baseline_failures.is_empty();
    }
    if record && let [counters, allocations] = exact[..] {
        let (files, summary) = baseline.record([counters, allocations]);
        let (written, removed) = Baseline::write(&Baseline::dir(), &files);
        eprintln!("{summary}");
        eprintln!(
            "{}: {} of {} files written{}{}",
            Baseline::dir().display(),
            written.len(),
            files.len(),
            if written.is_empty() {
                String::new()
            } else {
                format!(" ({})", written.join(", "))
            },
            if removed.is_empty() {
                String::new()
            } else {
                format!("; removed {}", removed.join(", "))
            }
        );
    }
    if let Some(path) = value("--report") {
        std::fs::write(path, &report_text).expect("the report");
    }
    if let Some(path) = value("--tsv") {
        std::fs::write(path, &tsv_text).expect("the TSV");
    }
    if failed {
        eprintln!(
            "the scaling gate fails (--report writes the report; a case that changed for a good reason: --record, then review the pins' and baseline/'s diff)"
        );
        std::process::exit(1);
    }
}

/// One line per measured case on stderr (`[done/total] case  W(n) / W(2n) / W(4n) | ratios
/// verdict`, the verdict the gate gives: [`Pins::verdict`]), and every 5% the elapsed time and
/// an estimate of what is left: the instruction gate runs for minutes.
struct Progress {
    total: usize,
    pins: Pins,
    done: std::sync::atomic::AtomicUsize,
    start: std::time::Instant,
}

impl Progress {
    fn new(total: usize) -> Progress {
        eprintln!("measuring {total} cases under callgrind, one process each");
        Progress {
            total,
            pins: Pins::of(Meter::Instructions),
            done: std::sync::atomic::AtomicUsize::new(0),
            start: std::time::Instant::now(),
        }
    }

    fn done(&self, case: &Case, growth: &Growth) {
        let done = self.done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let verdict = self.pins.verdict(case, growth).label();
        eprintln!(
            "[{done:>width$}/{}] {:<58} {growth}  {verdict}",
            self.total,
            case.name(),
            width = self.total.to_string().len()
        );
        let step = (self.total / 20).max(1);
        if done.is_multiple_of(step) || done == self.total {
            let elapsed = self.start.elapsed().as_secs_f64();
            let left = elapsed / done as f64 * (self.total - done) as f64;
            eprintln!(
                "-- {}% ({done}/{}): {:.0} s elapsed, about {:.0} s left",
                done * 100 / self.total,
                self.total,
                elapsed,
                left
            );
        }
    }
}
