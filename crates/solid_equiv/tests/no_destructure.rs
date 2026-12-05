//! `solid/no-destructure`'s fix against Solid 2.0.4 where the moved read can see what the
//! destructured local did not (#181, #192, #195).
//!
//! Each probe is a module whose component destructures its props or a prop's value (side A),
//! against the fix main offered there (side B, written out: each use reads the member, the
//! declaration gone). Between the destructuring and the use, code changes what the moved read
//! returns: a call given an object above the local mutates it (#181); the parent's getter builds
//! a new object at each read, and the component's mutation of the local's is lost (#192); the
//! parent shares the object with another prop or a closure the component reaches, or computes in
//! a getter, a trap or a member the component runs (#195). The local keeps `"before"`, the moved
//! read sees `"after"`: the sides differ on the first render, in every mode the harness runs. The
//! rule still reports side A, and now offers no fix there.
//!
//! Controls, where the rule's own fix (`FIX`, applied) renders the same: nothing handed on, and
//! the local's own value handed on, the parent passing object literals of data (the moved read
//! returns the object the call mutated), and a parameter's array read once by the parent.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const RULE: &str = "solid/no-destructure";

/// A probe's side B that is the rule's own fix on side A: each suggestion it makes, applied.
const FIX: &str = "<the rule's fix>";

struct Probe {
    name: &'static str,
    /// Side A: the component as written.
    once: &'static str,
    /// Side B: main's fix of side A, or [`FIX`].
    fixed: &'static str,
    /// Whether the sides differ (main's fix changed what renders); the rule then offers none.
    differs: bool,
}

const PROBES: &[Probe] = &[
    // The issue's first reproducer: `Object.assign` given the prop's value.
    Probe {
        name: "object-assign",
        once: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  Object.assign(props.inbox, { value: "after" });
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  Object.assign(props.inbox, { value: "after" });
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A helper of the module's own given the prop's value.
    Probe {
        name: "helper",
        once: r#"const INBOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props.inbox);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  mutate(props.inbox);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A method of the prop's value: `this` is the value.
    Probe {
        name: "method",
        once: r#"const INBOX = { value: "before", reset() { this.value = "after"; } };
function Mailbox(props) {
  const { value } = props.inbox;
  props.inbox.reset();
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before", reset() { this.value = "after"; } };
function Mailbox(props) {
  props.inbox.reset();
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // The props themselves handed on: above every path.
    Probe {
        name: "props",
        once: r#"const INBOX = { value: "before" };
function mutate(p) { p.inbox.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before" };
function mutate(p) { p.inbox.value = "after"; }
function Mailbox(props) {
  mutate(props);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A member written through an alias of the prop's value.
    Probe {
        name: "alias-write",
        once: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  const box = props.inbox;
  box.value = "after";
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  const box = props.inbox;
  box.value = "after";
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A member tag: the server build calls `props.inbox.View(...)`, `this` the prop's value (the
    // client calls it unbound, so the sides differ in SSR and when hydrating).
    Probe {
        name: "member-tag",
        once: r#"const INBOX = { value: "before", View() { if (this) this.value = "after"; return null; } };
function Mailbox(props) {
  const { value } = props.inbox;
  return <p><props.inbox.View />{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before", View() { if (this) this.value = "after"; return null; } };
function Mailbox(props) {
  return <p><props.inbox.View />{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // A dynamic `import()`'s specifier converted to a string (#200): `toString` runs with
    // `this` the prop's value, before the import starts.
    Probe {
        name: "import-specifier",
        once: r#"const INBOX = { value: "before", toString() { this.value = "after"; return "data:text/javascript,"; } };
function Mailbox(props) {
  const { value } = props.inbox;
  const loading = import(props.inbox).catch(() => null);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: "before", toString() { this.value = "after"; return "data:text/javascript,"; } };
function Mailbox(props) {
  const loading = import(props.inbox).catch(() => null);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // An object literal's spread hands on the value's members (#200): a member of the prop's
    // value mutated, above a deeper local.
    Probe {
        name: "object-spread-deep",
        once: r#"const INBOX = { value: { text: "before" } };
function mutate(copy) { copy.value.text = "after"; }
function Mailbox(props) {
  const { text } = props.inbox.value;
  const done = mutate({ ...props.inbox });
  return <p>{text}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        fixed: r#"const INBOX = { value: { text: "before" } };
function mutate(copy) { copy.value.text = "after"; }
function Mailbox(props) {
  const done = mutate({ ...props.inbox });
  return <p>{props.inbox.value.text}</p>;
}
export const App = () => <Mailbox inbox={INBOX} />;
"#,
        differs: true,
    },
    // #192: the parent's getter builds a new object at each read, and the component mutates
    // the local's: the moved reads each get a fresh one, without the mutation.
    Probe {
        name: "fresh-member",
        once: r#"function mutate(box) { box.text = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(value);
  return <p>{value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: String("before") } }} />;
"#,
        fixed: r#"function mutate(box) { box.text = "after"; }
function Mailbox(props) {
  mutate(props.inbox.value);
  return <p>{props.inbox.value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: String("before") } }} />;
"#,
        differs: true,
    },
    // #192, the parameter form: `items.sort()` sorts an array the moved reads never see.
    Probe {
        name: "fresh-parameter",
        once: r#"const LIST = ["b", "a"];
function Mailbox({ items, label }) {
  items.sort();
  return <p>{items.join(",")}{label}</p>;
}
export const App = () => <Mailbox items={LIST.filter(Boolean)} label={String("x")} />;
"#,
        fixed: r#"const LIST = ["b", "a"];
function Mailbox(props) {
  props.items.sort();
  return <p>{props.items.join(",")}{props.label}</p>;
}
export const App = () => <Mailbox items={LIST.filter(Boolean)} label={String("x")} />;
"#,
        differs: true,
    },
    // #195, the parameter form: a getter of the value writes it while a copy is spread, the
    // parent building the value anew at each read.
    Probe {
        name: "fresh-parameter-spread",
        once: r#"const make = () => ({ value: "before", get x() { this.value = "after"; return 1; } });
function Mailbox({ inbox, label }) {
  const copy = { ...inbox };
  return <p>{inbox.value}{label}</p>;
}
export const App = () => <Mailbox inbox={make()} label={String("x")} />;
"#,
        fixed: r#"const make = () => ({ value: "before", get x() { this.value = "after"; return 1; } });
function Mailbox(props) {
  const copy = { ...props.inbox };
  return <p>{props.inbox.value}{props.label}</p>;
}
export const App = () => <Mailbox inbox={make()} label={String("x")} />;
"#,
        differs: true,
    },
    // The control: a value read once (`items={LIST}`), the same array at every read.
    Probe {
        name: "stable-parameter",
        once: r#"const LIST = ["b", "a"];
function Mailbox({ items, label }) {
  items.sort();
  return <p>{items.join(",")}{label}</p>;
}
export const App = () => <Mailbox items={LIST} label={Math.random() > 2 ? "y" : "x"} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // #195: two props alias one object, and the component hands on the other one.
    Probe {
        name: "aliased-props",
        once: r#"const BOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props.target);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} target={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before" };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  mutate(props.target);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} target={BOX} />;
"#,
        differs: true,
    },
    // #195: a closure of the parent mutates the object, called unbound.
    Probe {
        name: "parent-closure",
        once: r#"const BOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  const bump = props.bump;
  bump();
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} bump={() => { BOX.value = "after"; }} />;
"#,
        fixed: r#"const BOX = { value: "before" };
function Mailbox(props) {
  const bump = props.bump;
  bump();
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} bump={() => { BOX.value = "after"; }} />;
"#,
        differs: true,
    },
    // #195 (the #200 review): a getter writing `this.value` while a copy is spread, the copy
    // handed on nowhere.
    Probe {
        name: "spread-getter",
        once: r#"const BOX = { value: "before", get x() { this.value = "after"; return 1; } };
function Mailbox(props) {
  const { value } = props.inbox;
  const copy = { ...props.inbox };
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before", get x() { this.value = "after"; return 1; } };
function Mailbox(props) {
  const copy = { ...props.inbox };
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // A proxy's `ownKeys` trap writing while a copy is spread.
    Probe {
        name: "spread-own-keys",
        once: r#"const TARGET = { value: "before" };
const BOX = new Proxy(TARGET, { ownKeys(t) { t.value = "after"; return Reflect.ownKeys(t); } });
function Mailbox(props) {
  const { value } = props.inbox;
  const copy = { ...props.inbox };
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const TARGET = { value: "before" };
const BOX = new Proxy(TARGET, { ownKeys(t) { t.value = "after"; return Reflect.ownKeys(t); } });
function Mailbox(props) {
  const copy = { ...props.inbox };
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // A member closing over its parent, reached through a spread copy.
    Probe {
        name: "closing-member",
        once: r#"const BOX = { value: "before", reset() { BOX.value = "after"; } };
function mutate(copy) { copy.reset(); }
function Mailbox(props) {
  const { value } = props.inbox;
  const done = mutate({ ...props.inbox });
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before", reset() { BOX.value = "after"; } };
function mutate(copy) { copy.reset(); }
function Mailbox(props) {
  const done = mutate({ ...props.inbox });
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // A getter returning `this`: a value beside the local that is the local's object.
    Probe {
        name: "getter-this",
        once: r#"const BOX = { value: "before", get self() { return this; } };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(props.inbox.self);
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        fixed: r#"const BOX = { value: "before", get self() { return this; } };
function mutate(box) { box.value = "after"; }
function Mailbox(props) {
  mutate(props.inbox.self);
  return <p>{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={BOX} />;
"#,
        differs: true,
    },
    // The same spread, the member's own local: the code gets the object the moved read returns
    // (it cannot reach `inbox` itself), so the fix is offered and renders the same.
    Probe {
        name: "object-spread-own",
        once: r#"const INBOX = { value: { text: "before" } };
function mutate(copy) { copy.value.text = "after"; copy.value = { text: "replaced" }; }
function Mailbox(props) {
  const { value } = props.inbox;
  const done = mutate({ ...props.inbox });
  return <p>{value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: "before" } }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // The local's own value handed on: the code mutates the object the moved read returns too.
    // The fix is offered and renders the same.
    Probe {
        name: "own-value",
        once: r#"const INBOX = { value: { text: "before" } };
function mutate(box) { box.text = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(value);
  return <p>{value.text}</p>;
}
export const App = () => <Mailbox inbox={{ value: { text: "before" } }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // The control: nothing is handed on, the fix is offered and renders the same.
    Probe {
        name: "control",
        once: r#"const INBOX = { value: "before" };
function Mailbox(props) {
  const { value } = props.inbox;
  console.log("rendered");
  return <p>{value}</p>;
}
export const App = () => <Mailbox inbox={{ value: "before" }} />;
"#,
        fixed: FIX,
        differs: false,
    },
];

/// The rule on `source`, a TSX module compiled for the DOM, with no type layer.
fn rule(source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

/// `source` (side A) against `other` (side B), as one case.
fn pair(name: &str, source: &str, other: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("no-destructure/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(source));
    case.variants = Some([[None, None], [Some(input(other)), None]]);
    case
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_value_handed_on_makes_the_fix_render_differently() {
    let mut failures = Vec::new();
    let mut runs: Vec<(&Probe, String)> = Vec::new();
    for probe in PROBES {
        let found = rule(probe.once);
        if found.len() != 1 {
            failures.push(format!(
                "{}: expected one report, got {found:#?}",
                probe.name
            ));
            continue;
        }
        let suggestions = &found[0].suggestions;
        if probe.fixed == FIX {
            match suggestions.as_slice() {
                [suggestion] => runs.push((probe, suggestion.apply(probe.once))),
                _ => failures.push(format!("{}: expected the rule's fix", probe.name)),
            }
        } else {
            // #181: the fix that would change what renders is withheld.
            if !suggestions.is_empty() {
                failures.push(format!("{}: the rule still offers a fix", probe.name));
            }
            runs.push((probe, probe.fixed.to_owned()));
        }
    }
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: true,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let cases: Vec<CaseInput> = runs
        .iter()
        .map(|(probe, fixed)| pair(probe.name, probe.once, fixed))
        .collect();
    for ((probe, _), result) in runs.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{}: crashed: {:?}", probe.name, result.crash));
            continue;
        }
        if result.stats["rendered"].as_bool() != Some(true) {
            failures.push(format!(
                "{}: nothing rendered: {}",
                probe.name, result.stats
            ));
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if logs.contains("\"error ") {
            failures.push(format!("{}: logged an error: {logs}", probe.name));
        }
        eprintln!(
            "{}: {:?}",
            probe.name,
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        let stale = result
            .differences
            .iter()
            .any(|difference| difference.category == "dom");
        if probe.differs != stale || (!probe.differs && !result.differences.is_empty()) {
            failures.push(format!(
                "{}: expected {}, got {:#?}",
                probe.name,
                if probe.differs {
                    "a different DOM"
                } else {
                    "no difference"
                },
                result.differences
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
