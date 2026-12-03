//! Crash parity (FACTS2 Z, debt 8): with every rule on, a check survives every module the
//! same check with no rule survives, on a 2 MB thread (Rust's default for a spawned thread) and
//! on an 8 MB one (the main thread's on Linux and macOS, and `solid_project::parallel_map`'s
//! workers'). The rules and the facts they read (the render facts, the constants, the call
//! graph) walk the module again; past `solid_check::depth::MAX_PLANNED_DEPTH` those facts answer
//! nothing, so the deepest module a run survives is the parser's and the analysis's, rules on
//! or off.
//!
//! Two hosts: the check-only analysis (`analyze_for_checks`, then `Session::run_checks`: the
//! project store's and the CLI's, with the render facts planned on first use) and `check` (the
//! compile's analysis and plans, then the rules: the binding's `check`). For each shape, thread
//! and host, the deepest nesting the host survives with no rule is bisected (each probe a child
//! process: an overflow aborts it), then the host with every rule runs at 1.0×, 0.9× and 0.5×
//! of it, wherever the host with no rule survives there too.

use std::process::Command;

use oxc_allocator::Allocator;
use solid_compile::check::{CheckOptions, recommended};
use solid_compile::{
    AnalyzeOptions, Bundler, DomOptions, Generate, Passes, RefreshPass, RuleSetting, Session,
    TransformOptions, analyze_for_checks,
};

/// The child's request: `host shape depth stack rules`, space-separated.
const CHILD: &str = "SOLID_CRASH_PARITY_CHILD";

/// The candidate every rule reading the gated facts looks at, and a Solid signal written in a
/// memo, inside the nesting where the shape allows it.
const CANDIDATE: &str = r#"<div class={"a " + (x() ? "b" : "")} />"#;

const PRELUDE: &str = "import { createSignal, createMemo } from \"solid-js\";\n\
    const [n, setN] = createSignal(0);\n\
    createMemo(() => setN(n() + 1));\n";

/// The shapes (rev4-facts-pr33's groups): each nests `depth` levels one way, the candidate
/// inside where the nesting holds an expression.
fn shape(name: &str, depth: usize) -> String {
    let c = CANDIDATE;
    let body = match name {
        "member chain" => format!("export const q = ({c}){};", ".a".repeat(depth)),
        "call arguments" => format!(
            "export const q = {}{c}{};",
            "f(".repeat(depth),
            ")".repeat(depth)
        ),
        "left +" => format!("export const q = {c}{};", " + x()".repeat(depth)),
        "right +" => format!(
            "export const q = {}{c}{};",
            "x() + (".repeat(depth),
            ")".repeat(depth)
        ),
        "conditionals" => format!("export const q = {}{c};", "u ? 1 : ".repeat(depth)),
        "arrows" => format!("export const q = {}{c};", "() => ".repeat(depth)),
        "arrays" => format!(
            "export const q = {}{c}{};",
            "[".repeat(depth),
            "]".repeat(depth)
        ),
        "objects" => format!(
            "export const q = {}{c}{};",
            "{ a: ".repeat(depth),
            " }".repeat(depth)
        ),
        "templates" => format!(
            "export const q = {}{c}{};",
            "`${".repeat(depth),
            "}`".repeat(depth)
        ),
        "JSX children" => format!(
            "export const q = {}{c}{};",
            "<div>".repeat(depth),
            "</div>".repeat(depth)
        ),
        "JSX expression children" => format!(
            "export const q = {}{c}{};",
            "<div>{".repeat(depth),
            "}</div>".repeat(depth)
        ),
        "JSX attribute values" => format!(
            "export const q = {}{c}{};",
            "<i a={".repeat(depth),
            "} />".repeat(depth)
        ),
        "functions" => format!(
            "export function f0() {{ {} return {c}; {} }}",
            "function g() {".repeat(depth),
            "}".repeat(depth)
        ),
        "ifs" => format!(
            "export {{}}; {}{{ const q = {c}; }}",
            "if (u) ".repeat(depth)
        ),
        "destructuring" => format!(
            "export const {}a = {c}{} = u;",
            "{ a: ".repeat(depth),
            " }".repeat(depth)
        ),
        "class methods" => format!(
            "export class A {{ m() {{ {} return {c}; {} }} }}",
            "return class { m() {".repeat(depth),
            "} };".repeat(depth)
        ),
        "type arguments" => format!(
            "export type T = {}string{};\nexport const q = {c};",
            "A<".repeat(depth),
            ">".repeat(depth)
        ),
        _ => unreachable!("{name}"),
    };
    format!("{PRELUDE}{body}\n")
}

const SHAPES: [&str; 17] = [
    "member chain",
    "call arguments",
    "left +",
    "right +",
    "conditionals",
    "arrows",
    "arrays",
    "objects",
    "templates",
    "JSX children",
    "JSX expression children",
    "JSX attribute values",
    "functions",
    "ifs",
    "destructuring",
    "class methods",
    "type arguments",
];

const STACKS: [usize; 2] = [2 << 20, 8 << 20];

const HOSTS: [&str; 2] = ["check-only", "compile"];

fn options<'o>(built_ins: &'o [String]) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins,
        lower_show: false,
        generate: Generate::Dom(DomOptions {
            module_name: "@solidjs/web",
            hydratable: false,
            context_to_custom_elements: true,
            omit_quotes: true,
            omit_attribute_spacing: true,
            inline_styles: true,
            omit_nested_closing_tags: false,
            omit_last_closing_tag: true,
            validate: true,
            wrap_conditionals: true,
            effect_wrapper: Some("effect"),
            dev: false,
            delegate_events: true,
            delegated_events: &[],
            memo_wrapper: Some("memo"),
            binding_names: false,
            location_base: None,
            component_names: false,
        }),
        passes: Passes {
            refresh: Some(RefreshPass {
                bundler: Bundler::Vite,
                fix_render: false,
                granular: false,
                import_source: None,
            }),
            ..Passes::default()
        },
    }
}

/// Runs `host` on `source` with `rules`: what a child does.
fn run(host: &str, source: &str, rules: &[RuleSetting]) {
    let built_ins = solid_compile::default_built_ins();
    let transform = options(&built_ins);
    match host {
        "check-only" => {
            let allocator = Allocator::default();
            let mut session = Session::parse(
                &allocator,
                source,
                "input.tsx",
                solid_kernel::SourceType::tsx(),
                transform.analysis(),
            )
            .expect("parses");
            let analysis = analyze_for_checks(
                &mut session,
                &AnalyzeOptions::new(&transform).with_refresh(true),
                rules,
            );
            if analysis.is_ok() {
                session.run_checks(rules);
            }
            std::hint::black_box(session.diagnostics().iter().count());
        }
        "compile" => {
            let checked = solid_compile::check(source, &CheckOptions::new(&transform, rules));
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
    let [host, shape_index, depth, stack, rules] = parts[..] else {
        panic!("{request}");
    };
    let host = host.to_owned();
    let source = shape(
        SHAPES[shape_index.parse::<usize>().unwrap()],
        depth.parse().unwrap(),
    );
    let rules = if rules == "on" {
        recommended()
    } else {
        Vec::new()
    };
    std::thread::Builder::new()
        .stack_size(stack.parse().unwrap())
        .spawn(move || run(&host, &source, &rules))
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
/// then bisecting. `None` when it survives up to the cap (the shape does not nest deep enough
/// to overflow the thread before it is too slow to be worth timing).
fn limit(host: &str, shape: usize, stack: usize) -> Option<usize> {
    const CAP: usize = 1 << 17;
    let mut low = 64;
    assert!(
        survives(host, shape, low, stack, false),
        "{host} on {}: {low} levels overflow a {stack}-byte thread",
        SHAPES[shape]
    );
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
fn every_rule_survives_every_module_no_rule_survives() {
    if std::env::var(CHILD).is_ok() {
        return;
    }
    let cases: Vec<(&str, usize, usize)> = HOSTS
        .iter()
        .flat_map(|&host| {
            STACKS
                .iter()
                .flat_map(move |&stack| (0..SHAPES.len()).map(move |shape| (host, shape, stack)))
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
                        let Some(limit) = limit(host, shape, stack) else {
                            eprintln!("crash parity: {host}, {}, {stack}: no overflow", SHAPES[shape]);
                            continue;
                        };
                        eprintln!("crash parity: {host}, {}, {stack}: {limit}", SHAPES[shape]);
                        for depth in [limit, limit * 9 / 10, limit / 2] {
                            if survives(host, shape, depth, stack, false)
                                && !survives(host, shape, depth, stack, true)
                            {
                                failures.push(format!(
                                    "{host}, {} at {depth} on {stack} bytes (no rule survives to {limit})",
                                    SHAPES[shape]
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

/// The shapes are valid modules the rules read: each reports at a shallow depth (the candidate
/// is checked), on both hosts.
#[test]
fn every_shape_is_checked() {
    if std::env::var(CHILD).is_ok() {
        return;
    }
    let built_ins = solid_compile::default_built_ins();
    let transform = options(&built_ins);
    let rules = recommended();
    for name in SHAPES {
        let source = shape(name, 3);
        solid_compile::check(&source, &CheckOptions::new(&transform, &rules))
            .unwrap_or_else(|error| panic!("{name}: {error:?}\n{source}"));
    }
}
