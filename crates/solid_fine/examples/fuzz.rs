//! The equivalence gate: random realistic edit sequences on real files; after every edit the
//! incremental diagnostics must equal a from-scratch run, byte for byte (and, with `--facts`,
//! every per-anchor fact projection must equal a fresh document's).
//!
//! cargo run --release -p solid_fine --example fuzz -- <dirs or files> [--steps 40]
//!     [--seed 1] [--files 0 (all)] [--facts] [--capacity 0] [--untracked] [--out <dir for failing cases>]

#[path = "common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::rc::Rc;

use solid_fine::edits::{self, EditKind, Rng};
use solid_fine::parsed::{Parsed, scratch};
use solid_fine::{Doc, slice_checks};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let steps: usize = common::arg(&args, "--steps").map_or(40, |s| s.parse().unwrap());
    let seed: u64 = common::arg(&args, "--seed").map_or(1, |s| s.parse().unwrap());
    let limit: usize = common::arg(&args, "--files").map_or(0, |s| s.parse().unwrap());
    let capacity: usize = common::arg(&args, "--capacity").map_or(0, |s| s.parse().unwrap());
    let out_dir = common::arg(&args, "--out").map(String::from);
    let facts = args.iter().any(|a| a == "--facts");
    let verbose = args.iter().any(|a| a == "--verbose");
    // Tracking off: every query recomputes once per revision (the one-shot mode).
    let tracking = !args.iter().any(|a| a == "--untracked");
    let mut files = common::collect(&common::positional(&args));
    if limit > 0 {
        let mut rng = Rng::new(seed ^ 0xf11e);
        // A spread sample: every k-th file from a random offset.
        let k = (files.len() / limit).max(1);
        let offset = rng.below(k);
        files = files
            .into_iter()
            .skip(offset)
            .step_by(k)
            .take(limit)
            .collect();
    }
    let checks = Rc::new(slice_checks());
    let mut rng = Rng::new(seed);
    let mut by_kind: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let (mut total, mut failures, mut fact_failures, mut fact_checks) = (0u64, 0u64, 0u64, 0u64);
    let mut reported = 0u64;
    for path in &files {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let path_str = path.to_string_lossy().to_string();
        let mut doc = Doc::new(&path_str, text.clone(), checks.clone(), tracking);
        if capacity > 0 {
            doc.set_capacity(capacity);
        }
        let mut current = text;
        let mut previous: Option<edits::Edit> = None;
        let first = doc.diagnostics();
        if first != scratch(&path_str, &current, &checks) {
            failures += 1;
            eprintln!("MISMATCH initial {path_str}");
        }
        for step in 0..steps {
            let anchors = Parsed::new(&path_str, &current, checks.clone());
            let kind = edits::KINDS[rng.below(edits::KINDS.len())];
            let Some(edit) = edits::make(
                kind,
                &current,
                &anchors.anchors(),
                &mut rng,
                previous.as_ref(),
            ) else {
                continue;
            };
            let next = edit.apply(&current);
            previous = Some(edit.inverse(&current));
            doc.set_text(next.clone());
            if step % 7 == 6 {
                doc.sweep();
            }
            let got = doc.diagnostics();
            let want = scratch(&path_str, &next, &checks);
            total += 1;
            reported += want.len() as u64;
            let entry = by_kind.entry(format!("{kind:?}")).or_default();
            entry.0 += 1;
            if got != want {
                failures += 1;
                entry.1 += 1;
                eprintln!(
                    "MISMATCH {path_str} step {step} {kind:?}: got {} want {}",
                    got.len(),
                    want.len()
                );
                if verbose {
                    for d in want.iter().filter(|d| !got.contains(d)) {
                        eprintln!("  missing {} {:?} {}", d.code, d.span, d.message);
                    }
                    for d in got.iter().filter(|d| !want.contains(d)) {
                        eprintln!("  extra   {} {:?} {}", d.code, d.span, d.message);
                    }
                }
                if let Some(dir) = &out_dir {
                    let _ = std::fs::create_dir_all(dir);
                    let stem = format!("{dir}/case{failures}");
                    let _ = std::fs::write(format!("{stem}.before.tsx"), &current);
                    let _ = std::fs::write(format!("{stem}.after.tsx"), &next);
                }
                // Resynchronize: a fresh document from here.
                doc = Doc::new(&path_str, next.clone(), checks.clone(), tracking);
            }
            if facts {
                fact_checks += 1;
                let incremental = doc.facts();
                let fresh = Doc::new(&path_str, next.clone(), checks.clone(), true).facts();
                let same = incremental.calls == fresh.calls
                    && incremental.values == fresh.values
                    && incremental.render == fresh.render;
                if !same {
                    fact_failures += 1;
                    let which = [
                        ("calls", incremental.calls != fresh.calls),
                        ("values", incremental.values != fresh.values),
                        ("render", incremental.render != fresh.render),
                    ];
                    eprintln!("FACTS MISMATCH {path_str} step {step} {kind:?}: {which:?}");
                    if verbose {
                        for (key, view) in &fresh.calls {
                            match incremental.calls.iter().find(|(k, _)| k == key) {
                                Some((_, mine)) if mine == view => {}
                                Some((_, mine)) => {
                                    eprintln!("  calls {key:x}\n  want: {view}\n  got:  {mine}")
                                }
                                None => eprintln!("  calls {key:x} missing"),
                            }
                        }
                    }
                    if let Some(dir) = &out_dir {
                        let _ = std::fs::create_dir_all(dir);
                        let stem = format!("{dir}/facts{fact_failures}");
                        let _ = std::fs::write(format!("{stem}.before.tsx"), &current);
                        let _ = std::fs::write(format!("{stem}.after.tsx"), &next);
                    }
                    doc = Doc::new(&path_str, next.clone(), checks.clone(), tracking);
                }
            }
            current = next;
        }
    }
    println!(
        "files {} edits {} diagnostics-expected {} mismatches {} fact-checks {} fact-mismatches {}",
        files.len(),
        total,
        reported,
        failures,
        fact_checks,
        fact_failures
    );
    for (kind, (count, bad)) in &by_kind {
        println!("  {kind:<18} {count:>6} edits {bad:>4} mismatches");
    }
    let _ = EditKind::Undo;
    if failures + fact_failures > 0 {
        std::process::exit(1);
    }
}
