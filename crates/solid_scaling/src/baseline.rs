//! The per-case baseline (`baseline.tsv`): every case's curvature `Q` and `W(4n)` by both exact
//! meters, as recorded. The pins and the curvature bound say whether a case is super-linear at
//! all; the baseline says whether this pull request made any case's quadratic part larger. A
//! case whose `Q` moved past [`tolerance`] of its baseline fails, whatever its `W(4n)`: a small
//! quadratic beside a large linear term (a scan of the earlier siblings in one element path,
//! `Q = 12,288` under a bound of 43,936) passes the bound but not its baseline. Linear work does
//! not move `Q`, so the baseline does not churn: four benign edits measured on the whole catalog
//! (linear work per child, `Vec` presizing removed, a hash set growing with the module, sets
//! presized) moved `Q` by at most 5 counter units and 1 allocation in any case.
//!
//! The file, one line per shape (547 lines):
//!
//! ```text
//! <shape> TAB <workload 1> TAB … TAB <workload 7>
//! ```
//!
//! each workload's field `Q_counters W4n_counters Q_allocations W4n_allocations` (spaces), in
//! [`Workload::ALL`]'s order (the header comment names it). `--record` writes it: every case
//! measured gets today's numbers, so small moves within the tolerance cannot add up across pull
//! requests into a spurious failure; the cases not measured (`--filter`) keep theirs. The run
//! prints what moved past the tolerance, and the drift it refreshed within it.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::shapes::{self, Shape};
use crate::workloads::Workload;
use crate::{Case, Growth, Meter};

/// The share of a case's baseline curvature it may move by: 2%, as an exact pin's
/// ([`crate::CURVATURE_SLACK`]), in integers (`100·|ΔQ| ≤ 2·|Q|`).
pub const SLACK_PERCENT: i128 = 2;

/// The smallest move of `Q` a case is allowed (whatever its baseline): benign edits move it by
/// at most 5 counter units or 1 allocation (the module documentation); a new per-item step (each
/// item's name gains a digit at 100 items) is `Q ≈ 72` at n = 64. One pass over the earlier
/// siblings per sibling at n = 64 is `Q = 12,288`: 96 times this.
pub const FLOOR: i128 = 128;

/// How far a case's `Q` may move from its baseline `Q`: `max(2% of |Q|, FLOOR)`.
pub fn tolerance(baseline: i128) -> i128 {
    (baseline.abs() * SLACK_PERCENT / 100).max(FLOOR)
}

/// One case's recorded numbers by one exact meter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub curvature: i128,
    pub w4n: u64,
}

impl Entry {
    pub fn of(growth: &Growth) -> Entry {
        Entry {
            curvature: growth.curvature(),
            w4n: growth.counts[2],
        }
    }
}

/// What the baseline says of one case by one meter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// `Q` as recorded.
    Same,
    /// `Q` moved, within its tolerance.
    Within,
    /// `Q` rose past its tolerance: fails.
    Rose,
    /// `Q` fell past its tolerance: fails until recorded again (a stale baseline would let a
    /// later regression up to the old `Q` pass).
    Fell,
    /// Not in the baseline (a new shape or workload): fails until recorded.
    Missing,
}

impl Check {
    pub fn fails(self) -> bool {
        matches!(self, Check::Rose | Check::Fell | Check::Missing)
    }

    pub fn label(self) -> &'static str {
        match self {
            Check::Same => "as its baseline",
            Check::Within => "within its baseline's tolerance",
            Check::Rose => "ROSE past its baseline curvature: fails",
            Check::Fell => "fell below its baseline curvature: record it again (fails)",
            Check::Missing => "not in the baseline: record it (fails)",
        }
    }
}

/// The committed baseline: entries by case name and meter (0 counters, 1 allocations).
pub struct Baseline {
    pub entries: HashMap<String, [Entry; 2]>,
    pub errors: Vec<String>,
}

fn slot(meter: Meter) -> usize {
    match meter {
        Meter::Counters => 0,
        Meter::Allocations => 1,
        Meter::Instructions => panic!("the instruction meter has no baseline"),
    }
}

impl Baseline {
    pub fn path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("baseline.tsv")
    }

    pub fn committed() -> Baseline {
        Baseline::parse(include_str!("../baseline.tsv"))
    }

    pub fn parse(text: &str) -> Baseline {
        let shapes: std::collections::HashSet<String> =
            shapes::all().iter().map(Shape::name).collect();
        let mut entries = HashMap::new();
        let mut errors = Vec::new();
        for line in text.lines() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let shape = fields[0];
            if !shapes.contains(shape) {
                errors.push(format!("baseline.tsv: no shape is named {shape}"));
                continue;
            }
            if fields.len() != 1 + Workload::ALL.len() {
                errors.push(format!(
                    "baseline.tsv: {shape}: {} workloads, not {}",
                    fields.len() - 1,
                    Workload::ALL.len()
                ));
                continue;
            }
            for (workload, field) in Workload::ALL.iter().zip(&fields[1..]) {
                let numbers: Vec<&str> = field.split(' ').collect();
                let parsed = match numbers[..] {
                    [qc, wc, qa, wa] => (|| {
                        Some([
                            Entry {
                                curvature: qc.parse().ok()?,
                                w4n: wc.parse().ok()?,
                            },
                            Entry {
                                curvature: qa.parse().ok()?,
                                w4n: wa.parse().ok()?,
                            },
                        ])
                    })(),
                    _ => None,
                };
                let name = format!("{} {shape}", workload.name());
                match parsed {
                    Some(entry) => {
                        if entries.insert(name, entry).is_some() {
                            errors.push(format!("baseline.tsv: {shape} is listed twice"));
                        }
                    }
                    None => errors.push(format!(
                        "baseline.tsv: {name}: not `Q W(4n) Q W(4n)` (counters, allocations): {field:?}"
                    )),
                }
            }
        }
        Baseline { entries, errors }
    }

    pub fn get(&self, case: &Case, meter: Meter) -> Option<Entry> {
        self.entries
            .get(&case.name())
            .map(|entry| entry[slot(meter)])
    }

    /// The check of one case by one meter.
    pub fn check(&self, case: &Case, meter: Meter, growth: &Growth) -> Check {
        let Some(entry) = self.get(case, meter) else {
            return Check::Missing;
        };
        let moved = growth.curvature() - entry.curvature;
        if moved == 0 {
            Check::Same
        } else if moved.abs() <= tolerance(entry.curvature) {
            Check::Within
        } else if moved > 0 {
            Check::Rose
        } else {
            Check::Fell
        }
    }

    /// Each case's check, and the failures as lines (the file's errors first).
    pub fn judge(&self, meter: Meter, measured: &[(Case, Growth)]) -> (Vec<Check>, Vec<String>) {
        let checks: Vec<Check> = measured
            .iter()
            .map(|(case, growth)| self.check(case, meter, growth))
            .collect();
        let mut failures = self.errors.clone();
        for ((case, growth), check) in measured.iter().zip(&checks) {
            if check.fails() {
                let was = self.get(case, meter).map_or(String::new(), |entry| {
                    format!(
                        " [baseline curvature {} at W(4n) {}, tolerance {}; moved {:+}]",
                        entry.curvature,
                        entry.w4n,
                        tolerance(entry.curvature),
                        growth.curvature() - entry.curvature
                    )
                });
                failures.push(format!(
                    "{} ({}): {}: {growth}{was}",
                    case.name(),
                    meter.name(),
                    check.label()
                ));
            }
        }
        (checks, failures)
    }

    /// The summary's clause: `baseline: 3829 same, 0 within tolerance, 0 rose, 0 fell, 0 missing`.
    pub fn summary(checks: &[Check]) -> String {
        let count = |check| checks.iter().filter(|seen| **seen == check).count();
        format!(
            "baseline: {} same, {} within tolerance, {} ROSE past it, {} fell past it, {} missing",
            count(Check::Same),
            count(Check::Within),
            count(Check::Rose),
            count(Check::Fell),
            count(Check::Missing)
        )
    }

    /// The baseline with today's measures recorded (`measured`: each meter's, the same cases in
    /// the same order): every case measured gets today's numbers (within its tolerance too: no
    /// drift accumulates); cases not measured keep theirs. A new shape is written once all its
    /// workloads are measured. The file's text, and a summary of what changed.
    pub fn record(&self, measured: [&[(Case, Growth)]; 2]) -> (String, String) {
        let mut entries = self.entries.clone();
        let mut changes: Vec<(i128, String)> = Vec::new();
        let mut added = 0;
        // The drift refreshed within the tolerance: entries, the sum and the largest |ΔQ|, and
        // the entries whose W(4n) alone moved.
        let (mut drifted, mut drift, mut largest, mut w4n_only) = (0usize, 0i128, 0i128, 0usize);
        for (meter_slot, meter) in [Meter::Counters, Meter::Allocations]
            .into_iter()
            .enumerate()
        {
            for (case, growth) in measured[meter_slot] {
                let check = self.check(case, meter, growth);
                let today = Entry::of(growth);
                let name = case.name();
                if matches!(check, Check::Same | Check::Within) {
                    let entry = entries.get_mut(&name).expect("a case in the baseline");
                    let moved = (today.curvature - entry[meter_slot].curvature).abs();
                    if moved != 0 {
                        drifted += 1;
                        drift += moved;
                        largest = largest.max(moved);
                    } else if today.w4n != entry[meter_slot].w4n {
                        w4n_only += 1;
                    }
                    entry[meter_slot] = today;
                    continue;
                }
                if check == Check::Missing && entries.contains_key(&name) {
                    // Added with both meters' numbers by the first meter's loop.
                    continue;
                }
                match entries.get_mut(&name) {
                    Some(entry) => {
                        let moved = today.curvature - entry[meter_slot].curvature;
                        changes.push((
                            moved,
                            format!(
                                "{name} ({}): Q {} -> {} ({moved:+})",
                                meter.name(),
                                entry[meter_slot].curvature,
                                today.curvature
                            ),
                        ));
                        entry[meter_slot] = today;
                    }
                    None => {
                        // A new case: both meters' numbers come with it.
                        added += 1;
                        let mut entry = [today; 2];
                        if let Some((_, other)) = measured[1 - meter_slot]
                            .iter()
                            .find(|(other, _)| other.name() == name)
                        {
                            entry[1 - meter_slot] = Entry::of(other);
                        }
                        entries.insert(name, entry);
                    }
                }
            }
        }
        let mut partial: Vec<String> = Vec::new();
        let mut text = format!(
            "# The scaling gate's per-case baseline (src/baseline.rs): one line per shape, then per\n\
             # workload ({}) `Q W(4n)` by counters, then by allocations.\n\
             # Written by `solid-scaling work --record`; review its diff.\n",
            Workload::ALL.map(|workload| workload.name()).join(", ")
        );
        for shape in shapes::all() {
            let shape = shape.name();
            let fields: Vec<String> = Workload::ALL
                .iter()
                .filter_map(|workload| {
                    entries
                        .get(&format!("{} {shape}", workload.name()))
                        .map(|[c, a]| {
                            format!("{} {} {} {}", c.curvature, c.w4n, a.curvature, a.w4n)
                        })
                })
                .collect();
            if fields.len() == Workload::ALL.len() {
                let _ = writeln!(text, "{shape}\t{}", fields.join("\t"));
            } else if !fields.is_empty() {
                partial.push(format!(
                    "{shape} ({} of {} workloads measured)",
                    fields.len(),
                    Workload::ALL.len()
                ));
            }
        }
        let rose = changes.iter().filter(|(moved, _)| *moved > 0).count();
        let fell = changes.len() - rose;
        let mut summary = format!(
            "baseline recorded: {} entries past their tolerance ({rose} rose, {fell} fell), {added} new; drift refreshed within the tolerance: {drifted} entries (|ΔQ| {drift} in all, at most {largest}), {w4n_only} more with W(4n) alone moved",
            changes.len()
        );
        for shape in &partial {
            let _ = write!(
                summary,
                "\n  NOT WRITTEN: new shape {shape}: record it with a --filter that matches the whole shape (its name) or without --filter"
            );
        }
        changes.sort_by_key(|(moved, _)| std::cmp::Reverse(moved.abs()));
        for (_, line) in changes.iter().take(20) {
            let _ = write!(summary, "\n  {line}");
        }
        if changes.len() > 20 {
            let _ = write!(summary, "\n  … and {} more", changes.len() - 20);
        }
        (text, summary)
    }
}
