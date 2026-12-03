//! The scaling gate by work units (`solid-scaling work`): every case of the catalog linear, or
//! pinned and no worse than its pin; no pin left on a linear case.

use solid_scaling::{Case, Growth, Meter, Pins, STACK, measure_all};

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "release only: cargo test -p solid_scaling --release"
)]
fn every_case_is_linear_or_pinned() {
    let cases = Case::all();
    let threads = std::thread::available_parallelism().map_or(1, |threads| threads.get());
    let measured: Vec<(Case, Growth)> = measure_all(&cases, threads, STACK, |case| {
        (
            *case,
            Growth {
                counts: case.count_work(),
            },
        )
    });
    let (failures, _) = Pins::of(Meter::Work).judge(Meter::Work, &measured);
    assert!(
        failures.is_empty(),
        "{} of {} cases fail the scaling gate (solid-scaling work --verbose shows the counts):\n{}",
        failures.len(),
        measured.len(),
        failures.join("\n")
    );
}
