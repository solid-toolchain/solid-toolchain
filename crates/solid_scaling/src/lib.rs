//! The scaling gate (FACTS2 Z): every shape of the catalog ([`shapes`]) under every workload
//! ([`workloads`]) at n, 2n and 4n, its work measured exactly, never timed:
//!
//! - **work units** ([`Meter::Work`]): `solid_kernel::work`'s counter (one unit per node every
//!   `oxc_ast_visit` walk of the compiler and the checker enters, and what the instrumented scans
//!   look at), exact on every platform, in `cargo test` (`tests/gate.rs`) and on macOS;
//! - **instructions** ([`Meter::Instructions`]): the instructions the process executes, counted
//!   by Valgrind's callgrind (Linux; the manual and weekly workflow `scaling-instructions.yml`,
//!   on arm64), which sees every loop, ours and oxc's, counted or not.
//!
//! A case is linear when its work at 2n is at most [`MAX_RATIO`] times its work at n, the same
//! from 2n to 4n, and the growth from 2n to 4n is at most [`MAX_RATIO`] times the growth from n to
//! 2n (which a constant cost does not hide: linear 2, quadratic 4). A case that is not is a
//! failure unless it is pinned ([`Pins`]): a known quadratic of main, by exact shape and workload,
//! with its measured ratio, which it may not exceed; a pinned case that became linear must drop
//! its pin. So a known cost cannot spread to another shape, nor grow, and a fix shows.

pub mod shapes;
pub mod valgrind;
pub mod workloads;

use shapes::Shape;
use workloads::Workload;

/// The largest ratio a linear case shows (see the crate documentation): linear is 2, quadratic
/// 4; the margin takes in a hash table's growth step or a sort's `log n`.
pub const MAX_RATIO: f64 = 2.2;

/// A growth from 2n to 4n smaller than this fraction of the work at 4n is not judged by its
/// shape: the size-dependent work is then small beside the module's constant cost (the prelude,
/// a project's setup), and the instruction counts vary by about 1% from run to run (the
/// allocator's state, randomly seeded hash tables), which the ratio of two small growths would
/// amplify. Such a case is reported as unjudged; the sizes are chosen so that few are.
pub const NEGLIGIBLE: f64 = 0.10;

/// What a measure counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meter {
    Work,
    Instructions,
}

impl Meter {
    pub fn name(self) -> &'static str {
        match self {
            Meter::Work => "work",
            Meter::Instructions => "instructions",
        }
    }
}

/// One case: a shape under a workload.
#[derive(Clone, Copy)]
pub struct Case {
    pub shape: Shape,
    pub workload: Workload,
}

impl Case {
    /// Every case: each shape under each workload.
    pub fn all() -> Vec<Case> {
        shapes::all()
            .into_iter()
            .flat_map(|shape| {
                Workload::ALL
                    .into_iter()
                    .map(move |workload| Case { shape, workload })
            })
            .collect()
    }

    /// `workload shape`.
    pub fn name(&self) -> String {
        format!("{} {}", self.workload.name(), self.shape.name())
    }

    /// The sizes measured: n, 2n, 4n.
    pub fn sizes(&self) -> [usize; 3] {
        let n = self.shape.pattern().n();
        [n, 2 * n, 4 * n]
    }

    /// The work units of the workload on the shape at each size (on this thread).
    pub fn count_work(&self) -> [u64; 3] {
        self.sizes().map(|size| {
            let source = self.shape.source(size);
            solid_kernel::work::counted(|| std::hint::black_box(self.workload.run(&source))).0
        })
    }
}

/// A case's three measures and what they say.
#[derive(Clone, Debug)]
pub struct Growth {
    pub counts: [u64; 3],
}

impl Growth {
    /// `W(2n) / W(n)`, `W(4n) / W(2n)`, and `(W(4n) − W(2n)) / (W(2n) − W(n))` (`None` when the
    /// growth is negligible, see [`NEGLIGIBLE`]).
    pub fn ratios(&self) -> (f64, f64, Option<f64>) {
        let [a, b, c] = self.counts.map(|count| count as f64);
        let first = b / a.max(1.0);
        let second = c / b.max(1.0);
        let growth = c - b;
        let marginal = (growth > NEGLIGIBLE * c).then(|| growth / (b - a).max(1.0));
        (first, second, marginal)
    }

    /// The largest of the ratios: what the gate compares with [`MAX_RATIO`] and a pin.
    pub fn ratio(&self) -> f64 {
        let (first, second, marginal) = self.ratios();
        first.max(second).max(marginal.unwrap_or(0.0))
    }

    /// Whether the growth was large enough to be judged by its shape ([`NEGLIGIBLE`]).
    pub fn judged(&self) -> bool {
        self.ratios().2.is_some()
    }

    pub fn linear(&self) -> bool {
        self.ratio() <= MAX_RATIO
    }
}

impl std::fmt::Display for Growth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (first, second, marginal) = self.ratios();
        write!(
            f,
            "{} / {} / {} | {first:.2} {second:.2} {}",
            self.counts[0],
            self.counts[1],
            self.counts[2],
            marginal.map_or("-".to_owned(), |ratio| format!("{ratio:.2}"))
        )
    }
}

/// A known super-linear case of main: `workload<TAB>shape<TAB>ratio<TAB>why`.
#[derive(Clone, Debug)]
pub struct Pin {
    pub workload: String,
    pub shape: String,
    pub ratio: f64,
    pub why: String,
}

/// The pins of one meter (`pins/<meter>.tsv`).
pub struct Pins(pub Vec<Pin>);

/// How much a pinned case may exceed its pinned ratio (the code around it changes its constant
/// factors; a cost that spreads grows the ratio past this).
pub const PIN_SLACK: f64 = 1.05;

/// A pinned case at or under this ratio is linear now and must drop its pin; between this and
/// [`MAX_RATIO`] it keeps it (a ratio near the threshold does not flip the gate between runs).
pub const FIXED: f64 = 2.05;

impl Pins {
    pub fn parse(text: &str) -> Pins {
        Pins(
            text.lines()
                .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
                .map(|line| {
                    let fields: Vec<&str> = line.split('\t').collect();
                    let [workload, shape, ratio, why] = fields[..] else {
                        panic!("a pin is workload, shape, ratio, why (tab-separated): {line}");
                    };
                    Pin {
                        workload: workload.to_owned(),
                        shape: shape.to_owned(),
                        ratio: ratio.parse().unwrap_or_else(|_| panic!("a ratio: {line}")),
                        why: why.to_owned(),
                    }
                })
                .collect(),
        )
    }

    pub fn of(meter: Meter) -> Pins {
        Pins::parse(match meter {
            Meter::Work => include_str!("../pins/work.tsv"),
            Meter::Instructions => include_str!("../pins/instructions.tsv"),
        })
    }

    fn get(&self, case: &Case) -> Option<&Pin> {
        let shape = case.shape.name();
        self.0
            .iter()
            .find(|pin| pin.workload == case.workload.name() && pin.shape == shape)
    }

    /// The gate over `measured` (each case with its growth): every failure, as a line; and the
    /// pin lines that would describe today's super-linear cases (for `solid-scaling … --record`).
    pub fn judge(&self, meter: Meter, measured: &[(Case, Growth)]) -> (Vec<String>, Vec<String>) {
        let mut failures = Vec::new();
        let mut record = Vec::new();
        for (case, growth) in measured {
            let pin = self.get(case);
            if !growth.linear() {
                record.push(format!(
                    "{}\t{}\t{:.2}\t{}",
                    case.workload.name(),
                    case.shape.name(),
                    growth.ratio(),
                    pin.map_or("TODO: why", |pin| pin.why.as_str())
                ));
            }
            match pin {
                None if !growth.linear() => failures.push(format!(
                    "{} is super-linear ({}): {growth}",
                    case.name(),
                    meter.name()
                )),
                Some(pin) if growth.ratio() <= FIXED => failures.push(format!(
                    "{} is linear now ({}): remove its pin ({:.2}, {}): {growth}",
                    case.name(),
                    meter.name(),
                    pin.ratio,
                    pin.why
                )),
                Some(pin) if growth.ratio() > pin.ratio * PIN_SLACK => failures.push(format!(
                    "{} grew past its pin ({}, pinned {:.2}, {}): {growth}",
                    case.name(),
                    meter.name(),
                    pin.ratio,
                    pin.why
                )),
                _ => {}
            }
        }
        for pin in &self.0 {
            let known = measured.iter().any(|(case, _)| {
                case.workload.name() == pin.workload && case.shape.name() == pin.shape
            });
            if !known && shapes::named(&pin.shape).is_none() {
                failures.push(format!(
                    "a pin names no shape: {} {}",
                    pin.workload, pin.shape
                ));
            }
        }
        (failures, record)
    }
}

/// Runs `cases` on `threads` threads with `stack` bytes each (the nesting shapes recurse),
/// measuring each with `measure`, in the order of `cases`.
pub fn measure_all<T: Send>(
    cases: &[Case],
    threads: usize,
    stack: usize,
    measure: impl Fn(&Case) -> T + Sync,
) -> Vec<T> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<(usize, T)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.max(1))
            .map(|_| {
                std::thread::Builder::new()
                    .stack_size(stack)
                    .spawn_scoped(scope, || {
                        let mut done = Vec::new();
                        loop {
                            let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(case) = cases.get(index) else {
                                break;
                            };
                            done.push((index, measure(case)));
                        }
                        done
                    })
                    .expect("a worker thread")
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a measure panicked"))
            .collect()
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// The stack the measures run on: the nesting shapes' compile recurses on their depth.
pub const STACK: usize = 256 << 20;
