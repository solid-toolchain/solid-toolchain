//! The catalog itself: every shape is a module the compiler and the checker accept at every size
//! the gate measures, 1, n, 2n and 4n (a shape that fails to parse would measure the error path
//! only), and the check workload runs on it. The shapes of [`REFUSED_BY_WEB_COMPILES`] aside:
//! what they measure is the check of a module the web compiles refuse.

use solid_scaling::shapes;

/// Shapes with a Solid 1.x attribute form on a native element: every web compile refuses them
/// with `solid/removed-attribute` (the universal one compiles them as written), and the check
/// workload reports each form from the render facts' verdicts, which is what they measure.
const REFUSED_BY_WEB_COMPILES: [&str; 1] = ["siblings/removed-native-attributes@nocheck"];

fn compile(source: &str, refused: bool) -> Result<(), String> {
    use solid_scaling::workloads::Workload;
    for workload in Workload::ALL {
        if workload == Workload::Check {
            let reports = workload.run(source);
            if refused && reports == 0 {
                return Err("check: nothing reported".to_owned());
            }
            std::hint::black_box(reports);
        } else if refused && workload != Workload::Universal {
            match workload.compile(source) {
                Err(error) if error.contains("was removed in Solid 2.0") => {}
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
            let refused = REFUSED_BY_WEB_COMPILES.contains(&shape.name().as_str());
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
#[test]
fn graph_shapes_resolve_through_the_graph() {
    let graphs: Vec<_> = shapes::all()
        .into_iter()
        .filter(|shape| shape.construct.slot == shapes::Slot::Graph)
        .collect();
    assert_eq!(graphs.len(), 4);
    for shape in graphs {
        for size in [1, 8, 64] {
            let source = shape.source(size);
            let entry = source.split(shapes::FILE).next().unwrap().to_owned();
            let with = solid_scaling::workloads::Workload::Check.run(&source);
            let without = solid_scaling::workloads::Workload::Check.run(&entry);
            assert_eq!(with, without + 1, "{} at {size}", shape.name());
        }
    }
}
