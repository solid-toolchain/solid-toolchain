//! The harness on its own inputs, through Node: these need `pnpm install` (jsdom, esbuild and the
//! Solid runtime from packages/compiler's devDependencies), so they are ignored by default and run
//! in CI's `solid-equiv` job: `cargo test -p solid_equiv --release -- --include-ignored`.
#![cfg(feature = "harness")]

use solid_equiv::{Backend, Config, Set, cases, pairs, run};

fn config<'a>(a: &'a Backend, b: &'a Backend) -> Config<'a> {
    Config {
        a,
        b,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        dump: false,
        progress: false,
    }
}

/// Every pair differs exactly as its `expect.tsv` says: the experiment's behaviour changes
/// (`this`, effect order, SSR cleanup order, the client/server fold divergence) are caught where
/// they show, and equivalent rewrites are not reported.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn pairs_differ_as_expected() {
    let ours = Backend::parse("ours").unwrap();
    let pairs = pairs::discover();
    assert!(pairs.len() >= 7, "the pairs directory");
    let cases: Vec<_> = pairs.iter().map(|pair| pair.case.clone()).collect();
    let results = run(&cases, &config(&ours, &ours));
    let mut failures = Vec::new();
    for (pair, result) in pairs.iter().zip(&results) {
        let mut found: Vec<(String, String)> = result
            .differences
            .iter()
            .map(|d| (d.scenario.clone(), d.category.clone()))
            .collect();
        found.sort();
        found.dedup();
        if result.crash.is_some() || found != pair.expected {
            failures.push(format!(
                "{}: expected {:?}, found {:?} {:?}",
                pair.case.key, pair.expected, found, result.crash
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same compiler on both sides is behaviour-equal: the harness is deterministic (a slice of
/// the probes, which render, update and hydrate; the full A/A run is the CI job's).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_a_is_equal() {
    let ours = Backend::parse("ours").unwrap();
    let cases = cases(&[Set::Probes], Some("probes/dom-"), 1);
    assert!(cases.len() > 50, "the dom probes");
    let results = run(&cases, &config(&ours, &ours));
    let different: Vec<_> = results
        .iter()
        .filter(|r| !r.differences.is_empty() || r.crashed())
        .map(|r| format!("{}: {:?} {:?}", r.key, r.differences.first(), r.crash))
        .collect();
    assert!(different.is_empty(), "{}", different.join("\n"));
}

/// An option override changes the output, not what the client renders: `lowerShow` on and off.
/// (Hydration is not asserted: with `lowerShow` on, as by default and in the official compiler,
/// `dom-show-callbacks.tsx`'s module-level `<Show>`s fail to hydrate at import, a known finding.)
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn options_on_and_off() {
    let a = Backend::parse("ours+lowerShow=true").unwrap();
    let b = Backend::parse("ours+lowerShow=false").unwrap();
    let cases = cases(&[Set::Probes], Some("show"), 1);
    assert!(!cases.is_empty());
    let results = run(&cases, &config(&a, &b));
    assert!(results.iter().all(|r| !r.crashed()));
    // What the client renders, its errors and console must not differ; the order of component
    // bodies (`<Show>` is one only when not lowered) and of stub calls may.
    let unexpected: Vec<_> = results
        .iter()
        .flat_map(|r| r.differences.iter().map(move |d| (r, d)))
        .filter(|(_, d)| {
            d.scenario == "client" && !matches!(d.category.as_str(), "order" | "calls")
        })
        .map(|(r, d)| {
            format!(
                "{}: {} / {}: {} | {}",
                r.key, d.scenario, d.category, d.a, d.b
            )
        })
        .collect();
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
fn sides_parse() {
    assert!(Backend::parse("ours").unwrap().is_plain_ours());
    assert!(
        !Backend::parse("ours+lowerShow=false")
            .unwrap()
            .is_plain_ours()
    );
    assert!(Backend::parse("ours+lowerShow=maybe").is_err());
    assert!(Backend::parse("ours+nope=true").is_err());
    assert!(Backend::parse("official:/nonexistent").is_err());
    assert!(Backend::parse("mine").is_err());
}
