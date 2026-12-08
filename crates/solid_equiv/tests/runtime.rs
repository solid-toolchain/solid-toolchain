//! The harness on its own inputs, through Node: these need `pnpm install` (jsdom, esbuild and the
//! Solid runtime from packages/compiler's devDependencies), so they are ignored by default and run
//! in CI's `solid-equiv` job: `cargo test -p solid_equiv --release -- --include-ignored`.
#![cfg(feature = "harness")]

use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, CaseResult, Config, Set, cases, pairs, run};

fn config<'a>(a: &'a Backend, b: &'a Backend) -> Config<'a> {
    Config {
        a,
        b,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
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

/// An option override changes the output, not what the client renders or how each build
/// hydrates its own server's HTML: `lowerShow` on and off. (A lowered `<Show>` hydrates as the
/// component does only when the insert of its `scope()`-tagged accessor takes a hydration id, as
/// the server's scope reserves one; the runner's `insert` wrapper once dropped the tag, and
/// every lowered `<Show>` shifted the client's ids.)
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
    // bodies (`<Show>` is one only when not lowered) and of stub calls may. Each build hydrates
    // its own HTML as well: the same elements reused and DOM, no error, no console output.
    // One exception, pinned by the pair `show-halt-effect-order`: in `dom-show-nested.tsx` an
    // update's flush throws (a stub object inserted as a node) and halts the reactive system;
    // which of that flush's render effects ran before the throw follows the graph's shape, and
    // the lowered `<Show>`'s label inserts run before it where the component's do not.
    let unexpected: Vec<_> = results
        .iter()
        .flat_map(|r| r.differences.iter().map(move |d| (r, d)))
        .filter(|(r, d)| match d.scenario.as_str() {
            "client" => !matches!(d.category.as_str(), "order" | "calls"),
            "hydrate B/B vs A/A" => match d.category.as_str() {
                "hydration" | "error" | "console" => true,
                "dom" => !r.key.ends_with("probes/dom-show-nested.tsx"),
                _ => false,
            },
            _ => false,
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

fn isolation_pair(name: &str, source: &str, other: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("worker-isolation/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(source));
    case.variants = Some([[None, None], [Some(input(other)), None]]);
    case
}

fn run_on_one_worker(cases: &[CaseInput]) -> Vec<CaseResult> {
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        threads: 1,
        dump: true,
        ..config(&ours, &ours)
    };
    run(cases, &config)
}

fn assert_first_mount(result: &CaseResult, expected: &str) {
    assert!(result.equal(), "{result:?}");
    let mount = result.logs.as_ref().unwrap()["client a:dom #1"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(serde_json::Value::as_str)
        .find(|entry| entry.starts_with("dom mount: "));
    assert_eq!(mount, Some(expected), "{}", result.key);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_dom_patch_cannot_hide_the_next_cases_difference() {
    let patch = r#"
      Element.prototype.setAttribute = function () {};
      export const App = () => <p>patch</p>;
    "#;
    let results = run_on_one_worker(&[
        isolation_pair("disable-set-attribute", patch, patch),
        isolation_pair(
            "different-attributes",
            r#"export const App = () => <p ref={el => el.setAttribute("title", "A")}>same</p>;"#,
            r#"export const App = () => <p ref={el => el.setAttribute("title", "B")}>same</p>;"#,
        ),
    ]);
    assert!(results[0].equal(), "{:?}", results[0]);
    assert!(!results[1].crashed());
    assert!(
        results[1].differences.iter().any(|d| {
            d.scenario == "client"
                && d.category == "dom"
                && d.a.contains(r#"title="A""#)
                && d.b.contains(r#"title="B""#)
        }),
        "{:?}",
        results[1]
    );
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_push_patch_cannot_change_the_next_cases_count() {
    let count = r#"
      export function App() {
        const items = [];
        items.harnessProbe = true;
        items.push("one");
        return <p>{items.length}</p>;
      }
    "#;
    let patch = format!(
        r#"
          const key = Symbol.for("equiv-test-original-push");
          const push = Array.prototype[key] ??= Array.prototype.push;
          Array.prototype.push = function (...values) {{
            if (this.harnessProbe) return push.call(this, ...values, "extra");
            return push.apply(this, values);
          }};
          {count}
        "#
    );
    let results = run_on_one_worker(&[
        isolation_pair("patch-push", &patch, &patch),
        isolation_pair("count-pushes", count, count),
    ]);
    for (result, expected) in results
        .iter()
        .zip([r#"dom mount: <p>"2"</p>"#, r#"dom mount: <p>"1"</p>"#])
    {
        assert_first_mount(result, expected);
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn custom_element_definitions_are_local_to_one_run() {
    let define = r#"
      const name = "equiv-isolation";
      class Probe extends HTMLElement {}
      window.customElements.define(name, Probe);
      export const App = () => <p>{window.document.createElement(name) instanceof Probe ? "upgraded" : "missing"}</p>;
    "#;
    let check = r#"
      export const App = () => <p>{window.customElements.get("equiv-isolation") ? "leaked" :
        document !== window.document && globalThis.document === window.document &&
        customElements === window.customElements && Element === window.Element ? "fresh" : "stale globals"}</p>;
    "#;
    let results = run_on_one_worker(&[
        isolation_pair("define-custom-element", define, define),
        isolation_pair("empty-registry", check, check),
    ]);
    for (result, expected) in results.iter().zip([
        r#"dom mount: <p>"upgraded"</p>"#,
        r#"dom mount: <p>"fresh"</p>"#,
    ]) {
        assert_first_mount(result, expected);
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn shared_host_descriptors_are_restored_after_an_error() {
    let patch = r#"
      const key = Symbol.for("equiv-test-shared-host");
      Object.defineProperty(window.document, key, { value: 1, configurable: true });
      Object.defineProperty(globalThis, key, { value: 1, configurable: true });
      const d = Object.getOwnPropertyDescriptor(window.console, "log");
      Object.defineProperty(window.console, "log", { ...d, enumerable: !d.enumerable });
      delete globalThis.Text;
      throw new Error("after patching");
    "#;
    let check = r#"
      const key = Symbol.for("equiv-test-shared-host");
      export const App = () => <p>{!Object.hasOwn(window.document, key) &&
        !Object.hasOwn(globalThis, key) && globalThis.Text === window.Text &&
        Object.getOwnPropertyDescriptor(window.console, "log").enumerable ? "restored" : "leaked"}</p>;
    "#;
    let results = run_on_one_worker(&[
        isolation_pair("patch-shared-host", patch, patch),
        isolation_pair("check-shared-host", check, check),
    ]);
    assert!(results[0].equal(), "{:?}", results[0]);
    assert_first_mount(&results[1], r#"dom mount: <p>"restored"</p>"#);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn an_irreversible_patch_retires_the_worker() {
    let patch = r#"
      Object.defineProperty(Array, "equivTestLocked", { value: true });
      export const App = () => <p />;
    "#;
    let check = r#"
      export const App = () => <p>{Array.equivTestLocked ? "leaked" : "fresh worker"}</p>;
    "#;
    let results = run_on_one_worker(&[
        isolation_pair("lock-shared-property", patch, patch),
        isolation_pair("check-fresh-worker", check, check),
    ]);
    assert!(
        results[0]
            .crash
            .as_deref()
            .is_some_and(|message| message.contains("could not restore shared host objects")),
        "{:?}",
        results[0]
    );
    assert_first_mount(&results[1], r#"dom mount: <p>"fresh worker"</p>"#);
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
