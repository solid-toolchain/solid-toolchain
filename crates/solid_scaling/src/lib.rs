//! The scaling gate (FACTS2 Z): every shape of the catalog ([`shapes`]) under every workload
//! ([`workloads`]) at n, 2n and 4n, its work measured exactly, never timed, by three meters
//! ([`meter`] has the first two):
//!
//! - **counters** ([`Meter::Counters`], every pull request): LLVM's coverage counters over every
//!   crate of the graph, ours and the dependencies (the build `coverage/cargo` makes), plus
//!   `solid_kernel::work`'s units charged by hand for the standard library's scans: every loop
//!   iteration and every call of compiled code we build, instrumented by hand or not;
//! - **allocations** ([`Meter::Allocations`], the same run): the global allocator's allocations,
//!   so a copy that grows with the module shows though no loop of ours runs;
//! - **instructions** ([`Meter::Instructions`]): the instructions the process executes, counted
//!   by Valgrind's callgrind (Linux; the manual and weekly workflows, on arm64), which also sees
//!   the standard library's loops and the raw copies.
//!
//! And one meter of what the work produces, not of the work: **output** ([`Meter::Output`],
//! with the exact meters, every pull request), what a run produces ([`workloads::Workload::run`]):
//! the bytes of a compile's code (or of its error), the number of the check's diagnostics.
//! Output quadratic in the input costs every later step (the bundler, the browser) and, past
//! V8's string limit, fails (issue #143: every line indented once per level it nests in, 1 GB
//! for 16k nested classes, 7.5 GB for 32k nested `<Show>`s), while the work meters can miss it:
//! the printer's indentation is one `std` fill per line, which the counters do not see, in a
//! buffer the allocations count once per doubling.
//!
//! An exact meter judges a case by its quadratic part alone, the curvature
//! `Q = W(4n) − 3·W(2n) + 2·W(n)` ([`Growth::curvature`]; constant and linear work cancel in
//! it): the case is super-linear when `Q > max(1% of W(4n), 3·n)` ([`CURVATURE_SHARE`],
//! [`CURVATURE_PER_ITEM`]), whatever its ratios. A pin holds the case's three counts, and its
//! curvature may not move by more than 2%: a second quadratic in a pinned shape shows even when
//! the ratio stays near 4, and a fix shows. Linear work moves neither verdict. And every case's
//! `Q` may not move from its recorded value (`baseline/<pattern>/<construct>.tsv`, [`baseline`]) by more than
//! `max(2%, 128)`, whatever its `W(4n)`: a small quadratic beside a large linear term passes the
//! bound but not its baseline.
//!
//! The instruction meter (noisy: about 1% from run to run, and its counts shift with every
//! unrelated change) judges ratios instead: linear when its count at 2n is at most
//! [`MAX_RATIO`] times its count at n, the same from 2n to 4n, and the growth from 2n to 4n is at
//! most [`MAX_RATIO`] times the growth from n to 2n (which a constant cost does not hide: linear
//! 2, quadratic 4). Its pins hold the ratio, with a hysteresis ([`FIXED`]).
//!
//! A super-linear case is a failure unless it is pinned ([`Pins`]): a known super-linear case of
//! main, by exact shape and workload. A pin on a case that became linear must go. So a known
//! cost cannot spread to another shape, nor grow.

pub mod baseline;
pub mod bump;
pub mod corpus;
pub mod cover;
pub mod meter;
pub mod report;
pub mod shapes;
pub mod valgrind;
pub mod workloads;

use shapes::Shape;
use workloads::Workload;

/// The instruction meter only: the largest ratio a linear case shows (see the crate
/// documentation): linear is 2, quadratic 4; the margin takes in a hash table's growth step, a
/// sort's `log n` and callgrind's run-to-run variation (about 1%). The meter keeps ratios, not
/// the curvature the exact meters judge: its counts vary from run to run and shift with every
/// unrelated change of the code around a case, so an absolute curvature pin would churn on every
/// pull request, and a curvature bound of 1% of `W(4n)` sits inside its noise (`Q` amplifies a
/// 1% error of each count by up to 6). A ratio is scale-free: unrelated work that grows the
/// counts moves it little. The price is the one the exact meters avoid: a quadratic part small
/// beside the linear work passes under 2.2, and a large linear change can cross it.
pub const MAX_RATIO: f64 = 2.2;

/// An exact meter: the largest curvature of a linear case, as a share of `W(4n)`. Chosen from
/// the catalog (counters): the unpinned cases' `Q / W(4n)` runs
/// continuously up to 0.82% (`siblings/signals`, `siblings/static-attributes`, … : name digits
/// growing at 100 items and per-byte work, a few small scans), then nothing until 1.16%, where
/// the known quadratic families start (the emitter's sibling scans, `Dropped::holds`, …). 1%
/// sits in that gap (the bound is `W(4n) / 100`). Against a regression: at the catalog's n = 64, one more pass over every
/// earlier sibling at each sibling (`Q = 3·n²·k = 12,288·k` for k units per pair) exceeds it in
/// every case whose `W(4n)` is under `1.23M·k` units: most sibling and reference cases at k = 1,
/// and the rest at a few units per pair (the largest are pinned, and their 2% slack catches it).
///
/// An integer: the bound is `W(4n) / CURVATURE_SHARE` rounded down, so `Q` is compared with the
/// exact 1% (`100·Q ≤ W(4n)`).
pub const CURVATURE_SHARE: u64 = 100;

/// An exact meter: the smallest curvature per item (the shape's n) a super-linear case shows.
/// It matters where `W(4n)` is small: the allocation count (hundreds to thousands). A per-item
/// cost that starts at a threshold (each item's name gains a digit at 100 items: one more
/// allocation per item from there) has `Q = 156 − 3·28 = 72 ≈ 1.1·n` at n = 64 per site, and a
/// growing `Vec` per item `Q = −1`; the catalog's largest such case has two sites (`Q = 2.1·n`).
/// A copy per pair of items has `Q ≈ 3·n² = 192·n`, and a `log n` per item (a `Vec` growing per
/// level of a nesting, `Q = 2·n` per reallocation per level) shows from two reallocations per
/// level (`dom-lower-show nesting/show-callbacks`, `Q = 3.9·n`, pinned). 3 sits between.
pub const CURVATURE_PER_ITEM: u64 = 3;

/// The output meter's [`CURVATURE_PER_ITEM`], in bytes (diagnostics for the check). Two linear
/// growths show as curvature at the catalog's sizes:
///
/// - generated names gain a digit (`_el$99`, `_el$100`), each printed many times per item: up
///   to `Q = 45.6·n` (`dom-hydratable siblings/prop-constancy-components@module`); at twice the
///   sizes, where no item crosses a digit between the three, `Q` falls to within `CURVATURE_SHARE`;
/// - code nested below `solid_kernel::MAX_INDENTED_DEPTH` is indented once per level, a bounded
///   amount per line: `siblings/stale-nested-components` nests `n/4` functions (16 to 64), up
///   to `Q = 84·n`; scaled past the bound (`SOLID_SCALING_SCALE=16`), `Q = 99` bytes.
///
/// One more byte per pair of items is `Q = 3·n² = 192·n` at the siblings' n = 64, and per pair
/// of levels `768·n` at the nestings' 256; the printer indenting past the bound (issue #143, the
/// `unbounded-indentation` mutant) is `Q = 6,144·n`. 96 sits between: twice the digits', half a
/// byte per pair.
pub const OUTPUT_PER_ITEM: u64 = 96;

/// The instruction meter only: a growth from 2n to 4n smaller than this fraction of the count
/// at 4n is not judged by its shape (the marginal ratio): the size-dependent instructions are
/// then small beside the module's constant cost, and the counts vary by about 1% from run to
/// run, which the ratio of two small growths would amplify. The two doubling ratios are still
/// judged. The exact meters judge every case.
pub const NEGLIGIBLE: f64 = 0.10;

/// What a measure counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meter {
    Counters,
    Allocations,
    Instructions,
    Output,
}

impl Meter {
    pub fn name(self) -> &'static str {
        match self {
            Meter::Counters => "counters",
            Meter::Allocations => "allocations",
            Meter::Instructions => "instructions",
            Meter::Output => "output",
        }
    }

    /// Whether the meter's counts are exact (the same in every run, on every platform): its pins
    /// then hold counts, and every case is judged.
    pub fn exact(self) -> bool {
        self != Meter::Instructions
    }

    /// The smallest curvature per item of a super-linear case ([`Growth::curvature_floor`]).
    pub fn per_item(self) -> u64 {
        match self {
            Meter::Output => OUTPUT_PER_ITEM,
            Meter::Counters | Meter::Allocations | Meter::Instructions => CURVATURE_PER_ITEM,
        }
    }

    /// Whether each case's curvature is also held to its recorded value (`baseline.tsv`,
    /// [`baseline`]): the work meters', whose linear work is large beside a quadratic that may
    /// hide in it. Not the output's: its counts are the same on every platform and build, a
    /// linear case's curvature is a few bytes (names gaining a digit), and the curvature bound
    /// alone fails one byte per pair of items or levels.
    pub fn baselined(self) -> bool {
        matches!(self, Meter::Counters | Meter::Allocations)
    }

    /// The pins file, as committed.
    pub fn pins_text(self) -> &'static str {
        match self {
            Meter::Counters => include_str!("../pins/counters.tsv"),
            Meter::Allocations => include_str!("../pins/allocations.tsv"),
            Meter::Instructions => include_str!("../pins/instructions.tsv"),
            Meter::Output => include_str!("../pins/output.tsv"),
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

    /// The exact meters' counts at each size: `[counters, allocations, output]`, each at n, 2n,
    /// 4n. Each size runs once first, unmeasured, so what runs once per process (a lazy table) is
    /// no case's cost and the counts do not depend on the cases measured before. The counters are
    /// the process's: nothing else may run meanwhile (`solid-scaling work` measures in processes
    /// of one thread). The counters and the allocations are zero outside the counter meter's
    /// build ([`meter::BUILT`]); the output is the measured run's ([`Workload::run`]).
    pub fn count_exact(&self) -> [[u64; 3]; 3] {
        let sources = self.sizes().map(|size| self.shape.source(size));
        for source in &sources {
            std::hint::black_box(self.workload.run(source));
        }
        let counts = sources
            .each_ref()
            .map(|source| meter::counted(|| std::hint::black_box(self.workload.run(source))));
        [
            counts.map(|(count, _)| count.counters),
            counts.map(|(count, _)| count.allocations),
            counts.map(|(_, output)| output as u64),
        ]
    }
}

/// A case's three counts and what they say.
#[derive(Clone, Copy, Debug)]
pub struct Growth {
    pub counts: [u64; 3],
    /// What counted them: whether they are exact ([`Meter::exact`]), and the per-item floor of
    /// their curvature ([`Meter::per_item`]).
    pub meter: Meter,
    /// The shape's n (items, levels, characters): an exact meter's per-item curvature bound
    /// ([`Meter::per_item`]).
    pub n: u64,
}

impl Growth {
    /// `W(2n) / W(n)`, `W(4n) / W(2n)`, and `(W(4n) − W(2n)) / (W(2n) − W(n))` (`None` when the
    /// growth is too small to have a shape: under [`NEGLIGIBLE`] of `W(4n)` for instructions;
    /// for an exact meter, under `n` units from 2n to 4n, a step, not a shape). What the
    /// instruction meter judges; an exact meter prints them only, and judges the curvature.
    pub fn ratios(&self) -> (f64, f64, Option<f64>) {
        let [a, b, c] = self.counts.map(|count| count as f64);
        let first = b / a.max(1.0);
        let second = c / b.max(1.0);
        let growth = c - b;
        let judged = if self.meter.exact() {
            growth >= self.n as f64
        } else {
            growth > NEGLIGIBLE * c
        };
        let marginal = judged.then(|| growth / (b - a).max(1.0));
        (first, second, marginal)
    }

    /// The largest of the ratios: what the gate compares with [`MAX_RATIO`].
    pub fn ratio(&self) -> f64 {
        let (first, second, marginal) = self.ratios();
        first.max(second).max(marginal.unwrap_or(0.0))
    }

    /// Whether the growth was large enough to be judged by its shape ([`Growth::ratios`]).
    pub fn judged(&self) -> bool {
        self.ratios().2.is_some()
    }

    /// The meter's rule (crate documentation): an exact meter's curvature within
    /// [`Growth::curvature_bound`], the instruction meter's ratio within [`MAX_RATIO`].
    pub fn linear(&self) -> bool {
        if self.meter.exact() {
            self.curvature() <= self.curvature_bound()
        } else {
            self.ratio() <= MAX_RATIO
        }
    }

    /// An exact meter: the largest curvature of a linear case,
    /// `max(⌊W(4n) / CURVATURE_SHARE⌋, per_item · n)` ([`Meter::per_item`]): integers, so `Q` is compared
    /// with the exact 1% (`Q ≤ ⌊W(4n)/100⌋` exactly when `100·Q ≤ W(4n)`).
    pub fn curvature_bound(&self) -> i128 {
        let share = i128::from(self.counts[2] / CURVATURE_SHARE);
        share.max(self.curvature_floor())
    }

    /// An exact meter: `per_item · n` ([`Meter::per_item`]), the curvature a per-item step or a
    /// `log n` per item reaches. A pin's counts must exceed it ([`Limit::pins_something`]): the one rule the
    /// judge and the recorder share.
    pub fn curvature_floor(&self) -> i128 {
        i128::from(self.meter.per_item()) * i128::from(self.n)
    }

    /// The curvature `Q = W(4n) − 3·W(2n) + 2·W(n)`: for `W = a + b·n + c·n²`, `6·c·n²`. The
    /// constant and the linear terms cancel, so it is the quadratic part alone: what an exact pin
    /// bounds.
    pub fn curvature(&self) -> i128 {
        let [a, b, c] = self.counts.map(i128::from);
        c - 3 * b + 2 * a
    }
}

impl std::fmt::Display for Growth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (first, second, marginal) = self.ratios();
        write!(
            f,
            "{} / {} / {} | {first:.3} {second:.3} {}",
            self.counts[0],
            self.counts[1],
            self.counts[2],
            marginal.map_or("-".to_owned(), |ratio| format!("{ratio:.3}"))
        )?;
        if self.meter.exact() {
            write!(
                f,
                " | curvature {} (linear up to {})",
                self.curvature(),
                self.curvature_bound()
            )?;
        }
        Ok(())
    }
}

/// What a pin bounds.
#[derive(Clone, Copy, Debug)]
pub enum Limit {
    /// The instruction meter: the case's ratio ([`Growth::ratio`]), which it may not exceed by
    /// more than [`PIN_SLACK`].
    Ratio(f64),
    /// An exact meter: the case's counts at n, 2n, 4n; its curvature may not move from theirs by
    /// more than [`CURVATURE_SLACK`] either way.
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

impl Limit {
    /// Whether an exact pin with these counts pins anything at a case of `n` items: its curvature
    /// exceeds the per-item floor ([`Growth::curvature_floor`]). The judge drops a pin that does
    /// not ([`Verdict::DropPin`]); the recorder only writes pins that do (every pin it writes is
    /// of a case the judge calls super-linear or grown, whose curvature is above the floor). Not
    /// the share of `W(4n)`: linear work added beside a pinned quadratic lowers the share, and a
    /// pin re-recorded after it would otherwise be rejected by its own judge. The instruction
    /// meter's ratio pins always pin something.
    pub fn pins_something(&self, meter: Meter, n: u64) -> bool {
        match *self {
            Limit::Ratio(_) => true,
            Limit::Counts(counts) => {
                let growth = Growth { counts, meter, n };
                growth.curvature() > growth.curvature_floor()
            }
        }
    }
}

impl Pin {
    fn key(&self) -> String {
        format!("{} {}", self.workload, self.shape)
    }

    /// The pinned ratio (an exact pin's, from its counts).
    pub fn ratio(&self) -> f64 {
        match self.limit {
            Limit::Ratio(ratio) => ratio,
            // The ratios do not depend on the meter (only on exactness).
            Limit::Counts(counts) => Growth {
                counts,
                meter: Meter::Counters,
                n: 0,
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

/// The instruction meter: how much a pinned case may exceed its pinned ratio (the counts shift
/// with the code around it; a cost that spreads or a second super-linear term grows past this).
pub const PIN_SLACK: f64 = 1.05;

/// An exact meter: how far a pinned case's curvature may move from the pin's, as a fraction of
/// it. Above: a second super-linear cost in the shape (fails). Below: the cost fell, and the pin
/// is recorded again (fails until it is), so a later regression cannot hide in its slack.
/// Linear work elsewhere does not move the curvature, so pins do not churn.
pub const CURVATURE_SLACK: f64 = 0.02;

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
    /// An exact pin whose curvature fell by more than [`CURVATURE_SLACK`]: fails until recorded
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
            // The curvature first: within the pin's 2% the case keeps its pin whatever linear
            // work was added (a pin only goes when its quadratic part went); past it, grown;
            // under it, linear now (drop the pin) or a smaller quadratic (record it again).
            // A pin whose curvature is within the per-item floor pins nothing (the recorder's
            // rule too, `Limit::pins_something`): it goes on a linear case, and a super-linear
            // one grew past it (recording it again writes a pin that holds).
            Limit::Counts(counts) => {
                if !pin.limit.pins_something(self.meter, growth.n) {
                    return if growth.linear() {
                        Verdict::DropPin
                    } else {
                        Verdict::Grew
                    };
                }
                let pinned = Growth {
                    counts,
                    meter: self.meter,
                    n: growth.n,
                };
                let pinned = pinned.curvature() as f64;
                let now = growth.curvature() as f64;
                if now > pinned * (1.0 + CURVATURE_SLACK) {
                    Verdict::Grew
                } else if now >= pinned * (1.0 - CURVATURE_SLACK) {
                    Verdict::Pinned
                } else if growth.linear() {
                    Verdict::DropPin
                } else {
                    Verdict::Loose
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
                            Limit::Ratio(ratio) => format!("{ratio:.3}"),
                            Limit::Counts([a, b, c]) => format!(
                                "{a} / {b} / {c}, curvature {}",
                                Growth {
                                    counts: [a, b, c],
                                    meter: self.meter,
                                    n: 0,
                                }
                                .curvature()
                            ),
                        },
                        pin.why
                    )
                });
                failures.push(format!(
                    "{} ({}): {}: {growth}{pin}",
                    case.name(),
                    self.meter.name(),
                    verdict.label(),
                ));
            }
        }
        Judgement { verdicts, failures }
    }

    /// The pin lines today's measures describe, by the gate's own verdicts (so recording and
    /// judging cannot disagree): every case the gate would keep pinned or fail as super-linear
    /// (new, grown, below its pin); not a linear one, nor a pin to drop. An exact pin the gate
    /// holds within its slack keeps its counts (no churn); the others get today's. The reason of
    /// a current pin is kept. Recording is how a higher curvature is accepted (`--record`, an
    /// explicit step whose diff is reviewed), and every line it writes is a pin the judge then
    /// holds: `Pinned` on the same measures (`tests/pins.rs`, the round trip), by the one rule
    /// [`Limit::pins_something`] (a grown or new case's curvature is above the per-item floor).
    /// The pins of the cases not measured (`--filter`) are kept as they are, in catalog order.
    pub fn record(&self, measured: &[(Case, Growth)]) -> Vec<String> {
        let line = |workload: &str, shape: &str, limit: Limit, why: &str| match limit {
            Limit::Counts([a, b, c]) => format!("{workload}\t{shape}\t{a}\t{b}\t{c}\t{why}"),
            Limit::Ratio(ratio) => format!("{workload}\t{shape}\t{ratio:.3}\t{why}"),
        };
        let measured_names: std::collections::HashSet<String> =
            measured.iter().map(|(case, _)| case.name()).collect();
        // The pins of the cases not measured (a `--filter` left them out), as they are.
        let kept = self
            .pins
            .iter()
            .filter(|pin| !measured_names.contains(&format!("{} {}", pin.workload, pin.shape)))
            .map(|pin| {
                (
                    format!("{} {}", pin.workload, pin.shape),
                    line(&pin.workload, &pin.shape, pin.limit, &pin.why),
                )
            });
        let recorded = measured.iter().filter_map(|(case, growth)| {
            let verdict = self.verdict(case, growth);
            if matches!(verdict, Verdict::Linear | Verdict::DropPin) {
                return None;
            }
            let pin = self.get(case);
            let limit = match pin.map(|pin| pin.limit) {
                Some(limit @ Limit::Counts(_)) if verdict == Verdict::Pinned => limit,
                _ if self.meter.exact() => Limit::Counts(growth.counts),
                _ => Limit::Ratio(growth.ratio()),
            };
            debug_assert!(limit.pins_something(self.meter, growth.n));
            let why = pin.map_or("TODO: why", |pin| pin.why.as_str());
            Some((
                case.name(),
                line(case.workload.name(), &case.shape.name(), limit, why),
            ))
        });
        // In catalog order, as the file is.
        let order: std::collections::HashMap<String, usize> = Case::all()
            .iter()
            .enumerate()
            .map(|(at, case)| (case.name(), at))
            .collect();
        let mut lines: Vec<(String, String)> = kept.chain(recorded).collect();
        lines.sort_by_key(|(name, _)| order.get(name).copied().unwrap_or(usize::MAX));
        lines.into_iter().map(|(_, line)| line).collect()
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

    /// The one-line summary: `counters: 3829 cases, 3697 linear, 132 pinned, 0 NEW super-linear …`.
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

/// The stack the measures run on: the nesting shapes' compile recurses on their depth.
pub const STACK: usize = 256 << 20;
