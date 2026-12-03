//! `solid-scaling`: the scaling gate's command line (see the crate documentation).
//!
//! ```text
//! solid-scaling work [--filter <text>] [--record]
//!     every case's work units (solid_kernel's counter) at n, 2n, 4n; the gate against
//!     pins/work.tsv. Any platform.
//! solid-scaling instructions [--filter <text>] [--record] [--jobs <k>] [--dumps <dir>]
//!     the same with the instructions callgrind counts (Linux, valgrind on the PATH): runs
//!     itself under valgrind, one process per case, <k> at a time, then the gate against
//!     pins/instructions.tsv.
//! solid-scaling list
//!     every case.
//! solid-scaling run <workload> <shape> <size>
//!     one case at one size, once (for a profiler).
//! ```
//!
//! `--verbose` prints every case's counts (n / 2n / 4n | ratios). `--record` prints, instead of failing, the pin lines of every super-linear case (to review
//! and paste into the pins file). Exit status 1 when the gate fails.

use std::path::{Path, PathBuf};
use std::process::Command;

use solid_scaling::{Case, Growth, Meter, Pins, STACK, measure_all, valgrind};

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

/// How many times each size runs under callgrind (the fewest instructions count: the first run
/// after another pays for the allocator's state the run before left, about 0.5M instructions;
/// the second matches a third within 1%).
const RUNS: usize = 2;

/// The main thread's stack under valgrind, where the cases run (the nesting shapes recurse).
const MAIN_STACK: usize = 256 << 20;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let value = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|at| args.get(at + 1))
            .cloned()
    };
    let filter = value("--filter");
    let cases: Vec<Case> = Case::all()
        .into_iter()
        .filter(|case| {
            filter
                .as_ref()
                .is_none_or(|filter| case.name().contains(filter.as_str()))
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
            std::thread::Builder::new()
                .stack_size(STACK)
                .spawn(move || std::hint::black_box(workload.run(&source)))
                .unwrap()
                .join()
                .unwrap();
        }
        Some("list") => {
            for case in &cases {
                println!("{}", case.name());
            }
        }
        Some("work") => {
            let measured: Vec<(Case, Growth)> = measure_all(&cases, jobs, STACK, |case| {
                (
                    *case,
                    Growth {
                        counts: case.count_work(),
                    },
                )
            });
            gate(Meter::Work, &measured, flag("--record"));
        }
        Some("instructions") => {
            let dumps = value("--dumps").map_or_else(
                || std::env::temp_dir().join(format!("solid-scaling-{}", std::process::id())),
                PathBuf::from,
            );
            let measured = instructions(&cases, filter.as_deref(), jobs, &dumps);
            gate(Meter::Instructions, &measured, flag("--record"));
        }
        Some("instructions-run") => {
            assert!(
                valgrind::running(),
                "instructions-run runs under valgrind's callgrind"
            );
            let at: usize = value("--case")
                .and_then(|at| at.parse().ok())
                .expect("--case <index>");
            let case = cases[at];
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
        _ => {
            eprintln!("usage: solid-scaling work|instructions|list [--filter <text>] [--record]");
            std::process::exit(2);
        }
    }
}

/// Runs each case under callgrind in a process of its own, `jobs` at a time, dumps in `dumps`;
/// the counts by case.
fn instructions(
    cases: &[Case],
    filter: Option<&str>,
    jobs: usize,
    dumps: &Path,
) -> Vec<(Case, Growth)> {
    let _ = std::fs::remove_dir_all(dumps);
    std::fs::create_dir_all(dumps).expect("the dumps' directory");
    let me = std::env::current_exe().expect("this binary");
    // One process per case, `jobs` at a time: a case's count depends on the allocator's state
    // the work before it left (up to about 10% after other cases), so each starts from a fresh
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
            .arg(at.to_string());
        if let Some(filter) = filter {
            command.arg("--filter").arg(filter);
        }
        // Valgrind's own notes (3.22 prints "Using source line as position." for every process)
        // stay out of the log unless the case fails.
        let output = command
            .stderr(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .output()
            .expect("valgrind runs (is it on the PATH?)");
        let status = output.status;
        assert!(
            status.success(),
            "callgrind on {} failed: {status}\n{}{}",
            cases[at].name(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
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
                .expect("a size");
            // `totals:` is the dump's cost since the zero request; `summary:`, since the last
            // dump.
            let total = text
                .lines()
                .find_map(|line| line.strip_prefix("totals: "))
                .and_then(|total| total.split_whitespace().next()?.parse::<u64>().ok())
                .expect("a dump's total");
            if std::env::var_os("SOLID_SCALING_DUMPS").is_some() {
                eprintln!("{} {label} {total}", cases[at].name());
            }
            // The fewer of the runs: a run pays for the allocator's state the run before left.
            counts[size] = Some(counts[size].map_or(total, |count| count.min(total)));
        }
        let _ = std::fs::remove_dir_all(&directory);
        counts.map(|count| count.unwrap_or_else(|| panic!("no dump for {}", cases[at].name())))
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
                        progress.done(&cases[at], &Growth { counts });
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
        .map(|(case, counts)| (*case, Growth { counts }))
        .collect()
}

fn gate(meter: Meter, measured: &[(Case, Growth)], record: bool) {
    let (failures, pins) = Pins::of(meter).judge(meter, measured);
    let linear = measured
        .iter()
        .filter(|(_, growth)| growth.linear())
        .count();
    let unjudged: Vec<&(Case, Growth)> = measured
        .iter()
        .filter(|(_, growth)| !growth.judged())
        .collect();
    eprintln!(
        "{} cases grow by under {}% of their work (only W(2n)/W(n) and W(4n)/W(2n) judged; --unjudged lists them)",
        unjudged.len(),
        solid_scaling::NEGLIGIBLE * 100.0
    );
    if std::env::args().any(|arg| arg == "--unjudged") {
        for (case, growth) in unjudged {
            eprintln!("unjudged {}\t{growth}", case.name());
        }
    }
    eprintln!(
        "{} cases ({}): {linear} linear, {} super-linear (MAX_RATIO {})",
        measured.len(),
        meter.name(),
        measured.len() - linear,
        solid_scaling::MAX_RATIO
    );
    if std::env::args().any(|arg| arg == "--verbose") {
        for (case, growth) in measured {
            println!("{}\t{growth}", case.name());
        }
    }
    if record {
        for pin in pins {
            println!("{pin}");
        }
        return;
    }
    for failure in &failures {
        eprintln!("FAIL {failure}");
    }
    if !failures.is_empty() {
        // What `--record` prints: the pins today's measures describe (review each before it goes
        // into pins/<meter>.tsv; a new super-linear case is a bug to fix, not a pin to add).
        eprintln!("pin lines (pins/{}.tsv):", meter.name());
        for pin in pins {
            eprintln!("{pin}");
        }
        std::process::exit(1);
    }
}

/// One line per measured case on stderr (`[done/total] case  W(n) / W(2n) / W(4n) | ratios
/// verdict`), and every 5% the elapsed time and an estimate of what is left: the instruction
/// gate runs for minutes.
struct Progress {
    total: usize,
    /// The pinned cases (`workload shape`): their verdict reads "pinned", not a failure.
    pinned: std::collections::BTreeSet<String>,
    done: std::sync::atomic::AtomicUsize,
    start: std::time::Instant,
}

impl Progress {
    fn new(total: usize) -> Progress {
        eprintln!("measuring {total} cases under callgrind, one process each");
        Progress {
            total,
            pinned: Pins::of(Meter::Instructions)
                .0
                .iter()
                .map(|pin| format!("{} {}", pin.workload, pin.shape))
                .collect(),
            done: std::sync::atomic::AtomicUsize::new(0),
            start: std::time::Instant::now(),
        }
    }

    fn done(&self, case: &Case, growth: &Growth) {
        let done = self.done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let pinned = self.pinned.contains(&case.name());
        let verdict = match (growth.linear(), pinned) {
            (true, false) => "linear",
            (true, true) => "linear (pinned: the gate asks to drop the pin)",
            (false, true) => "super-linear (pinned)",
            (false, false) => "SUPER-LINEAR (not pinned: fails the gate)",
        };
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
