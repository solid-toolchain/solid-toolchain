//! `solid-equiv`: whether two compilers' outputs of the same inputs behave the same.
//!
//! ```text
//! solid-equiv [--a <side>] [--b <side> | --official <dir>] [--set conformance,probes,corpus,pairs]
//!             [--filter <text>] [--corpus-stride <n>] [--threads <n>] [--save <dir>]
//!             [--normalize-keys] [--report <file>] [--tsv <file>] [--show <n>] [--dump]
//!             [--no-fail] [--expected <file> [--record-expected]]
//! ```
//!
//! A side is `ours`, `official:<dir>` or `saved:<dir>` (outputs an earlier `--save` run wrote of
//! its side A), with `+<option>=<value>` overrides (`ours+lowerShow=false`). Both default to
//! `ours` (an A/A run). The exit status is 1 when a case differs (unless `--no-fail`), a runner
//! crashed, or a pair case (`--set pairs`) does not differ exactly as its `expect.tsv` says.
//! With `--expected <file>` the differences must be exactly the file's (`key`, `scenario`,
//! `category` lines; cases that never finish as `key - never-finished`); `--record-expected`
//! writes it.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use solid_equiv::report::{self, Reasons};
use solid_equiv::{Backend, Config, Mode, Set, cases, pairs, run};

struct Args {
    a: String,
    b: String,
    sets: Vec<Set>,
    filter: Option<String>,
    corpus_stride: usize,
    threads: usize,
    save: Option<PathBuf>,
    normalize_keys: bool,
    report: Option<PathBuf>,
    tsv: Option<PathBuf>,
    show: usize,
    dump: bool,
    no_fail: bool,
    expected: Option<PathBuf>,
    record_expected: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        a: "ours".into(),
        b: "ours".into(),
        sets: vec![Set::Conformance, Set::Probes],
        filter: None,
        corpus_stride: 1,
        // Four workers (CI's count): each is a Node process with its own esbuild service, and
        // several runs often share the machine. `SOLID_EQUIV_THREADS` overrides any count.
        threads: std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(4),
        save: None,
        normalize_keys: false,
        report: None,
        tsv: None,
        show: 40,
        dump: false,
        no_fail: false,
        expected: None,
        record_expected: false,
    };
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        let mut value = || iter.next().ok_or_else(|| format!("{arg} takes a value"));
        match arg.as_str() {
            "--a" => args.a = value()?,
            "--b" => args.b = value()?,
            "--official" => args.b = format!("official:{}", value()?),
            "--set" => {
                args.sets = value()?
                    .split(',')
                    .map(|name| Set::parse(name).ok_or_else(|| format!("unknown set {name:?}")))
                    .collect::<Result<_, _>>()?;
            }
            "--filter" => args.filter = Some(value()?),
            "--corpus-stride" => {
                args.corpus_stride = value()?
                    .parse()
                    .map_err(|e| format!("--corpus-stride: {e}"))?
            }
            "--threads" => {
                args.threads = value()?.parse().map_err(|e| format!("--threads: {e}"))?
            }
            "--save" => args.save = Some(PathBuf::from(value()?)),
            "--normalize-keys" => args.normalize_keys = true,
            "--report" => args.report = Some(PathBuf::from(value()?)),
            "--tsv" => args.tsv = Some(PathBuf::from(value()?)),
            "--show" => args.show = value()?.parse().map_err(|e| format!("--show: {e}"))?,
            "--dump" => args.dump = true,
            "--no-fail" => args.no_fail = true,
            "--expected" => args.expected = Some(PathBuf::from(value()?)),
            "--record-expected" => args.record_expected = true,
            "-h" | "--help" => {
                return Err(include_str!("main.rs")
                    .lines()
                    .take_while(|line| line.starts_with("//!"))
                    .map(|line| line.trim_start_matches("//!").trim_start_matches(' '))
                    .collect::<Vec<_>>()
                    .join("\n"));
            }
            other => return Err(format!("unknown argument {other:?} (--help)")),
        }
    }
    Ok(args)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    let (a, b) = match (Backend::parse(&args.a), Backend::parse(&args.b)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let cases = cases(&args.sets, args.filter.as_deref(), args.corpus_stride);
    eprintln!(
        "solid-equiv: A = {}, B = {}, {} cases, {} workers",
        a.label,
        b.label,
        cases.len(),
        solid_equiv::worker_count(args.threads)
    );
    let started = Instant::now();
    let config = Config {
        a: &a,
        b: &b,
        threads: args.threads,
        save_a: args.save.clone(),
        normalize_keys: args.normalize_keys,
        fix_check: None,
        dump: args.dump,
        progress: true,
    };
    let results = run(&cases, &config);
    let seconds = started.elapsed().as_secs_f64();

    // Against the official compiler (and this one unchanged on the other side): which allowlist
    // reasons each input's code differences have, in the modes the runs used.
    let reasons: Option<Reasons> = match (a.official(), b.official()) {
        (None, Some(official)) if a.is_plain_ours() => {
            Some(allowlist_reasons(official, &cases, args.threads))
        }
        (Some(official), None) if b.is_plain_ours() => {
            Some(allowlist_reasons(official, &cases, args.threads))
        }
        _ => None,
    };

    let pair_keys: BTreeSet<String> = pairs::discover().into_iter().map(|p| p.case.key).collect();
    let (pair_results, input_results): (Vec<_>, Vec<_>) = results
        .iter()
        .cloned()
        .partition(|r| pair_keys.contains(&r.key));

    let header = format!("A = {}, B = {}", a.label, b.label);
    let mut text = report::markdown(
        &header,
        &input_results,
        seconds,
        reasons.as_ref(),
        args.show,
    );
    let mut failed = input_results.iter().any(|r| r.crashed());
    match &args.expected {
        // The known differences, exactly: a new one fails, and so does a listed one that is gone.
        Some(path) if args.record_expected => {
            std::fs::write(path, expected::render(&input_results)).expect("write --expected");
            eprintln!("solid-equiv: recorded {}", path.display());
        }
        Some(path) => {
            let listed = std::fs::read_to_string(path).unwrap_or_default();
            let (new, gone) = expected::check(&listed, &input_results);
            text.push_str(&expected::report(path, &new, &gone));
            failed |= !new.is_empty() || !gone.is_empty();
        }
        None => failed |= !args.no_fail && input_results.iter().any(|r| !r.differences.is_empty()),
    }

    if !pair_results.is_empty() {
        text.push_str("## Pairs\n\n| pair | expected | found | |\n| --- | --- | --- | --- |\n");
        for pair in pairs::discover() {
            let Some(result) = pair_results.iter().find(|r| r.key == pair.case.key) else {
                continue;
            };
            let mut found: Vec<(String, String)> = result
                .differences
                .iter()
                .map(|d| (d.scenario.clone(), d.category.clone()))
                .collect();
            found.sort();
            found.dedup();
            let ok = result.crash.is_none() && found == pair.expected;
            failed |= !ok;
            let show = |list: &[(String, String)]| {
                if list.is_empty() {
                    "equal".to_owned()
                } else {
                    list.iter()
                        .map(|(s, c)| format!("{s} / {c}"))
                        .collect::<Vec<_>>()
                        .join("<br>")
                }
            };
            text.push_str(&format!(
                "| `{}` | {} | {} | {} |\n",
                pair.case.key,
                show(&pair.expected),
                result.crash.as_ref().map_or_else(
                    || show(&found),
                    |c| format!("crash: {}", c.lines().next().unwrap_or_default())
                ),
                if ok { "ok" } else { "**MISMATCH**" }
            ));
        }
        text.push('\n');
    }

    if args.dump {
        for result in &results {
            if let Some(logs) = &result.logs {
                text.push_str(&format!("## Logs: `{}`\n\n```\n", result.key));
                for (run, entries) in logs.as_object().into_iter().flatten() {
                    text.push_str(&format!("== {run}\n"));
                    for entry in entries.as_array().into_iter().flatten() {
                        text.push_str(entry.as_str().unwrap_or_default());
                        text.push('\n');
                    }
                }
                text.push_str("```\n\n");
            }
        }
    }

    match &args.report {
        Some(path) => std::fs::write(path, &text).expect("write the report"),
        None => print!("{text}"),
    }
    if let Some(path) = &args.tsv {
        std::fs::write(path, report::tsv(&results)).expect("write the TSV");
    }
    let different = input_results
        .iter()
        .filter(|r| !r.differences.is_empty())
        .count();
    eprintln!(
        "solid-equiv: {} cases, {} different, {} crashed, {seconds:.1} s",
        input_results.len(),
        different,
        input_results.iter().filter(|r| r.crashed()).count()
    );
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

mod expected {
    use std::collections::BTreeSet;
    use std::path::Path;

    use solid_equiv::CaseResult;

    fn lines(results: &[CaseResult]) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for result in results {
            for d in &result.differences {
                out.insert(format!("{}\t{}\t{}", result.key, d.scenario, d.category));
            }
            if result.timed_out() {
                out.insert(format!("{}\t-\tnever-finished", result.key));
            }
        }
        out
    }

    pub fn render(results: &[CaseResult]) -> String {
        let mut text = String::from(
            "# The known differences of a solid-equiv run (crates/solid_equiv/README.md): key, \
             scenario, category.\n# Recorded with --record-expected; checked exactly with \
             --expected.\n",
        );
        for line in lines(results) {
            text.push_str(&line);
            text.push('\n');
        }
        text
    }

    /// (differences not listed, listed differences not found)
    pub fn check(listed: &str, results: &[CaseResult]) -> (Vec<String>, Vec<String>) {
        let listed: BTreeSet<String> = listed
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect();
        let found = lines(results);
        (
            found.difference(&listed).cloned().collect(),
            listed.difference(&found).cloned().collect(),
        )
    }

    pub fn report(path: &Path, new: &[String], gone: &[String]) -> String {
        let mut text = format!("## Against `{}`\n\n", path.display());
        if new.is_empty() && gone.is_empty() {
            text.push_str("Exactly the listed differences.\n\n");
            return text;
        }
        for (title, list) in [
            ("Not listed (new)", new),
            ("Listed, not found (gone)", gone),
        ] {
            if list.is_empty() {
                continue;
            }
            text.push_str(&format!("{title}: {}\n\n", list.len()));
            for line in list {
                text.push_str(&format!("- `{}`\n", line.replace('\t', " / ")));
            }
            text.push('\n');
        }
        text
    }
}

fn allowlist_reasons(
    official: &solid_diff::Official,
    cases: &[solid_equiv::CaseInput],
    threads: usize,
) -> Reasons {
    let allowlist = solid_diff::compare::read_allowlist(
        &solid_diff::compiler_dir().join("crates/solid_diff/official-allowlist.tsv"),
    );
    let names: Vec<&str> = Mode::ALL.iter().map(|m| m.task()).collect();
    let tasks: Vec<_> = solid_diff::all_tasks()
        .into_iter()
        .filter(|task| names.contains(&task.name.as_str()))
        .collect();
    let inputs: Vec<_> = cases
        .iter()
        .filter(|c| c.variants.is_none())
        .map(|c| c.entry.clone())
        .collect();
    let comparison = solid_diff::compare::compare(official, &inputs, &tasks, &allowlist, threads);
    let mut reasons = Reasons::new();
    for divergence in comparison.divergences {
        reasons.entry(divergence.path).or_default().insert(
            divergence
                .reason
                .unwrap_or_else(|| "NEW (not allowlisted)".to_owned()),
        );
    }
    reasons
}
