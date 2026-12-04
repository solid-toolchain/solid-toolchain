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
    for meter in [
        Meter::Counters,
        Meter::Allocations,
        Meter::Instructions,
        Meter::Output,
    ] {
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
                meter: Meter::Instructions,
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
                meter: Meter::Counters,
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
        meter: Meter::Counters,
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
fn a_linear_slope_change_never_moves_an_exact_pin_and_a_second_quadratic_always_does() {
    // Sol's counterexample (round 2): W = 1000 + 10 n + n², n = 64, Q = 6·64² = 24,576. The ratio
    // rule said "linear now: drop the pin" after 2,000 n of linear work (ratio 2.17), and again
    // after 5,000 n and a second n² (Q doubled, ratio 2.14).
    let w = |n: u64| 1000 + 10 * n + n * n;
    let sizes = [64u64, 128, 256];
    let pinned = sizes.map(w);
    let text = format!(
        "dom\tnesting/objects@attribute\t{}\t{}\t{}\twhy\n",
        pinned[0], pinned[1], pinned[2]
    );
    let pins = Pins::parse(Meter::Counters, &text);
    let none = Pins::parse(Meter::Counters, "");
    let growth = |counts| Growth {
        counts,
        meter: Meter::Counters,
        n: 64,
    };
    let objects = case(Workload::Dom, "nesting/objects@attribute");
    let slope = sizes.map(|n| w(n) + 2000 * n);
    assert!(growth(slope).ratio() < 2.2, "{}", growth(slope));
    assert_eq!(growth(slope).curvature(), growth(pinned).curvature());
    assert_eq!(pins.verdict(&objects, &growth(slope)), Verdict::Pinned);
    // Unpinned, the same counts are still super-linear: recording keeps the pin, and dropping
    // it would fail as NEW.
    assert_eq!(none.verdict(&objects, &growth(slope)), Verdict::New);
    assert_eq!(pins.record(&[(objects, growth(slope))]).len(), 1);
    // Far more linear work still keeps it (the pin only goes when its quadratic part goes).
    let steep = sizes.map(|n| w(n) + 200_000 * n);
    assert_eq!(pins.verdict(&objects, &growth(steep)), Verdict::Pinned);
    let doubled = sizes.map(|n| w(n) + 5000 * n + n * n);
    assert!(growth(doubled).ratio() < 2.2, "{}", growth(doubled));
    assert_eq!(growth(doubled).curvature(), 2 * growth(pinned).curvature());
    assert_eq!(pins.verdict(&objects, &growth(doubled)), Verdict::Grew);
    // A pin whose curvature is within the per-item floor pins nothing: the gate and the recorder
    // drop it.
    let linear = sizes.map(|n| 1000 + 10 * n);
    let step = Pins::parse(
        Meter::Counters,
        &format!(
            "dom\tnesting/objects@attribute\t{}\t{}\t{}\twhy\n",
            linear[0], linear[1], linear[2]
        ),
    );
    assert_eq!(step.verdict(&objects, &growth(linear)), Verdict::DropPin);
    assert!(step.record(&[(objects, growth(linear))]).is_empty());
}

#[test]
fn an_exact_meter_judges_the_curvature_not_the_ratios() {
    let none = Pins::parse(Meter::Counters, "");
    let refs = case(Workload::Dom, "siblings/refs@component-children");
    let exact = |counts, n| Growth {
        counts,
        meter: Meter::Counters,
        n,
    };
    // `dom siblings/refs@component-children` before its pin (the emitter's sibling scans, Q
    // 36,638, 1.7% of W(4n)) at a marginal ratio of 2.07: the ratio rule called it linear.
    let refs_counts = [552_848, 1_059_176, 2_108_470];
    assert!(exact(refs_counts, 64).ratio() < 2.2);
    assert_eq!(none.verdict(&refs, &exact(refs_counts, 64)), Verdict::New);
    // The nested sibling loop mutant (review round 2, M3) on a shape that is linear today: one
    // counter per pair of siblings, ΔQ = 6·64² = 24,576, ratio 2.05 → 2.08: NEW.
    let base = [500_000u64, 1_000_000, 2_000_000];
    assert_eq!(none.verdict(&refs, &exact(base, 64)), Verdict::Linear);
    let mutant = [0usize, 1, 2].map(|at| base[at] + (64u64 << at).pow(2));
    assert!(exact(mutant, 64).ratio() < 2.2, "{}", exact(mutant, 64));
    assert_eq!(exact(mutant, 64).curvature(), 24_576);
    assert_eq!(none.verdict(&refs, &exact(mutant, 64)), Verdict::New);
    // A linear speed-up of a case at a marginal ratio of 2.198 (`dom-hydratable
    // siblings/components@for`): it crosses 2.2, which flipped the ratio rule's verdict; the
    // curvature, and so the verdict, do not move.
    let components = [534_981u64, 1_033_702, 2_130_098];
    let faster = [0usize, 1, 2].map(|at| components[at] - (64u64 << at) * 200);
    assert!(exact(components, 64).ratio() < 2.2);
    assert!(exact(faster, 64).ratio() > 2.2, "{}", exact(faster, 64));
    assert_eq!(
        exact(faster, 64).curvature(),
        exact(components, 64).curvature()
    );
    assert_eq!(
        none.verdict(&refs, &exact(faster, 64)),
        none.verdict(&refs, &exact(components, 64))
    );
    // A step (a table's capacity reached between two sizes) and a per-item threshold (every
    // item's name gains a digit at 100 items: one allocation more each, Q ≈ 1.1·n): linear.
    assert!(exact([4173, 4173, 4178], 8192).linear());
    assert!(exact([354, 578, 1095], 64).linear());
    // The instruction meter keeps ratios: the same refs counts are linear there.
    assert!(
        Growth {
            counts: refs_counts,
            meter: Meter::Instructions,
            n: 0
        }
        .linear()
    );
}

/// The judge's and the recorder's one rule ([`solid_scaling::Limit::pins_something`]): a pin's
/// curvature above the per-item floor. (Not the share of `W(4n)`: a pin re-recorded after linear
/// work grew beside its quadratic stays a pin.)
#[test]
fn every_committed_exact_pin_pins_something() {
    for meter in [Meter::Counters, Meter::Allocations, Meter::Output] {
        let pins = Pins::of(meter);
        for pin in &pins.pins {
            let solid_scaling::Limit::Counts(counts) = pin.limit else {
                panic!("an exact pin holds counts");
            };
            let shape = shapes::named(&pin.shape).expect("a shape");
            let growth = Growth {
                counts,
                meter,
                n: shape.pattern().n() as u64,
            };
            assert!(
                pin.limit.pins_something(meter, growth.n),
                "{} {} {}: within the per-item floor, not a pin ({growth})",
                meter.name(),
                pin.workload,
                pin.shape
            );
        }
    }
}

/// `verdict → record → parse → verdict`: what `--record` writes is a pin the judge holds on the
/// same measures (`Pinned`), and the gate passes.
fn round_trip(pins: &Pins, case: Case, growth: Growth) -> (Verdict, Verdict) {
    let before = pins.verdict(&case, &growth);
    let recorded = Pins::parse(Meter::Counters, &pins.record(&[(case, growth)]).join("\n"));
    assert!(recorded.errors.is_empty(), "{:?}", recorded.errors);
    (before, recorded.verdict(&case, &growth))
}

#[test]
fn a_recorded_pin_is_one_the_judge_holds() {
    // Sol's round-3 example: the committed `dom-lower-show siblings/class-candidates@for` pin
    // (Q 37,459) plus 2600·n + ⌊n²/24⌋: Q 38,483 (+2.73%: grew) while W(4n) rose to 3,919,522,
    // so Q is under 1% of it. The recorder wrote the new counts and its judge then said "drop
    // the pin" (its own counts linear by the share), after which the regression passed as
    // linear. Now the re-recorded pin is held, and only an explicit `--record` accepts it.
    let candidates = case(Workload::DomLowerShow, "siblings/class-candidates@for");
    let pinned = [848_281u64, 1_636_765, 3_251_192];
    let pins = Pins::parse(
        Meter::Counters,
        &format!(
            "dom-lower-show\tsiblings/class-candidates@for\t{}\t{}\t{}\twhy\n",
            pinned[0], pinned[1], pinned[2]
        ),
    );
    let grown = Growth {
        counts: [0usize, 1, 2].map(|at| {
            let n = 64u64 << at;
            pinned[at] + 2600 * n + n * n / 24
        }),
        meter: Meter::Counters,
        n: 64,
    };
    assert_eq!(grown.curvature(), 38_483);
    assert_eq!(grown.counts[2], 3_919_522);
    assert!(grown.linear(), "under the share bound: {grown}");
    assert_eq!(
        round_trip(&pins, candidates, grown),
        (Verdict::Grew, Verdict::Pinned)
    );
    // The reason is kept.
    assert!(pins.record(&[(candidates, grown)])[0].ends_with("\twhy"));

    // Every verdict that records a pin round-trips to `Pinned`, over a grid of pins and
    // measures: quadratics from below the floor to far past the share, linear terms from none to
    // far larger than the quadratic.
    let objects = case(Workload::Dom, "nesting/objects@attribute");
    let sizes = [64u64, 128, 256];
    let mut seen = std::collections::BTreeSet::new();
    for pinned_c in [0u64, 1, 4, 24, 96] {
        for pinned_b in [0u64, 100, 20_000] {
            let pinned = sizes.map(|n| 5000 + pinned_b * n + pinned_c * n * n / 24);
            let text = format!(
                "dom\tnesting/objects@attribute\t{}\t{}\t{}\twhy\n",
                pinned[0], pinned[1], pinned[2]
            );
            for pins in [
                Pins::parse(Meter::Counters, &text),
                Pins::parse(Meter::Counters, ""),
            ] {
                for c in [0u64, 1, 4, 23, 24, 25, 30, 96, 200] {
                    for b in [0u64, 100, 2600, 20_000, 200_000] {
                        let growth = Growth {
                            counts: sizes.map(|n| 5000 + b * n + c * n * n / 24),
                            meter: Meter::Counters,
                            n: 64,
                        };
                        let (before, after) = round_trip(&pins, objects, growth);
                        seen.insert(format!("{before:?}"));
                        if matches!(before, Verdict::Linear | Verdict::DropPin) {
                            assert_eq!(after, Verdict::Linear, "{before:?} {growth}");
                        } else {
                            assert_eq!(after, Verdict::Pinned, "{before:?} {growth}");
                        }
                    }
                }
            }
        }
    }
    for verdict in ["Linear", "Pinned", "New", "DropPin", "Grew", "Loose"] {
        assert!(seen.contains(verdict), "{verdict} not reached: {seen:?}");
    }
}

#[test]
fn the_share_bound_is_the_exact_one_percent() {
    // Sol's round-3 boundary: Q = 193 at W(4n) = 19,201, n = 64: 1% is 192.01, the floor 192.
    let growth = |counts| Growth {
        counts,
        meter: Meter::Counters,
        n: 64,
    };
    let over = growth([4800, 9536, 19_201]);
    assert_eq!(over.curvature(), 193);
    assert_eq!(over.curvature_bound(), 192);
    assert!(!over.linear());
    // At exactly 1%: linear (100·Q = W(4n)).
    let at = growth([0, 33_000, 100_000]);
    assert_eq!(at.curvature() * 100, i128::from(at.counts[2]));
    assert!(at.linear());
    assert!(!growth([0, 33_000, 100_001]).linear());
}

/// `--record --filter`: the pins of the cases not measured are kept as they are (counts,
/// ratios near a threshold, reasons), in catalog order, and only the measured ones change.
#[test]
fn record_with_a_filter_keeps_the_pins_it_did_not_measure() {
    for meter in [Meter::Counters, Meter::Instructions] {
        let pins = Pins::of(meter);
        assert!(pins.errors.is_empty(), "{:?}", pins.errors);
        let lines: Vec<String> = meter
            .pins_text()
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
            .map(str::to_owned)
            .collect();
        // Nothing measured: the file as it is.
        assert_eq!(pins.record(&[]), lines, "{}", meter.name());
    }
    // One instruction case measured linear: its pin goes, every other line stays.
    let pins = Pins::of(Meter::Instructions);
    let first = &pins.pins[0];
    let measured = case(
        Workload::named(&first.workload).unwrap(),
        first.shape.as_str(),
    );
    let linear = Growth {
        counts: [1_000_000, 2_000_000, 4_000_000],
        meter: Meter::Instructions,
        n: 64,
    };
    let recorded = pins.record(&[(measured, linear)]);
    assert_eq!(recorded.len(), pins.pins.len() - 1);
    assert!(
        recorded
            .iter()
            .all(|line| !line.starts_with(&format!("{}\t{}\t", first.workload, first.shape)))
    );
}
