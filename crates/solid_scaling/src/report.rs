//! The gate's readable report (`--report <file>`, Markdown: the `scaling-report.yml` workflow's
//! job summary) and its full table (`--tsv <file>`, every case: the workflow's artifact). Both
//! print the gate's own verdicts ([`crate::Pins::verdict`]).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::{Case, Growth, Judgement, Limit, Meter, Pins, Verdict};

/// The TSV header [`tsv`] writes.
pub const TSV_HEADER: &str = "meter\tworkload\tshape\tn\t2n\t4n\tratio_2n\tratio_4n\tmarginal\tcurvature\tverdict\tpin\tcause";

/// Every case, one line each, under [`TSV_HEADER`] (without it).
pub fn tsv(pins: &Pins, measured: &[(Case, Growth)], judgement: &Judgement) -> String {
    let mut out = String::new();
    for ((case, growth), verdict) in measured.iter().zip(&judgement.verdicts) {
        let (first, second, marginal) = growth.ratios();
        let pin = pins.get(case);
        let [a, b, c] = growth.counts;
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{a}\t{b}\t{c}\t{first:.3}\t{second:.3}\t{}\t{}\t{}\t{}\t{}",
            pins.meter.name(),
            case.workload.name(),
            case.shape.name(),
            marginal.map_or("-".to_owned(), |ratio| format!("{ratio:.3}")),
            growth.curvature(),
            verdict.label(),
            pin.map_or("-".to_owned(), |pin| match pin.limit {
                Limit::Ratio(ratio) => format!("{ratio:.3}"),
                Limit::Counts([a, b, c]) => format!("{a}/{b}/{c}"),
            }),
            pin.map_or("-", |pin| pin.why.as_str()),
        );
    }
    out
}

/// The Markdown report of one meter: the totals, the super-linear cases grouped by cause, and
/// every super-linear case (or failing one) with its counts, ratios and verdict.
pub fn markdown(pins: &Pins, measured: &[(Case, Growth)], judgement: &Judgement) -> String {
    let meter = pins.meter;
    let mut out = String::new();
    let _ = writeln!(out, "## Scaling: {}\n", meter_title(meter));
    let _ = writeln!(out, "`{}`\n", judgement.summary(meter));
    let _ = writeln!(
        out,
        "| cases | linear | pinned | NEW super-linear | pins to drop | grew past pin | {} |",
        if meter.exact() {
            "pins to record again"
        } else {
            "pinned, in the noise band"
        }
    );
    let _ = writeln!(out, "|---:|---:|---:|---:|---:|---:|---:|");
    let _ = writeln!(
        out,
        "| {} | {} | {} | {} | {} | {} | {} |\n",
        judgement.verdicts.len(),
        judgement.count(Verdict::Linear),
        judgement.count(Verdict::Pinned),
        judgement.count(Verdict::New),
        judgement.count(Verdict::DropPin),
        judgement.count(Verdict::Grew),
        judgement.count(if meter.exact() {
            Verdict::Loose
        } else {
            Verdict::PinKept
        }),
    );
    let errors = &judgement.failures
        [..judgement.failures.len() - judgement.verdicts.iter().filter(|v| v.fails()).count()];
    if !errors.is_empty() {
        let _ = writeln!(out, "**Errors in pins/{}.tsv:**\n", meter.name());
        for error in errors {
            let _ = writeln!(out, "- {error}");
        }
        out.push('\n');
    }
    // The cases the report lists: every super-linear one and every failing one.
    let listed: Vec<(&Case, &Growth, Verdict)> = measured
        .iter()
        .zip(&judgement.verdicts)
        .filter(|((_, growth), verdict)| !growth.linear() || verdict.fails())
        .map(|((case, growth), verdict)| (case, growth, *verdict))
        .collect();
    let cause = |case: &Case, verdict: Verdict| match pins.get(case) {
        Some(pin) => pin.why.clone(),
        None if verdict == Verdict::New => "NEW: not pinned".to_owned(),
        None => "-".to_owned(),
    };
    // By cause: the pins (cases) it explains, its worst ratio, the modes it shows in.
    let mut causes: BTreeMap<String, (usize, f64, Vec<&str>, bool)> = BTreeMap::new();
    for (case, growth, verdict) in &listed {
        let entry = causes
            .entry(cause(case, *verdict))
            .or_insert((0, 0.0, Vec::new(), false));
        entry.0 += 1;
        entry.1 = entry.1.max(growth.ratio());
        if !entry.2.contains(&case.workload.name()) {
            entry.2.push(case.workload.name());
        }
        entry.3 |= verdict.fails();
    }
    let mut causes: Vec<_> = causes.into_iter().collect();
    // Failing causes first, then by the number of cases.
    causes.sort_by(|(a, x), (b, y)| y.3.cmp(&x.3).then(y.0.cmp(&x.0)).then(a.cmp(b)));
    let _ = writeln!(out, "### By cause\n");
    let _ = writeln!(out, "| cause | cases | worst ratio | modes |");
    let _ = writeln!(out, "|---|---:|---:|---|");
    for (cause, (cases, worst, modes, fails)) in &causes {
        let _ = writeln!(
            out,
            "| {}{} | {cases} | {worst:.3} | {} |",
            if *fails { "**FAILS** " } else { "" },
            escape(cause),
            modes.join(", ")
        );
    }
    let _ = writeln!(out, "\n### Every super-linear case ({})\n", listed.len());
    let _ = writeln!(
        out,
        "| mode | shape | n | 2n | 4n | 2n/n | 4n/2n | marginal | verdict |"
    );
    let _ = writeln!(out, "|---|---|---:|---:|---:|---:|---:|---:|---|");
    let mut sorted = listed;
    sorted.sort_by(|(a, x, u), (b, y, v)| {
        v.fails()
            .cmp(&u.fails())
            .then(y.ratio().total_cmp(&x.ratio()))
            .then(a.name().cmp(&b.name()))
    });
    for (case, growth, verdict) in sorted {
        let (first, second, marginal) = growth.ratios();
        let [a, b, c] = growth.counts;
        let _ = writeln!(
            out,
            "| {} | `{}` | {a} | {b} | {c} | {first:.3} | {second:.3} | {} | {} |",
            case.workload.name(),
            case.shape.name(),
            marginal.map_or("-".to_owned(), |ratio| format!("{ratio:.3}")),
            verdict.label()
        );
    }
    out.push('\n');
    out
}

fn meter_title(meter: Meter) -> &'static str {
    match meter {
        Meter::Counters => "counters (coverage counters over the whole graph, exact)",
        Meter::Allocations => "allocations (count, exact)",
        Meter::Instructions => "instructions (callgrind, arm64)",
        Meter::Output => "output (bytes produced, exact)",
    }
}

fn escape(text: &str) -> String {
    text.replace('|', "\\|")
}
