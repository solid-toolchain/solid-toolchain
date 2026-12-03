//! Crash parity (FACTS2 Z, debt 8): every rule on, a host survives every module it survives with
//! no rule, on a 2 MB thread (Rust's default for a spawned thread) and on an 8 MB one (the main
//! thread's on Linux and macOS, and `solid_project::parallel_map`'s workers'), for every nesting
//! shape of the catalog (`solid_scaling::shapes`). The rules and the facts they read (the render
//! facts, the constants, the call graph) walk the module again; past
//! `solid_check::depth::MAX_PLANNED_DEPTH` those facts answer nothing, so the deepest module a
//! run survives is the parser's and the analysis's, rules on or off.
//!
//! Two hosts: the project store (`solid_project::Project`: the CLI's and the LSP's path, the
//! module summary and the cross-module rules included, the render facts planned on first use)
//! and `check` (the compile's analysis and plans, then the rules: the binding's `check`). For
//! each shape, thread and host, the deepest nesting the host survives with no rule is bisected
//! (each probe a child process: an overflow aborts it), then the host with every rule runs at
//! 1.0×, 0.9× and 0.5× of it, wherever the host with no rule survives there too.
//!
//! Release only (`cargo test -p solid_scaling --release`): the limits are the shipped build's.

use std::process::Command;

use solid_compile::check::{CheckOptions, recommended};
use solid_project::{Checks, Project, RelativeResolver};
use solid_scaling::shapes::{self, Pattern, Shape};
use solid_scaling::workloads::Workload;

/// The child's request: `host shape-index depth stack rules`, space-separated.
const CHILD: &str = "SOLID_CRASH_PARITY_CHILD";

const STACKS: [usize; 2] = [2 << 20, 8 << 20];

const HOSTS: [&str; 2] = ["project", "compile"];

fn nesting() -> Vec<Shape> {
    shapes::all()
        .into_iter()
        .filter(|shape| shape.pattern() == Pattern::Nesting)
        .collect()
}

/// Runs `host` on `source`, every rule on or none: what a child does.
fn run(host: &str, source: &str, on: bool) {
    match host {
        "project" => {
            let checks = if on {
                Checks::default()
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
        "compile" => {
            let built_ins = solid_compile::default_built_ins();
            let transform = Workload::Dom.transform_options(&built_ins);
            let rules = if on { recommended() } else { Vec::new() };
            let checked = solid_compile::check(source, &CheckOptions::new(&transform, &rules));
            std::hint::black_box(checked.map(|diagnostics| diagnostics.len()).ok());
        }
        _ => unreachable!("{host}"),
    }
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
    std::thread::Builder::new()
        .stack_size(stack.parse().unwrap())
        .spawn(move || run(&host, &source, on))
        .unwrap()
        .join()
        .unwrap();
}

/// Whether `host` survives the shape at `depth` on a thread of `stack` bytes, rules `on` or not.
fn survives(host: &str, shape: usize, depth: usize, stack: usize, on: bool) -> bool {
    let rules = if on { "on" } else { "off" };
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "crash_parity_child",
            "--test-threads=1",
            "--quiet",
        ])
        .env(CHILD, format!("{host} {shape} {depth} {stack} {rules}"))
        .output()
        .expect("the child runs")
        .status
        .success()
}

/// The deepest nesting (within 5%) at which `host` survives the shape with no rule: doubling,
/// then bisecting. `None` when it survives up to the cap.
fn limit(host: &str, shape: usize, stack: usize) -> Option<usize> {
    const CAP: usize = 1 << 17;
    let mut low = 16;
    if !survives(host, shape, low, stack, false) {
        return Some(0);
    }
    let mut high = low * 2;
    while survives(host, shape, high, stack, false) {
        low = high;
        high *= 2;
        if high > CAP {
            return None;
        }
    }
    while (high - low) * 20 > low {
        let middle = low + (high - low) / 2;
        if survives(host, shape, middle, stack, false) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(low)
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "release only: cargo test -p solid_scaling --release"
)]
fn every_rule_survives_every_module_no_rule_survives() {
    if std::env::var(CHILD).is_ok() {
        return;
    }
    let shapes = nesting();
    let count = shapes.len();
    let cases: Vec<(&str, usize, usize)> = HOSTS
        .iter()
        .flat_map(|&host| {
            STACKS
                .iter()
                .flat_map(move |&stack| (0..count).map(move |shape| (host, shape, stack)))
        })
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, |threads| threads.get());
    let failures: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut failures = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&(host, shape, stack)) = cases.get(index) else {
                            break;
                        };
                        let name = shapes[shape].name();
                        let Some(limit) = limit(host, shape, stack) else {
                            eprintln!("crash parity: {host}, {name}, {stack}: no overflow");
                            continue;
                        };
                        eprintln!("crash parity: {host}, {name}, {stack}: {limit}");
                        for depth in [limit, limit * 9 / 10, limit / 2] {
                            if depth > 0
                                && survives(host, shape, depth, stack, false)
                                && !survives(host, shape, depth, stack, true)
                            {
                                failures.push(format!(
                                    "{host}, {name} at {depth} on {stack} bytes (no rule survives to {limit})"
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
        "every rule overflows where no rule does:\n{}",
        failures.join("\n")
    );
}
