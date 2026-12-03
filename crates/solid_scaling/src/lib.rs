//! The scaling gate (FACTS2 Z): every shape of the catalog ([`shapes`]) under every workload
//! ([`workloads`]) at n, 2n and 4n, its work measured exactly, never timed:
//!
//! - **work units** ([`Meter::Work`]): `solid_kernel::work`'s counter (one unit per node every
//!   `oxc_ast_visit` walk of the compiler and the checker enters, and what the instrumented scans
//!   look at), exact on every platform, on every pull request (`tests/gate.rs`);
//! - **instructions** ([`Meter::Instructions`]): the instructions the process executes, counted
//!   by Valgrind's callgrind (Linux; the manual and weekly workflows, on arm64), which sees
//!   every loop, ours and oxc's, counted or not.
//!
//! A case is linear when its count at 2n is at most [`MAX_RATIO`] times its count at n, the same
//! from 2n to 4n, and the growth from 2n to 4n is at most [`MAX_RATIO`] times the growth from n to
//! 2n (which a constant cost does not hide: linear 2, quadratic 4). A case that is not is a
//! failure unless it is pinned ([`Pins`]): a known super-linear case of main, by exact shape and
//! workload. A work pin holds the case's three counts, and its super-linear term (the second
//! difference, [`Growth::second_difference`]) may not grow: a second quadratic in a pinned shape
//! shows even when the ratio stays near 4. An instruction pin holds the ratio (the counts vary
//! by about 1% from run to run). A pin on a case that became linear must go. So a known cost
//! cannot spread to another shape, nor grow, and a fix shows.

pub mod report;
pub mod shapes;
pub mod valgrind;
pub mod workloads;

use shapes::Shape;
use workloads::Workload;

/// The largest ratio a linear case shows (see the crate documentation): linear is 2, quadratic
/// 4; the margin takes in a hash table's growth step or a sort's `log n`.
pub const MAX_RATIO: f64 = 2.2;

/// The instruction meter only: a growth from 2n to 4n smaller than this fraction of the count
/// at 4n is not judged by its shape (the marginal ratio): the size-dependent instructions are
/// then small beside the module's constant cost, and the counts vary by about 1% from run to
/// run, which the ratio of two small growths would amplify. The two doubling ratios are still
/// judged. The exact meters judge every case.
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

    /// Whether the meter's counts are exact (the same in every run, on every platform): its pins
    /// then hold counts, and every case is judged.
    pub fn exact(self) -> bool {
        self != Meter::Instructions
    }

    /// The pins file, as committed.
    pub fn pins_text(self) -> &'static str {
        match self {
            Meter::Work => include_str!("../pins/work.tsv"),
            Meter::Instructions => include_str!("../pins/instructions.tsv"),
        }
    }

    /// The pins file's path in the source tree (what `--record` rewrites).
    pub fn pins_path(self) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("pins")
            .join(format!("{}.tsv", self.name()))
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

/// A case's three counts and what they say.
#[derive(Clone, Copy, Debug)]
pub struct Growth {
    pub counts: [u64; 3],
    /// Whether the counts are exact ([`Meter::exact`]): every case is then judged.
    pub exact: bool,
}

impl Growth {
    /// `W(2n) / W(n)`, `W(4n) / W(2n)`, and `(W(4n) − W(2n)) / (W(2n) − W(n))` (`None` for the
    /// instruction meter when the growth is negligible, see [`NEGLIGIBLE`]; 1 for exact counts
    /// that do not grow at all).
    pub fn ratios(&self) -> (f64, f64, Option<f64>) {
        let [a, b, c] = self.counts.map(|count| count as f64);
        let first = b / a.max(1.0);
        let second = c / b.max(1.0);
        let growth = c - b;
        let marginal = if self.exact {
            Some(if growth <= 0.0 {
                0.0
            } else {
                growth / (b - a).max(1.0)
            })
        } else {
            (growth > NEGLIGIBLE * c).then(|| growth / (b - a).max(1.0))
        };
        (first, second, marginal)
    }

    /// The largest of the ratios: what the gate compares with [`MAX_RATIO`].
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

    /// `W(4n) − 3·W(2n) + 2·W(n)`: for `W = c + a·n + b·n²`, `6·b·n²`. The constant and the
    /// linear terms cancel, so it is the super-linear work alone: what an exact pin bounds.
    pub fn second_difference(&self) -> i128 {
        let [a, b, c] = self.counts.map(i128::from);
        c - 3 * b + 2 * a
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

/// What a pin bounds.
#[derive(Clone, Copy, Debug)]
pub enum Limit {
    /// The instruction meter: the case's ratio ([`Growth::ratio`]), which it may not exceed by
    /// more than [`PIN_SLACK`].
    Ratio(f64),
    /// An exact meter: the case's counts at n, 2n, 4n; its second difference may not exceed
    /// theirs by more than [`PIN_SLACK`], nor fall under [`LOOSE`] of it.
    Counts([u64; 3]),
}

/// A known super-linear case of main: `workload<TAB>shape<TAB>ratio<TAB>why` (instructions) or
/// `workload<TAB>shape<TAB>W(n)<TAB>W(2n)<TAB>W(4n)<TAB>why` (work).
#[derive(Clone, Debug)]
pub struct Pin {
    pub workload: String,
    pub shape: String,
    pub limit: Limit,
    pub why: String,
}

impl Pin {
    fn key(&self) -> String {
        format!("{} {}", self.workload, self.shape)
    }

    /// The pinned ratio (an exact pin's, from its counts).
    pub fn ratio(&self) -> f64 {
        match self.limit {
            Limit::Ratio(ratio) => ratio,
            Limit::Counts(counts) => Growth {
                counts,
                exact: true,
            }
            .ratio(),
        }
    }
}

/// The pins of one meter (`pins/<meter>.tsv`), and what is wrong with the file: a line that
/// does not parse, a workload or a shape that does not exist, a case pinned twice.
pub struct Pins {
    pub meter: Meter,
    pub pins: Vec<Pin>,
    pub errors: Vec<String>,
}

/// How much a pinned case may exceed its pin (the code around it changes its constant factors;
/// a cost that spreads or a second super-linear term grows past this).
pub const PIN_SLACK: f64 = 1.05;

/// An exact pin whose case's super-linear work fell under this fraction of the pinned one must
/// be recorded again (`--record`): a loose pin would hide a later regression in its slack.
pub const LOOSE: f64 = 0.90;

/// The instruction meter only: a pinned case at or under this ratio is linear now and must drop
/// its pin; between this and [`MAX_RATIO`] it keeps it (a ratio near the threshold does not
/// flip the gate between runs). An exact meter's pin goes as soon as its case is linear.
pub const FIXED: f64 = 2.05;

/// What the gate says of one case: the one judgement the progress lines, the summary, the report
/// and the failures all print.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// Linear, not pinned.
    Linear,
    /// Super-linear, pinned, within its pin.
    Pinned,
    /// The instruction meter: pinned, linear within [`FIXED`]..[`MAX_RATIO`], the pin kept.
    PinKept,
    /// Super-linear and not pinned: fails.
    New,
    /// Pinned and linear now: fails until its pin goes.
    DropPin,
    /// Pinned, past its pin: fails.
    Grew,
    /// An exact pin whose super-linear work fell under [`LOOSE`] of it: fails until recorded
    /// again.
    Loose,
}

impl Verdict {
    pub fn fails(self) -> bool {
        matches!(
            self,
            Verdict::New | Verdict::DropPin | Verdict::Grew | Verdict::Loose
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Verdict::Linear => "linear",
            Verdict::Pinned => "super-linear, pinned",
            Verdict::PinKept => "linear within the noise band, pin kept",
            Verdict::New => "NEW super-linear (not pinned): fails",
            Verdict::DropPin => "linear now: drop its pin (fails)",
            Verdict::Grew => "GREW past its pin: fails",
            Verdict::Loose => "below its pin: record it again (fails)",
        }
    }
}

impl Pins {
    pub fn parse(meter: Meter, text: &str) -> Pins {
        let workloads: Vec<&str> = Workload::ALL
            .iter()
            .map(|workload| workload.name())
            .collect();
        let shapes: std::collections::HashSet<String> =
            shapes::all().iter().map(Shape::name).collect();
        let mut pins = Vec::new();
        let mut errors = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for line in text.lines() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let parsed = match (meter.exact(), &fields[..]) {
                (false, [workload, shape, ratio, why]) => ratio
                    .parse::<f64>()
                    .ok()
                    .filter(|ratio| ratio.is_finite() && *ratio > 0.0)
                    .map(|ratio| (workload, shape, Limit::Ratio(ratio), why)),
                (true, [workload, shape, n, n2, n4, why]) => {
                    match [n, n2, n4].map(|count| count.parse::<u64>().ok()) {
                        [Some(a), Some(b), Some(c)] => {
                            Some((workload, shape, Limit::Counts([a, b, c]), why))
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            let Some((workload, shape, limit, why)) = parsed else {
                errors.push(format!(
                    "pins/{}.tsv: not a pin ({}): {line}",
                    meter.name(),
                    if meter.exact() {
                        "workload, shape, W(n), W(2n), W(4n), why"
                    } else {
                        "workload, shape, ratio (finite), why"
                    }
                ));
                continue;
            };
            if !workloads.contains(workload) {
                errors.push(format!(
                    "pins/{}.tsv: no workload is named {workload}: {line}",
                    meter.name()
                ));
            }
            if !shapes.contains(*shape) {
                errors.push(format!(
                    "pins/{}.tsv: no shape is named {shape}: {line}",
                    meter.name()
                ));
            }
            if !seen.insert(format!("{workload} {shape}")) {
                errors.push(format!(
                    "pins/{}.tsv: {workload} {shape} is pinned twice",
                    meter.name()
                ));
            }
            pins.push(Pin {
                workload: (*workload).to_owned(),
                shape: (*shape).to_owned(),
                limit,
                why: (*why).to_owned(),
            });
        }
        Pins {
            meter,
            pins,
            errors,
        }
    }

    pub fn of(meter: Meter) -> Pins {
        Pins::parse(meter, meter.pins_text())
    }

    pub fn get(&self, case: &Case) -> Option<&Pin> {
        let key = case.name();
        self.pins.iter().find(|pin| pin.key() == key)
    }

    /// The verdict on one case.
    pub fn verdict(&self, case: &Case, growth: &Growth) -> Verdict {
        let Some(pin) = self.get(case) else {
            return if growth.linear() {
                Verdict::Linear
            } else {
                Verdict::New
            };
        };
        match pin.limit {
            Limit::Ratio(ratio) => {
                if growth.ratio() <= FIXED {
                    Verdict::DropPin
                } else if growth.linear() {
                    Verdict::PinKept
                } else if growth.ratio() > ratio * PIN_SLACK {
                    Verdict::Grew
                } else {
                    Verdict::Pinned
                }
            }
            Limit::Counts(counts) => {
                if growth.linear() {
                    return Verdict::DropPin;
                }
                let pinned = Growth {
                    counts,
                    exact: true,
                }
                .second_difference()
                .max(1) as f64;
                let now = growth.second_difference() as f64;
                if now > pinned * PIN_SLACK {
                    Verdict::Grew
                } else if now < pinned * LOOSE {
                    Verdict::Loose
                } else {
                    Verdict::Pinned
                }
            }
        }
    }

    /// The gate over `measured` (each case with its growth).
    pub fn judge(&self, measured: &[(Case, Growth)]) -> Judgement {
        let verdicts: Vec<Verdict> = measured
            .iter()
            .map(|(case, growth)| self.verdict(case, growth))
            .collect();
        let mut failures = self.errors.clone();
        for ((case, growth), verdict) in measured.iter().zip(&verdicts) {
            if verdict.fails() {
                let pin = self.get(case).map_or(String::new(), |pin| {
                    format!(
                        " [pinned {}, {}]",
                        match pin.limit {
                            Limit::Ratio(ratio) => format!("{ratio:.2}"),
                            Limit::Counts([a, b, c]) => format!(
                                "{a} / {b} / {c}, second difference {}",
                                Growth {
                                    counts: [a, b, c],
                                    exact: true
                                }
                                .second_difference()
                            ),
                        },
                        pin.why
                    )
                });
                failures.push(format!(
                    "{} ({}): {}: {growth}{}{pin}",
                    case.name(),
                    self.meter.name(),
                    verdict.label(),
                    if self.meter.exact() {
                        format!(", second difference {}", growth.second_difference())
                    } else {
                        String::new()
                    }
                ));
            }
        }
        Judgement { verdicts, failures }
    }

    /// The pin lines today's measures describe: every super-linear case (and, for the
    /// instruction meter, every pinned case it keeps), the reason of its current pin kept.
    pub fn record(&self, measured: &[(Case, Growth)]) -> Vec<String> {
        measured
            .iter()
            .filter(|(case, growth)| {
                !growth.linear()
                    || (!self.meter.exact() && growth.ratio() > FIXED && self.get(case).is_some())
            })
            .map(|(case, growth)| {
                let why = self.get(case).map_or("TODO: why", |pin| pin.why.as_str());
                if self.meter.exact() {
                    let [a, b, c] = growth.counts;
                    format!(
                        "{}\t{}\t{a}\t{b}\t{c}\t{why}",
                        case.workload.name(),
                        case.shape.name()
                    )
                } else {
                    format!(
                        "{}\t{}\t{:.2}\t{why}",
                        case.workload.name(),
                        case.shape.name(),
                        growth.ratio()
                    )
                }
            })
            .collect()
    }
}

/// The gate's result over a set of cases.
pub struct Judgement {
    /// Each measured case's verdict, in order.
    pub verdicts: Vec<Verdict>,
    /// Every failure, as a line (the pins file's errors first).
    pub failures: Vec<String>,
}

impl Judgement {
    pub fn count(&self, verdict: Verdict) -> usize {
        self.verdicts
            .iter()
            .filter(|seen| **seen == verdict)
            .count()
    }

    /// The one-line summary: `work: 3822 cases, 3538 linear, 284 pinned, 0 new super-linear …`.
    pub fn summary(&self, meter: Meter) -> String {
        let mut line = format!(
            "{}: {} cases, {} linear, {} pinned, {} NEW super-linear, {} pins to drop, {} grew past their pin",
            meter.name(),
            self.verdicts.len(),
            self.count(Verdict::Linear),
            self.count(Verdict::Pinned),
            self.count(Verdict::New),
            self.count(Verdict::DropPin),
            self.count(Verdict::Grew),
        );
        if meter.exact() {
            line += &format!(", {} pins to record again", self.count(Verdict::Loose));
        } else {
            line += &format!(
                ", {} pinned within the noise band",
                self.count(Verdict::PinKept)
            );
        }
        let errors = self.failures.len() - self.verdicts.iter().filter(|v| v.fails()).count();
        if errors > 0 {
            line += &format!(", {errors} errors in the pins file");
        }
        line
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
