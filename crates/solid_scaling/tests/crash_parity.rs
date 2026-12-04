//! Crash parity (FACTS2 Z, debt 8): every rule on, a host survives every module it survives with
//! no rule, on a 2 MB thread (Rust's default for a spawned thread) and on an 8 MB one (the main
//! thread's on Linux and macOS, and `solid_project::parallel_map`'s workers'), for the nesting
//! shapes of the catalog (`solid_scaling::shapes`). The rules and the facts they read (the render
//! facts, the constants, the call graph) walk the module again; past
//! `solid_check::depth::MAX_PLANNED_DEPTH` those facts answer nothing, so the deepest module a
//! run survives is the parser's and the analysis's, rules on or off.
//!
//! "Every rule" is the shipped rules and [`RenderProbe`], a rule that reads the render facts
//! (`CheckCx::try_render`, then each element's facts in every mode): no shipped rule reads them
//! yet, and a module planned on a rule's first use is a recursion of its own. A child with the
//! rules on that never reached the probe fails the test (the fixture would prove nothing).
//!
//! Three hosts, each in processes of its own, with its own limit and its own probe count (so the
//! less stack-tolerant one cannot set the other's search limit, nor one's probe stand for the
//! other's): the project store (`solid_project::Project`: the CLI's and the LSP's path, the
//! module summary and the cross-module rules included, the render facts planned on first use),
//! `check` (`solid_compile::check`, the binding's `check()`) and `transform`
//! (`transform_with_checks`, the binding's `transform({ checks })`). For each shape, thread and
//! host, the deepest nesting the host survives with no rule is bisected (each probe a child
//! process: an overflow aborts it), then the host with every rule runs at 1.0×, 0.9× and 0.5× of
//! it (at the search's cap when no rule overflows below it). A fourth, `agree`, runs both
//! compile entry points on the 8 MB thread and requires the same rule diagnostics from each,
//! searched and probed the same way (its limit is the lower of the two, which only it uses).
//!
//! Per pull request, one shape per construct (`subset`), its context rotated by
//! `SOLID_CRASH_PARITY_SEED` (CI passes the head commit's hash): every nesting shape is run
//! across pull requests at the same per-PR cost, and a run is reproduced with the same seed
//! (the chosen shapes are printed). `SOLID_CRASH_PARITY=full` runs every nesting shape (the
//! weekly instruction workflow does).
//!
//! The entry points a user runs never abort (#54): `solid-check` (`solid_check_cli::main_with`,
//! `--no-types`, one file) and the binding's `transform` and `check` (`solidjs_compiler::compile`
//! and `check`, what the napi exports run), each in a child process on a 2 MB and an 8 MB thread
//! (Node's main thread and the CLI's are 8 MB), on a thread `std::thread::spawn` makes, on a
//! rayon worker and on the test harness's thread, at 2k, 4k, 8k and 16k levels of the same nesting
//! shapes: the child exits (a compile error is a clean answer; the CLI must report its one
//! file), never by a signal. Every call that works on a module runs on a stack sized for its
//! length (`solid_kernel::stack`), so how deep the calling thread's stack is does not matter.
//!
//! The plain release build, without `count-work` (the limits are the shipped build's; the
//! coverage build's are lower, and the hand counter changes frames):
//! `cargo test -p solid_scaling --release --no-default-features --test crash_parity`.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use oxc_ast::ast::JSXElement;
use solid_check::{Check, CheckCx, RuleSetting, Visits};
use solid_compile::Severity;
use solid_compile::check::{CheckOptions, recommended};
use solid_plan::effective::Mode;
use solid_project::{Checks, Project, RelativeResolver};
use solid_scaling::shapes::{self, Pattern, Shape};
use solid_scaling::workloads::Workload;

/// The child's request: `host shape-index depth stack rules`, space-separated.
const CHILD: &str = "SOLID_CRASH_PARITY_CHILD";

const STACKS: [usize; 2] = [2 << 20, 8 << 20];

const HOSTS: [&str; 4] = ["project", "check", "transform", "agree"];

/// The entry points of [`no_entry_point_aborts`], the depths they run at, and the threads they
/// run on: a thread of 2 MB and one of 8 MB (the main thread's, `parallel_map`'s workers'), one
/// `std::thread::spawn` makes (Rust's default, 2 MiB or `RUST_MIN_STACK`), a rayon worker, and
/// the test harness's own thread (libtest's, or nextest's process's).
const ENTRIES: [&str; 2] = ["cli", "binding"];
const ENTRY_THREADS: [&str; 5] = ["2097152", "8388608", "default", "rayon", "test"];
const ENTRY_DEPTHS: [usize; 4] = [2_000, 4_000, 8_000, 16_000];

/// The search's cap: a host that survives this deep with no rule is run there with every rule.
/// Since every call working on a module runs on a stack sized for it (#54), every host reaches
/// it, so it bounds the run's time. Not its memory any more: a compile's output was quadratic in
/// nesting (every line indented once per level, 7.5 GB for 32k nested `<Show>`s) until #143
/// bounded the printer's indentation; the full run peaks at 459 MB here. The time: oxc's
/// semantic analysis is quadratic in nested callbacks (#54's first half), so the full run
/// (`SOLID_CRASH_PARITY=full`, all 193 nesting shapes, 14 cores) costs 771 CPU-seconds at 16k,
/// 1,775 at 32k, 8,175 at 64k and 42,606 at 128k. 32k is the deepest that leaves the weekly
/// run (4 vCPU, beside the whole catalog by instructions, 60 minutes) and the per-PR rotation
/// their room; every host passes at 128k too.
const CAP: usize = 1 << 15;

/// A child's exit statuses besides success and an abort: the fixture never reached the render
/// probe; `check()` and `transform({ checks })` disagree.
const UNPROBED: i32 = 3;
const DISAGREE: i32 = 4;

/// How many times [`RenderProbe`] read the render facts in this process.
static PROBED: AtomicUsize = AtomicUsize::new(0);

/// A rule that reads the render facts as a render-fact rule does: `try_render` (planning the
/// module on first use), then, at each JSX element, its facts in every output mode.
struct RenderProbe;

const MODES: [Mode; 5] = [
    Mode::Dom,
    Mode::DomHydratable,
    Mode::Ssr,
    Mode::SsrHydratable,
    Mode::Universal,
];

impl Check for RenderProbe {
    fn rule(&self) -> &'static str {
        "crash-parity-render-probe"
    }

    fn description(&self) -> &'static str {
        "Reads the render facts (crash parity's fixture)."
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        PROBED.fetch_add(1, Ordering::Relaxed);
        std::hint::black_box(cx.try_render().is_ok());
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        if let Ok(render) = cx.try_render() {
            for mode in MODES {
                std::hint::black_box(render.effective(element.node_id(), mode));
                std::hint::black_box(render.in_root_tree(element.node_id(), mode));
                std::hint::black_box(render.verdicts(element.node_id(), mode).len());
            }
        }
    }
}

static RENDER_PROBE: RenderProbe = RenderProbe;

/// Every rule: the recommended set and the render probe.
fn every_rule() -> Vec<RuleSetting> {
    let mut rules = recommended();
    rules.push(RuleSetting::new(&RENDER_PROBE, Severity::Warning));
    rules
}

fn nesting() -> Vec<Shape> {
    shapes::all()
        .into_iter()
        .filter(|shape| shape.pattern() == Pattern::Nesting)
        .collect()
}

/// The shapes a pull request runs (the indices into [`nesting`]): every construct once, in the
/// context the seed picks for it, and `nesting/elements@element` (where a render-fact recursion
/// first showed). All of them with `SOLID_CRASH_PARITY=full`.
fn subset(shapes: &[Shape]) -> Vec<usize> {
    if std::env::var("SOLID_CRASH_PARITY").is_ok_and(|value| value == "full") {
        return (0..shapes.len()).collect();
    }
    rotated(shapes, seed())
}

/// `SOLID_CRASH_PARITY_SEED`: a commit hash (its first 16 hex digits) or a number; 0 without it
/// (each construct's first context).
fn seed() -> u64 {
    let Ok(value) = std::env::var("SOLID_CRASH_PARITY_SEED") else {
        return 0;
    };
    let value = value.trim();
    value
        .parse()
        .ok()
        .or_else(|| u64::from_str_radix(&value[..value.len().min(16)], 16).ok())
        .unwrap_or_else(|| panic!("SOLID_CRASH_PARITY_SEED: not a hash or a number: {value}"))
}

/// Construct `c` (in catalog order) runs in its context `(seed + c) mod k` of its `k`.
fn rotated(shapes: &[Shape], seed: u64) -> Vec<usize> {
    let mut constructs: Vec<(String, Vec<usize>)> = Vec::new();
    for (at, shape) in shapes.iter().enumerate() {
        let name = shape.name();
        let construct = name.split('@').next().unwrap_or_default();
        match constructs.last_mut() {
            Some((last, contexts)) if last == construct => contexts.push(at),
            _ => constructs.push((construct.to_owned(), vec![at])),
        }
    }
    let always = shapes
        .iter()
        .position(|shape| shape.name() == "nesting/elements@element");
    let mut chosen: Vec<usize> = constructs
        .iter()
        .enumerate()
        .map(|(c, (_, contexts))| {
            contexts[((seed % contexts.len() as u64) as usize + c) % contexts.len()]
        })
        .chain(always)
        .collect();
    chosen.sort_unstable();
    chosen.dedup();
    chosen
}

#[test]
fn the_rotation_covers_every_shape_at_the_same_cost() {
    let shapes = nesting();
    let constructs = shapes
        .iter()
        .map(|shape| {
            shape
                .name()
                .split('@')
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let most = shapes
        .iter()
        .map(|shape| {
            shape
                .name()
                .split('@')
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .fold(
            std::collections::HashMap::<String, u64>::new(),
            |mut counts, construct| {
                *counts.entry(construct).or_default() += 1;
                counts
            },
        )
        .into_values()
        .max()
        .unwrap_or(1);
    let mut covered = std::collections::HashSet::new();
    for seed in 0..most {
        let chosen = rotated(&shapes, seed);
        // One shape per construct, and the one always run: the same cost whatever the seed.
        assert!(
            (constructs..=constructs + 1).contains(&chosen.len()),
            "{}",
            chosen.len()
        );
        covered.extend(chosen);
    }
    // As many consecutive seeds as the most contexts any construct has run every shape.
    assert_eq!(covered.len(), shapes.len());
}

/// Runs `host` on `source`, every rule on or none: what a child does. The exit status when the
/// child must fail without aborting ([`UNPROBED`], [`DISAGREE`]).
fn run(host: &str, source: &str, on: bool) -> Option<i32> {
    match host {
        "project" => {
            let checks = if on {
                let mut checks = Checks::default();
                checks
                    .rules
                    .push(RuleSetting::new(&RENDER_PROBE, Severity::Warning));
                checks
            } else {
                Checks {
                    rules: Vec::new(),
                    project_rules: Vec::new(),
                    ..Checks::default()
                }
            };
            let mut project = Project::with_checks(RelativeResolver::default(), checks);
            project.update("/src/input.tsx", source);
            let file = project.graph().file("/src/input.tsx").expect("updated");
            std::hint::black_box(project.diagnostics(file).len());
        }
        "check" | "transform" => {
            let built_ins = solid_compile::default_built_ins();
            let transform = Workload::Dom.transform_options(&built_ins);
            let rules = if on { every_rule() } else { Vec::new() };
            if host == "check" {
                let checked = solid_compile::check(source, &CheckOptions::new(&transform, &rules));
                std::hint::black_box(checked.is_ok());
            } else {
                let transformed =
                    solid_compile::transform_with_checks(source, &transform, None, &rules);
                std::hint::black_box(transformed.is_ok());
            }
        }
        "agree" => {
            let built_ins = solid_compile::default_built_ins();
            let transform = Workload::Dom.transform_options(&built_ins);
            let rules = if on { every_rule() } else { Vec::new() };
            let checked = solid_compile::check(source, &CheckOptions::new(&transform, &rules));
            let transformed =
                solid_compile::transform_with_checks(source, &transform, None, &rules);
            // `check()` = `transform({ checks })`: the same rule diagnostics, whenever both
            // return a module.
            if let (Ok(checked), Ok(transformed)) = (&checked, &transformed) {
                let codes: Vec<String> = rules
                    .iter()
                    .map(|setting| format!("solid/{}", setting.check.rule()))
                    .collect();
                let rules_of = |diagnostics: &[solid_compile::Diagnostic]| {
                    diagnostics
                        .iter()
                        .filter(|diagnostic| codes.iter().any(|code| code == diagnostic.code))
                        .cloned()
                        .collect::<Vec<_>>()
                };
                if rules_of(checked) != rules_of(&transformed.diagnostics) {
                    eprintln!(
                        "check() and transform({{ checks }}) disagree:\n{checked:#?}\n{:#?}",
                        transformed.diagnostics
                    );
                    return Some(DISAGREE);
                }
            }
        }
        _ => unreachable!("{host}"),
    }
    (on && PROBED.load(Ordering::Relaxed) == 0).then_some(UNPROBED)
}

/// The child: runs the request in [`CHILD`] on a thread of the requested stack. An overflow
/// aborts the process; the parent reads its exit status. Without the request, nothing.
#[test]
fn crash_parity_child() {
    let Ok(request) = std::env::var(CHILD) else {
        return;
    };
    let parts: Vec<&str> = request.split(' ').collect();
    let [host, shape, depth, stack, rules] = parts[..] else {
        panic!("{request}");
    };
    let host = host.to_owned();
    let source = nesting()[shape.parse::<usize>().unwrap()].source(depth.parse().unwrap());
    let on = rules == "on";
    let work = move || {
        if ENTRIES.contains(&host.as_str()) {
            entry(&host, &source);
            return None;
        }
        run(&host, &source, on)
    };
    let status = match stack {
        "default" => std::thread::spawn(work).join().unwrap(),
        "rayon" => rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap()
            .install(work),
        "test" => work(),
        size => std::thread::Builder::new()
            .stack_size(size.parse().unwrap())
            .spawn(work)
            .unwrap()
            .join()
            .unwrap(),
    };
    if let Some(status) = status {
        std::process::exit(status);
    }
}

/// Runs an entry point of [`ENTRIES`] on `source`, as a user does: `solid-check --no-types` on
/// a directory holding it as its one file (its report on stdout, which the parent reads), or the
/// binding's compile and check (every rule).
fn entry(host: &str, source: &str) {
    match host {
        "cli" => {
            let root = std::env::temp_dir().join(format!(
                "solid-crash-parity-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            std::fs::create_dir_all(root.join("src")).unwrap();
            std::fs::write(root.join("src/input.tsx"), source).unwrap();
            // Its exit status is 0 or 1 (diagnostics): the report says it checked the file.
            let _exit = solid_check_cli::main_with(
                ["--no-types", "--no-cache", root.to_str().unwrap()].map(str::to_owned),
            );
            let _ = std::fs::remove_dir_all(&root);
        }
        "binding" => {
            let compile = solidjs_compiler::CompileOptions {
                filename: Some("input.tsx".to_owned()),
                ..Default::default()
            };
            let compiled = solidjs_compiler::compile(source, &compile);
            let checked = solidjs_compiler::check(
                source,
                &solidjs_compiler::CheckOptions {
                    compile,
                    rules: None,
                },
            );
            println!(
                "binding: compile {}, check {}",
                if compiled.is_ok() { "ok" } else { "error" },
                if checked.is_ok() { "ok" } else { "error" }
            );
        }
        _ => unreachable!("{host}"),
    }
}

/// Runs the entry point `host` on the shape at `depth` on the thread `stack`
/// ([`ENTRY_THREADS`]), in a child process: `Err` when the child aborted (an overflow: a signal,
/// no exit status) or did not answer.
fn run_entry(host: &str, shape: usize, depth: usize, stack: &str) -> Result<(), String> {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "crash_parity_child",
            "--test-threads=1",
            "--nocapture",
            "--quiet",
        ])
        .env(CHILD, format!("{host} {shape} {depth} {stack} on"))
        .output()
        .expect("the child runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    match output.status.code() {
        None => Err(format!("aborted ({})", output.status)),
        // The CLI exits 0 or 1 (diagnostics found) having reported its one file.
        Some(0 | 1) if host == "cli" && stdout.contains(" of 1 files") => Ok(()),
        Some(0) if host == "binding" && stdout.contains("binding: compile ") => Ok(()),
        Some(code) => Err(format!(
            "exited {code} without its answer:\n{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        )),
    }
}

/// No entry point a user runs aborts on any nesting shape at 2k, 4k, 8k or 16k levels, on a
/// thread of [`ENTRY_THREADS`] (#54): each finishes, with its answer or a compile error.
#[test]
#[cfg_attr(
    any(debug_assertions, feature = "count-work", solid_scaling),
    ignore = "the plain release build: cargo test -p solid_scaling --release --no-default-features --test crash_parity"
)]
fn no_entry_point_aborts() {
    if std::env::var(CHILD).is_ok() {
        return;
    }
    let shapes = nesting();
    let chosen = subset(&shapes);
    let cases: Vec<(&str, usize, usize, &str)> = ENTRIES
        .iter()
        .flat_map(|&host| {
            let chosen = &chosen;
            ENTRY_THREADS.iter().flat_map(move |&stack| {
                chosen.iter().flat_map(move |&shape| {
                    ENTRY_DEPTHS
                        .iter()
                        .map(move |&depth| (host, shape, depth, stack))
                })
            })
        })
        .collect();
    eprintln!(
        "entry points: {} of {} nesting shapes, {} cases",
        chosen.len(),
        shapes.len(),
        cases.len()
    );
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, |threads| threads.get());
    let failures: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut failures = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(host, shape, depth, stack)) = cases.get(index) else {
                            break;
                        };
                        if let Err(why) = run_entry(host, shape, depth, stack) {
                            failures.push(format!(
                                "{host}, {} at {depth} on the {stack} thread: {why}",
                                shapes[shape].name()
                            ));
                        }
                    }
                    failures
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    assert!(
        failures.is_empty(),
        "entry points:\n{}",
        failures.join("\n")
    );
}

/// How a child ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum End {
    Survived,
    /// An overflow (or any other abort).
    Crashed,
    Unprobed,
    Disagree,
}

/// Runs `host` on the shape at `depth` on a thread of `stack` bytes, rules `on` or not.
fn probe(host: &str, shape: usize, depth: usize, stack: usize, on: bool) -> End {
    let rules = if on { "on" } else { "off" };
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "crash_parity_child",
            "--test-threads=1",
            "--quiet",
        ])
        .env(CHILD, format!("{host} {shape} {depth} {stack} {rules}"))
        .output()
        .expect("the child runs")
        .status;
    match status.code() {
        Some(0) => End::Survived,
        Some(UNPROBED) => End::Unprobed,
        Some(DISAGREE) => End::Disagree,
        _ => End::Crashed,
    }
}

fn survives(host: &str, shape: usize, depth: usize, stack: usize) -> bool {
    probe(host, shape, depth, stack, false) == End::Survived
}

/// The deepest nesting (within 5%) at which `host` survives the shape with no rule: doubling,
/// then bisecting; [`CAP`] when it survives up to it. `Err` when it does not survive the shallow
/// start (16 levels): the shape or the host is broken, which fails the test.
fn limit(host: &str, shape: usize, stack: usize) -> Result<usize, String> {
    let mut low = 16;
    if !survives(host, shape, low, stack) {
        return Err(format!("no rule, it does not survive {low} levels"));
    }
    let mut high = low * 2;
    while survives(host, shape, high, stack) {
        low = high;
        high *= 2;
        if high > CAP {
            return Ok(CAP);
        }
    }
    while (high - low) * 20 > low {
        let middle = low + (high - low) / 2;
        if survives(host, shape, middle, stack) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Ok(low)
}

#[test]
#[cfg_attr(
    any(debug_assertions, feature = "count-work", solid_scaling),
    ignore = "the plain release build: cargo test -p solid_scaling --release --no-default-features --test crash_parity"
)]
fn every_rule_survives_every_module_no_rule_survives() {
    if std::env::var(CHILD).is_ok() {
        return;
    }
    let shapes = nesting();
    let chosen = subset(&shapes);
    eprintln!(
        "crash parity on {} of {} nesting shapes (seed {}): {}",
        chosen.len(),
        shapes.len(),
        seed(),
        chosen
            .iter()
            .map(|&at| shapes[at].name())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let cases: Vec<(&str, usize, usize)> = HOSTS
        .iter()
        .flat_map(|&host| {
            let chosen = &chosen;
            STACKS
                .iter()
                // Agreement is not a depth question: one thread size.
                .filter(move |&&stack| host != "agree" || stack == STACKS[1])
                .flat_map(move |&stack| chosen.iter().map(move |&shape| (host, shape, stack)))
        })
        .collect();
    eprintln!(
        "crash parity: {} of {} nesting shapes, {} cases (SOLID_CRASH_PARITY=full: every shape)",
        chosen.len(),
        shapes.len(),
        cases.len()
    );
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, |threads| threads.get());
    let failures: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut failures = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(host, shape, stack)) = cases.get(index) else {
                            break;
                        };
                        let name = shapes[shape].name();
                        let limit = match limit(host, shape, stack) {
                            Ok(limit) => limit,
                            Err(why) => {
                                failures.push(format!("{host}, {name} on {stack} bytes: {why}"));
                                continue;
                            }
                        };
                        for depth in [limit, limit * 9 / 10, limit / 2] {
                            // The rules off survive there (the bisection's lower bound, and
                            // below it); checked again only to confirm a failure.
                            let end = probe(host, shape, depth, stack, true);
                            let failure = match end {
                                End::Survived => None,
                                End::Unprobed => Some("never reached the render probe"),
                                End::Disagree => {
                                    Some("check() and transform({ checks }) disagree")
                                }
                                End::Crashed if survives(host, shape, depth, stack) => {
                                    Some("every rule overflows where no rule does")
                                }
                                End::Crashed => None,
                            };
                            if let Some(failure) = failure {
                                failures.push(format!(
                                    "{host}, {name} at {depth} on {stack} bytes (no rule survives to {limit}): {failure}"
                                ));
                            }
                        }
                    }
                    failures
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    assert!(
        failures.is_empty(),
        "crash parity:\n{}",
        failures.join("\n")
    );
}
