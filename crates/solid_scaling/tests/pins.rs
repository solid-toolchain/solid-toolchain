//! The pins files' validation and the verdicts the gate, the progress lines and the report share.

use solid_scaling::{Case, Growth, Meter, Pins, Verdict, shapes, workloads::Workload};

fn case(workload: Workload, shape: &str) -> Case {
    Case {
        shape: shapes::named(shape).expect("a shape"),
        workload,
    }
}

#[test]
fn the_committed_pins_are_valid() {
    for meter in [Meter::Counters, Meter::Allocations, Meter::Instructions] {
        let pins = Pins::of(meter);
        assert!(pins.errors.is_empty(), "{:?}", pins.errors);
    }
}

#[test]
fn a_misspelled_workload_a_missing_shape_a_duplicate_and_a_bad_ratio_are_errors() {
    let text = "domm\tnesting/objects@attribute\t3.9\twhy\n\
                dom\tnesting/no-such@shape\t3.9\twhy\n\
                dom\tnesting/objects@attribute\t3.9\twhy\n\
                dom\tnesting/objects@attribute\t3.8\twhy\n\
                ssr\tnesting/objects@attribute\tNaN\twhy\n";
    let pins = Pins::parse(Meter::Instructions, text);
    let errors = pins.errors.join("\n");
    assert!(errors.contains("no workload is named domm"), "{errors}");
    assert!(
        errors.contains("no shape is named nesting/no-such@shape"),
        "{errors}"
    );
    assert!(errors.contains("pinned twice"), "{errors}");
    assert!(errors.contains("not a pin"), "{errors}");
    // A work pin is counts, not a ratio.
    let work = Pins::parse(
        Meter::Counters,
        "dom\tnesting/objects@attribute\t3.9\twhy\n",
    );
    assert_eq!(work.errors.len(), 1);
    // Errors fail the gate whatever was measured.
    assert_eq!(pins.judge(&[]).failures.len(), pins.errors.len());
}

#[test]
fn an_instruction_pin_in_the_noise_band_is_kept_and_says_so() {
    let pins = Pins::parse(
        Meter::Instructions,
        "dom\tnesting/objects@attribute\t3.00\twhy\n",
    );
    let at = |counts| {
        pins.verdict(
            &case(Workload::Dom, "nesting/objects@attribute"),
            &Growth {
                counts,
                exact: false,
                n: 0,
            },
        )
    };
    // 2.10: linear, above FIXED: the pin stays, and the label does not ask to drop it.
    assert_eq!(at([1000, 2100, 4410]), Verdict::PinKept);
    assert!(!Verdict::PinKept.fails());
    assert!(!Verdict::PinKept.label().contains("drop"));
    assert_eq!(at([1000, 2000, 4000]), Verdict::DropPin);
    assert_eq!(at([1000, 3000, 9000]), Verdict::Pinned);
    // Past 3.00 × 1.05.
    assert_eq!(at([1000, 3200, 10240]), Verdict::Grew);
}

#[test]
fn an_exact_pin_bounds_the_super_linear_term_not_the_ratio() {
    // W = 1000 + 10 n + n², n = 64: 6,736 / 22,664 / 83,216.
    let w = |n: u64| 1000 + 10 * n + n * n;
    let pinned = [w(64), w(128), w(256)];
    let pins = Pins::parse(
        Meter::Counters,
        &format!(
            "dom\tnesting/objects@attribute\t{}\t{}\t{}\twhy\n",
            pinned[0], pinned[1], pinned[2]
        ),
    );
    let verdict = |counts| {
        pins.verdict(
            &case(Workload::Dom, "nesting/objects@attribute"),
            &Growth {
                counts,
                exact: true,
                n: 64,
            },
        )
    };
    assert_eq!(verdict(pinned), Verdict::Pinned);
    // More linear work elsewhere: the super-linear term is the same.
    assert_eq!(verdict(pinned.map(|count| count + 5000)), Verdict::Pinned);
    // A second quadratic of a third the size: the ratio stays near 4 but the term grows 33%.
    let more = [64u64, 128, 256].map(|n| w(n) + n * n / 3);
    let ratio = Growth {
        counts: more,
        exact: true,
        n: 64,
    }
    .ratio();
    assert!(ratio < 4.0 * 1.05, "{ratio}");
    assert_eq!(verdict(more), Verdict::Grew);
    // Half the quadratic: record the pin again.
    assert_eq!(
        verdict([64u64, 128, 256].map(|n| 1000 + 10 * n + n * n / 2)),
        Verdict::Loose
    );
    // Linear: drop it.
    assert_eq!(
        verdict([64u64, 128, 256].map(|n| 1000 + 10 * n)),
        Verdict::DropPin
    );
}

#[test]
fn an_exact_meter_judges_every_growth_of_at_least_one_unit_per_item() {
    // A growth under 10% of the count: the instruction meter does not judge its marginal ratio,
    // an exact meter does.
    let counts = [100_000, 100_100, 100_500];
    assert!(
        !Growth {
            counts,
            exact: false,
            n: 64
        }
        .judged()
    );
    let exact = Growth {
        counts,
        exact: true,
        n: 64,
    };
    assert!(exact.judged());
    assert!(!exact.linear());
    // A step: under n units from 2n to 4n.
    let step = Growth {
        counts: [4173, 4173, 4178],
        exact: true,
        n: 8192,
    };
    assert!(!step.judged());
    assert!(step.linear());
}
