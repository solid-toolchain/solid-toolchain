//! `solid-fuzz`: generate and mutate JSX modules, and check the properties of every outcome on
//! each.
//!
//! ```sh
//! solid-fuzz [--seed <n>] [--iterations <n>] [--start <n>] [--threads <n>]
//!            [--mode gen|mutate|both] [--all-tasks] [--out <dir>] [--no-minimize]
//! solid-fuzz --seed <n> --start <i> --iterations 1 --print    # replay one input
//! solid-fuzz --fixes [--rule <id>] [--set tests,golden,fuzz,corpus,<dir>] [--seed <n>] [--start <n>]
//!            [--iterations <n>] [--threads <n>] [--minimize] [--out <dir>]
//! ```
//!
//! `--fixes` is the fix check (`solid_fuzz::fixes`, FACTS.md X): every fix the rules offer (or
//! `--rule`'s) on the rules' tests, the in-repo inputs and `--iterations` fuzzed modules keeps its
//! declared contract. Each failing fix is listed (`--minimize`: shrunk, and written to `--out`).
//!
//! Each finding (a violated property, or a panic) is shrunk and written to
//! `--out` (default `target/solid-fuzz`) as `<seed>-<index>.<ext>`, with the first difference's
//! two sides in full as `<seed>-<index>.<ext>.expected` and `.actual`. Exits 1 on any finding.

use std::process::ExitCode;

use solid_fuzz::{Config, Mode, all_tasks_or_gate, input, minimize, run, seeds};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let number = |text: String| {
        text.strip_prefix("0x")
            .map(|hex| u64::from_str_radix(hex, 16))
            .unwrap_or_else(|| text.parse())
            .expect("a number")
    };
    let seed = value("--seed").map_or(0x5eed, number);
    let start = value("--start").map_or(0, number);
    let iterations = value("--iterations").map_or(1_000, number);
    let threads = value("--threads")
        .map(|n| n.parse().expect("a thread count"))
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, usize::from));
    let mode = match value("--mode").as_deref() {
        None | Some("both") => Mode::Both,
        Some("gen") => Mode::Generate,
        Some("mutate") => Mode::Mutate,
        Some(other) => panic!("unknown mode {other:?}"),
    };
    let out = value("--out").map_or_else(
        || solid_diff::compiler_dir().join("target/solid-fuzz"),
        Into::into,
    );
    if flag("--fixes") {
        return fixes(
            value("--rule"),
            value("--set").unwrap_or_else(|| "tests,golden,fuzz".to_owned()),
            seed,
            start,
            value("--iterations").map_or(500, number),
            threads,
            flag("--minimize"),
            &out,
        );
    }
    let tasks = all_tasks_or_gate(flag("--all-tasks"));
    let seeds = seeds();

    if flag("--print") {
        for index in start..start + iterations {
            let input = input(seed, index, mode, &seeds);
            println!("// {} ({})\n{}", index, input.filename, input.source);
        }
        return ExitCode::SUCCESS;
    }

    // A panic is a finding: report it, not the default hook's backtrace.
    std::panic::set_hook(Box::new(|_| {}));
    let started = std::time::Instant::now();
    let config = Config {
        seed,
        start,
        iterations,
        threads,
        mode,
        tasks: &tasks,
        seeds: &seeds,
    };
    let (stats, findings) = run(&config);
    println!(
        "seed {seed:#x}, iterations {start}..{}: {} generated, {} mutated, {} task runs; the rebuild compiled {} to templates or components under jsx/dom and {} under jsx/ssr; {} rejected under jsx/dom; {} outputs checked, {} span comparisons; {} findings in {:.1}s",
        start + iterations,
        stats.generated,
        stats.mutated,
        stats.comparisons,
        stats.rebuilt_dom,
        stats.rebuilt_ssr,
        stats.errors_dom,
        stats.outputs_checked,
        stats.spans_compared,
        findings.len(),
        started.elapsed().as_secs_f64()
    );
    if findings.is_empty() {
        return ExitCode::SUCCESS;
    }
    std::fs::create_dir_all(&out).expect("create the output directory");
    for finding in &findings {
        let small = if flag("--no-minimize") {
            finding.input.clone()
        } else {
            minimize(finding, &tasks)
        };
        let extension = small.filename.rsplit('.').next().unwrap_or("tsx");
        let path = out.join(format!("{seed:x}-{}.{extension}", finding.index));
        std::fs::write(&path, &small.source).expect("write the finding");
        match &finding.outcome {
            Err(panic) => println!(
                "\n#{} panicked: {panic}\n  {}",
                finding.index,
                path.display()
            ),
            Ok(differences) => {
                let first = &differences[0];
                // The whole of the first difference, beside the input.
                for (side, text) in [("expected", &first.expected), ("actual", &first.actual)] {
                    std::fs::write(path.with_extension(format!("{extension}.{side}")), text)
                        .expect("write the finding");
                }
                println!(
                    "\n#{} {} [{}] ({} differences)\n  {}\n  expected: {}\n  actual:   {}",
                    finding.index,
                    first.task,
                    first.field,
                    differences.len(),
                    path.display(),
                    first.expected.lines().next().unwrap_or(""),
                    first.actual.lines().next().unwrap_or("")
                );
            }
        }
    }
    ExitCode::FAILURE
}

#[allow(clippy::too_many_arguments)]
fn fixes(
    rule: Option<String>,
    sets: String,
    seed: u64,
    start: u64,
    iterations: u64,
    threads: usize,
    minimize: bool,
    out: &std::path::Path,
) -> ExitCode {
    use solid_fuzz::fixes;
    let started = std::time::Instant::now();
    let mut cases = Vec::new();
    for set in sets.split(',') {
        match set {
            "tests" => cases.extend(fixes::rule_test_cases()),
            "golden" => cases.extend(fixes::golden_cases()),
            "fuzz" => cases.extend(fixes::fuzz_cases(seed, start, iterations)),
            "corpus" => cases.extend(fixes::corpus_cases()),
            path if std::path::Path::new(path).is_dir() => {
                cases.extend(fixes::dir_cases(std::path::Path::new(path)))
            }
            other => panic!("unknown set {other:?}"),
        }
    }
    let rules = match &rule {
        Some(id) => fixes::one_rule(id),
        None => fixes::every_rule().0,
    };
    let (stats, findings) = fixes::check(&cases, &rules, threads);
    println!(
        "{} inputs ({} invalid), fixes checked {:?}; {} ran under solid-equiv ({} rendered, {} not comparable); {} type-checked; {} failing in {:.1}s",
        stats.cases,
        stats.invalid,
        stats.fixes,
        stats.runtime.pairs,
        stats.runtime.rendered,
        stats.runtime.not_comparable,
        stats.typed,
        findings.len(),
        started.elapsed().as_secs_f64()
    );
    for pragma in &stats.pragmas {
        println!(
            "pragma: TypeScript 6 {} and TypeScript 7 {} {}",
            if pragma.ts6 {
                "checks"
            } else {
                "does not check"
            },
            if pragma.ts7 {
                "checks"
            } else {
                "does not check"
            },
            pragma.key
        );
    }
    if findings.is_empty() {
        return ExitCode::SUCCESS;
    }
    if minimize {
        std::fs::create_dir_all(out).expect("create the output directory");
    }
    for (index, finding) in findings.iter().enumerate() {
        println!(
            "\n{} on {}\n  fix: {} ({:?})\n  report: {}\n  {}",
            finding.offer.rule,
            finding.case.key,
            finding.offer.fix,
            finding.offer.contract(),
            finding.offer.diagnostic,
            finding.failure.describe().replace('\n', "\n  ")
        );
        if std::env::var_os("SOLID_FIX_SHOW").is_some() {
            println!(
                "  --- source\n{}\n  --- fixed\n{}",
                finding.case.input.source,
                finding.offer.apply(&finding.case.input.source)
            );
        }
        if minimize {
            let small = fixes::minimize(finding);
            let extension = small.input.filename.rsplit('.').next().unwrap_or("tsx");
            let path = out.join(format!("fix-{index}.{extension}"));
            std::fs::write(&path, &small.input.source).expect("write the finding");
            println!("  minimized: {}\n{}", path.display(), small.input.source);
        }
    }
    ExitCode::FAILURE
}
