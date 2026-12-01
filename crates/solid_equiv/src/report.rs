//! The report: counts, differences by scenario and category, the differing cases, and (against
//! the official compiler) each `official-allowlist.tsv` reason's inputs by behaviour.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::CaseResult;

/// Per input key: the allowlist reasons (or `NEW`) of its code differences under the four
/// equivalence modes, from `solid_diff::compare`.
pub type Reasons = BTreeMap<String, BTreeSet<String>>;

pub fn markdown(
    header: &str,
    results: &[CaseResult],
    seconds: f64,
    reasons: Option<&Reasons>,
    show: usize,
) -> String {
    let mut out = String::new();
    let different: Vec<&CaseResult> = results
        .iter()
        .filter(|r| !r.differences.is_empty())
        .collect();
    let crashed: Vec<&CaseResult> = results.iter().filter(|r| r.crashed()).collect();
    let timed_out: Vec<&CaseResult> = results.iter().filter(|r| r.timed_out()).collect();
    let runs: usize = results.iter().map(|r| r.runs).sum();
    let specs = results.iter().filter(|r| r.kind == "spec").count();
    let _ = writeln!(out, "# solid-equiv: {header}\n");
    let _ = writeln!(
        out,
        "{} cases ({} modules, {specs} runtime specs), {runs} runs, {seconds:.1} s\n",
        results.len(),
        results.len() - specs
    );
    let _ = writeln!(out, "| | cases |\n| --- | ---: |");
    let _ = writeln!(
        out,
        "| behaviour-equal | {} |",
        results.iter().filter(|r| r.equal()).count()
    );
    let _ = writeln!(out, "| **different** | **{}** |", different.len());
    let _ = writeln!(out, "| runner crashed | {} |", crashed.len());
    let _ = writeln!(
        out,
        "| not comparable: never finished | {} |\n",
        timed_out.len()
    );
    for result in &timed_out {
        let _ = writeln!(
            out,
            "- `{}`: {}",
            result.key,
            result.crash.as_deref().unwrap_or_default()
        );
    }
    if !timed_out.is_empty() {
        let _ = writeln!(out);
    }

    // Coverage: what side A's runs exercised.
    let flag = |r: &&CaseResult, key: &str| r.stats[key].as_bool() == Some(true);
    let number = |r: &CaseResult, key: &str| r.stats[key].as_u64().unwrap_or(0);
    let modules: Vec<&CaseResult> = results.iter().filter(|r| r.kind == "module").collect();
    let spec_results: Vec<&CaseResult> = results.iter().filter(|r| r.kind == "spec").collect();
    let _ = writeln!(
        out,
        "Coverage (side A):
"
    );
    let _ = writeln!(
        out,
        "- modules: {} rendered a non-empty DOM, {} changed it in an update step, {} hydrated \
         with every server element reused and no error, {} failed to load (a free name or \
         stubbed import the module needs at its top level)",
        modules.iter().filter(|r| flag(r, "rendered")).count(),
        modules.iter().filter(|r| flag(r, "updated")).count(),
        modules.iter().filter(|r| flag(r, "hydrated")).count(),
        modules.iter().filter(|r| flag(r, "loadError")).count(),
    );
    let _ = writeln!(
        out,
        "- runtime specs: {} tests ran, {} passed against the published runtime, {} `expect` \
         values compared\n",
        spec_results.iter().map(|r| number(r, "tests")).sum::<u64>(),
        spec_results
            .iter()
            .map(|r| number(r, "passed"))
            .sum::<u64>(),
        spec_results
            .iter()
            .map(|r| number(r, "expects"))
            .sum::<u64>(),
    );

    let mut notes: BTreeMap<String, usize> = BTreeMap::new();
    for result in results {
        for note in &result.notes {
            let class = note.split(':').next().unwrap_or(note).to_owned();
            *notes.entry(class).or_default() += 1;
        }
    }
    if !notes.is_empty() {
        let _ = writeln!(out, "Notes (not differences):\n");
        for (note, count) in &notes {
            let _ = writeln!(out, "- {note}: {count}");
        }
        let _ = writeln!(out);
    }

    if !different.is_empty() {
        let mut by_kind: BTreeMap<(String, String), usize> = BTreeMap::new();
        for result in &different {
            for difference in &result.differences {
                *by_kind
                    .entry((difference.scenario.clone(), difference.category.clone()))
                    .or_default() += 1;
            }
        }
        let _ = writeln!(out, "## Differences by scenario and category\n");
        let _ = writeln!(out, "| scenario | category | cases |\n| --- | --- | ---: |");
        for ((scenario, category), count) in &by_kind {
            let _ = writeln!(out, "| {scenario} | {category} | {count} |");
        }
        let _ = writeln!(out, "\n## Different cases\n");
        for result in different.iter().take(show) {
            let _ = writeln!(out, "### `{}`\n", result.key);
            if let Some(reasons) = reasons.and_then(|r| r.get(&result.key)) {
                let _ = writeln!(
                    out,
                    "Code differences: {}\n",
                    reasons.iter().cloned().collect::<Vec<_>>().join("; ")
                );
            }
            for difference in &result.differences {
                let _ = writeln!(
                    out,
                    "- {} / {}\n  - A: `{}`\n  - B: `{}`",
                    difference.scenario,
                    difference.category,
                    one_line(&difference.a),
                    one_line(&difference.b)
                );
            }
            let _ = writeln!(out);
        }
        if different.len() > show {
            let _ = writeln!(
                out,
                "… and {} more (`--tsv` lists all)\n",
                different.len() - show
            );
        }
    }
    if !crashed.is_empty() {
        let _ = writeln!(out, "## Runner crashes\n");
        for result in crashed.iter().take(show) {
            let first = result
                .crash
                .as_deref()
                .unwrap_or_default()
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned();
            let _ = writeln!(out, "- `{}`: {}", result.key, first);
        }
        let _ = writeln!(out);
    }
    if let Some(reasons) = reasons {
        let _ = writeln!(out, "## Allowlisted code differences by behaviour\n");
        let _ = writeln!(
            out,
            "Each reason of `crates/solid_diff/official-allowlist.tsv` that a code difference \
             of an input here has under `jsx/dom`, `jsx/dom-hydratable`, `jsx/ssr` or \
             `jsx/ssr-hydratable`, with how many of those inputs behave the same.\n"
        );
        let by_key: BTreeMap<&str, &CaseResult> =
            results.iter().map(|r| (r.key.as_str(), r)).collect();
        let mut by_reason: BTreeMap<&str, (usize, Vec<&CaseResult>)> = BTreeMap::new();
        for (key, set) in reasons {
            let Some(result) = by_key.get(key.as_str()) else {
                continue;
            };
            for reason in set {
                let entry = by_reason.entry(reason.as_str()).or_default();
                if result.equal() {
                    entry.0 += 1;
                } else {
                    entry.1.push(result);
                }
            }
        }
        let _ = writeln!(
            out,
            "| reason | inputs | behaviour-equal | different |\n| --- | ---: | ---: | ---: |"
        );
        for (reason, (equal, different)) in &by_reason {
            let _ = writeln!(
                out,
                "| {} | {} | {equal} | {} |",
                reason.replace('|', "\\|"),
                equal + different.len(),
                different.len()
            );
        }
        let _ = writeln!(out);
        let unexplained: Vec<&&CaseResult> = results
            .iter()
            .filter(|r| !r.equal() && !r.timed_out() && !reasons.contains_key(&r.key))
            .collect::<Vec<_>>()
            .iter()
            .map(|r| by_key.get(r.key.as_str()).expect("a result"))
            .collect();
        let _ = writeln!(
            out,
            "Different with no code difference in these modes (the entry's outputs are the same \
             in canonical form): {}\n",
            unexplained.len()
        );
        for result in &unexplained {
            let first = result.differences.first();
            let _ = writeln!(
                out,
                "- `{}`{}",
                result.key,
                first
                    .map(|d| format!(": {} / {}", d.scenario, d.category))
                    .unwrap_or_default()
            );
        }
        if !unexplained.is_empty() {
            let _ = writeln!(out);
        }
        for (reason, (_, different)) in &by_reason {
            if different.is_empty() {
                continue;
            }
            let _ = writeln!(out, "### {reason}\n");
            for result in different {
                let first = result.differences.first();
                let _ = writeln!(
                    out,
                    "- `{}`{}",
                    result.key,
                    first
                        .map(|d| format!(": {} / {}", d.scenario, d.category))
                        .or_else(|| result.crash.as_ref().map(|_| ": runner crash".to_owned()))
                        .unwrap_or_default()
                );
            }
            let _ = writeln!(out);
        }
    }
    out
}

/// Every difference: key, scenario, category, A, B.
pub fn tsv(results: &[CaseResult]) -> String {
    let mut out = String::from("key\tscenario\tcategory\ta\tb\n");
    for result in results {
        for d in &result.differences {
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}",
                result.key,
                d.scenario,
                d.category,
                one_line(&d.a),
                one_line(&d.b)
            );
        }
        if let Some(crash) = &result.crash {
            let _ = writeln!(out, "{}\t-\tcrash\t{}\t", result.key, one_line(crash));
        }
    }
    out
}

fn one_line(text: &str) -> String {
    let text = text.replace(['\n', '\t'], " ");
    if text.len() <= 300 {
        return text;
    }
    let mut end = 300;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}
