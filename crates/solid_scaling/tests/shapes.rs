//! The catalog itself: every shape is a module the compiler and the checker accept at every size
//! the gate measures, 1, n, 2n and 4n (a shape that fails to parse would measure the error path
//! only), and the check workload runs on it. The shapes of [`REFUSED_BY_WEB_COMPILES`] aside:
//! what they measure is the check of a module the web compiles refuse.

use solid_scaling::shapes;

/// Shapes every web compile refuses (the universal one compiles them as written), each with the
/// refusal's text, and the check workload reports from the compiler's verdicts, which is what
/// they measure: a Solid 1.x attribute form on a native element (`solid/removed-attribute`),
/// templates the HTML parser does not keep as written (`solid/invalid-markup`,
/// `solid/validate-jsx-nesting`).
const REFUSED_BY_WEB_COMPILES: [(&str, &str); 3] = [
    (
        "siblings/removed-native-attributes@nocheck",
        "was removed in Solid 2.0",
    ),
    (
        "siblings/misnested-children@module",
        "The HTML provided is malformed",
    ),
    (
        "siblings/misnested-templates@module",
        "The HTML provided is malformed",
    ),
];

fn compile(source: &str, refused: Option<&str>) -> Result<(), String> {
    use solid_scaling::workloads::Workload;
    for workload in Workload::ALL {
        if workload == Workload::Check {
            let reports = workload.run(source);
            if refused.is_some() && reports == 0 {
                return Err("check: nothing reported".to_owned());
            }
            std::hint::black_box(reports);
        } else if let Some(reason) = refused
            && workload != Workload::Universal
        {
            match workload.compile(source) {
                Err(error) if error.contains(reason) => {}
                Err(error) => return Err(format!("{}: {error}", workload.name())),
                Ok(_) => return Err(format!("{}: compiles", workload.name())),
            }
        } else {
            workload
                .compile(source)
                .map_err(|error| format!("{}: {error}", workload.name()))?;
        }
    }
    Ok(())
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "release only: cargo test -p solid_scaling --release"
)]
fn every_shape_compiles() {
    // One thread: in the counter meter's build every thread increments the same coverage
    // counters, and the cache lines they share make threads slower than one.
    let mut failures = Vec::new();
    for shape in shapes::all() {
        let n = shape.pattern().n();
        for size in [1, n, 2 * n, 4 * n] {
            let source = shape.source(size);
            let name = shape.name();
            let refused = REFUSED_BY_WEB_COMPILES
                .iter()
                .find(|(refused, _)| *refused == name)
                .map(|(_, reason)| *reason);
            let result = std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn(move || compile(&source, refused))
                .unwrap()
                .join()
                .unwrap();
            if let Err(error) = result {
                failures.push(format!("{} at {size}: {error}", shape.name()));
                break;
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} shapes fail:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The graph shapes reach what they are for: the checked module's import resolves through
/// every module of the graph to a signal, which the cross-module rule reports. A shape whose
/// query stopped short would report nothing, and measure nothing.
///
/// `server-capture-imported-constant` is the exception: its graph is one constant (`./flag`'s
/// `ON`), which the project proves `true` and the server-function pass does not fold. The
/// capture check follows the pass (#167), so resolving `ON` changes the work (the mode facts
/// walked a second time) and not the report: one capture under `if (ON)`'s fallthrough per
/// server function, with the graph and without it. A check that read the project's constant
/// would drop them all.
///
/// The `imports-initialized-*` shapes too: each module asks whether its import is initialized
/// (research F1), which walks the graph past it, but the answer (`evaluated`) proves nothing
/// without a loader the workload attests (`RenderConfig::vite_env`), so the walk changes the
/// work and not the report (none, with the graph and without it). Their gate cases on the
/// commit before the walk was kept (3e1a61d7) were quadratic, which is the walk's.
/// `imports-context-hook` likewise: ruling UC's hook question needs the same loader.
#[test]
fn graph_shapes_resolve_through_the_graph() {
    let graphs: Vec<_> = shapes::all()
        .into_iter()
        .filter(|shape| shape.construct.slot == shapes::Slot::Graph)
        .collect();
    assert_eq!(graphs.len(), 8);
    for shape in graphs {
        for size in [1, 8, 64] {
            let source = shape.source(size);
            let entry = source.split(shapes::FILE).next().unwrap().to_owned();
            let with = solid_scaling::workloads::Workload::Check.run(&source);
            let without = solid_scaling::workloads::Workload::Check.run(&entry);
            if shape.construct.name == "server-capture-imported-constant" {
                assert_eq!((with, without), (size, size), "{} at {size}", shape.name());
            } else if shape.construct.name.starts_with("imports-initialized-")
                || shape.construct.name == "imports-context-hook"
            {
                assert_eq!((with, without), (0, 0), "{} at {size}", shape.name());
            } else {
                assert_eq!(with, without + 1, "{} at {size}", shape.name());
            }
        }
    }
}
