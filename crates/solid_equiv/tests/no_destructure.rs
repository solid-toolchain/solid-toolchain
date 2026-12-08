//! `solid/no-destructure`'s fix against Solid 2.0.4 where the moved read can see what the
//! destructured local did not (#181, #192, #195).
//!
//! Each probe is a module whose component destructures its props or a prop's value (side A),
//! against the fix main offered there (side B, written out: each use reads the member, the
//! declaration gone). Between the destructuring and the use, code changes what the moved read
//! returns: a call given an object above the local mutates it (#181); the parent's getter builds
//! a new object at each read, and the component's mutation of the local's is lost (#192); the
//! parent shares the object with another prop or a closure the component reaches, or computes in
//! a getter, a trap or a member the component runs (#195); the parameter's moved read runs the
//! parent's expression again, a new object, a new JSX node, a getter run once per object, plain
//! data a call changed (the review of #192/#195, B1 to B4). The sides differ on the first render
//! (the probes' `Probe::differs` record where), with no reactive write: the rule still reports
//! side A, and now offers no fix there.
//!
//! Controls, where the rule's own fix (`FIX`, applied) renders the same: nothing handed on, and
//! the local's own value handed on, the parent passing object literals of data (the moved read
//! returns the object the call mutated). The parameter's controls (an array read once by the
//! parent, a signal's read, one JSX node among them) hold main's fix written out: it renders the
//! same first, yet the rule withholds it since #247 (a key that follows a signal changes, after
//! a write, more than the attribute or text: `later_reads_the_fix_would_change`).
//!
//! Compared as lint fixes are (`solid_fuzz::fixes`): one build's server and client from one
//! source. Cross-build hydration (`A→B`, `B→A`) is printed but not held to: it breaks with any
//! change to a template, a local inserted as it is becoming a member read in an effect.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, Build, CaseInput, Config, run, run_in};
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
    // The #200-family review B1: a getter of a value the parent builds anew at each read,
    // read twice: once per object with the fix.
    Probe {
        name: "getter-per-read",
        once: r#"const make = () => ({ n: 0, get value() { this.n++; return "v" + this.n; } });
function Mailbox({ inbox }) {
  return <p>{inbox.value}|{inbox.value}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        fixed: r#"const make = () => ({ n: 0, get value() { this.n++; return "v" + this.n; } });
function Mailbox(props) {
  return <p>{props.inbox.value}|{props.inbox.value}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        differs: true,
    },
    // B1: a proxy's `has` trap, run once per object with the fix.
    Probe {
        name: "has-trap-per-read",
        once: r#"const make = () => new Proxy({}, { has(t) { const was = !!t.seen; t.seen = true; return was; } });
function Mailbox({ inbox }) {
  return <p>{String("x" in inbox)}{String("x" in inbox)}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        fixed: r#"const make = () => new Proxy({}, { has(t) { const was = !!t.seen; t.seen = true; return was; } });
function Mailbox(props) {
  return <p>{String("x" in props.inbox)}{String("x" in props.inbox)}</p>;
}
export const App = () => <Mailbox inbox={make()} />;
"#,
        differs: true,
    },
    // B2: identity through an alias, a literal the parent passes behind a getter (exported: the
    // in-module site alone is constant, and not reported).
    Probe {
        name: "alias-identity",
        once: r#"const ROW = { id: "a" };
export function Mailbox({ item }) {
  const initial = item;
  return <p>{String(item === initial)}</p>;
}
export const App = () => <Mailbox item={{ id: ROW.id }} />;
"#,
        fixed: r#"const ROW = { id: "a" };
export function Mailbox(props) {
  const initial = props.item;
  return <p>{String(props.item === initial)}</p>;
}
export const App = () => <Mailbox item={{ id: ROW.id }} />;
"#,
        differs: true,
    },
    // B3: JSX children rendered twice: one node moves, two do not.
    Probe {
        name: "children-twice",
        once: r#"function Twice({ children }) {
  return <><div>{children}</div><div>{children}</div></>;
}
export const App = () => <Twice><b>x</b></Twice>;
"#,
        fixed: r#"function Twice(props) {
  return <><div>{props.children}</div><div>{props.children}</div></>;
}
export const App = () => <Twice><b>x</b></Twice>;
"#,
        differs: true,
    },
    // B3: a JSX-valued prop rendered twice.
    Probe {
        name: "jsx-prop-twice",
        once: r#"function Twice({ icon }) {
  return <><div>{icon}</div><div>{icon}</div></>;
}
export const App = () => <Twice icon={<b>x</b>} />;
"#,
        fixed: r#"function Twice(props) {
  return <><div>{props.icon}</div><div>{props.icon}</div></>;
}
export const App = () => <Twice icon={<b>x</b>} />;
"#,
        differs: true,
    },
    // B4: a call of the component's changes plain data the parent's getter reads (no
    // reactive write).
    Probe {
        name: "call-changes-plain-data",
        once: r#"const BOX = { inner: "before" };
function Mailbox({ inbox, swap }) {
  swap();
  return <p>{inbox}</p>;
}
export const App = () => <Mailbox inbox={BOX.inner} swap={() => { BOX.inner = "after"; }} />;
"#,
        fixed: r#"const BOX = { inner: "before" };
function Mailbox(props) {
  props.swap();
  return <p>{props.inbox}</p>;
}
export const App = () => <Mailbox inbox={BOX.inner} swap={() => { BOX.inner = "after"; }} />;
"#,
        differs: true,
    },
    // The control: a signal's read at the one render site, the same object at every read
    // until a reactive write; identity, two reads and a hand-off render the same.
    Probe {
        name: "signal-parameter",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ value: "v" });
export { setBox };
function mutate(b) { b.value = "after"; }
function Mailbox({ inbox }) {
  const initial = inbox;
  mutate(inbox);
  return <p>{inbox.value}|{String(inbox === initial)}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ value: "v" });
export { setBox };
function mutate(b) { b.value = "after"; }
function Mailbox(props) {
  const initial = props.inbox;
  mutate(props.inbox);
  return <p>{props.inbox.value}|{String(props.inbox === initial)}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        differs: false,
    },
    // Controls of the self-review: values the same at every read. A value passed plain whose
    // getter counts: the same object either way, its getter run as often.
    Probe {
        name: "plain-getter-object",
        once: r#"import { createSignal } from "solid-js";
const OBJ = { n: 0, get value() { this.n++; return "v" + this.n; } };
const [label, setLabel] = createSignal("x");
export { setLabel };
function Mailbox({ inbox, label }) {
  const initial = inbox;
  return <p>{inbox.value}|{inbox.value}|{String(inbox === initial)}{label}</p>;
}
export const App = () => <Mailbox inbox={OBJ} label={label()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const OBJ = { n: 0, get value() { this.n++; return "v" + this.n; } };
const [label, setLabel] = createSignal("x");
export { setLabel };
function Mailbox(props) {
  const initial = props.inbox;
  return <p>{props.inbox.value}|{props.inbox.value}|{String(props.inbox === initial)}{props.label}</p>;
}
export const App = () => <Mailbox inbox={OBJ} label={label()} />;
"#,
        differs: false,
    },
    // A signal holding an object whose getter counts, compared and read twice.
    Probe {
        name: "signal-object-getter",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ n: 0, get value() { this.n++; return "v" + this.n; } });
export { setBox };
function Mailbox({ inbox }) {
  const initial = inbox;
  return <p>{inbox.value}|{inbox.value}|{String(inbox === initial)}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ n: 0, get value() { this.n++; return "v" + this.n; } });
export { setBox };
function Mailbox(props) {
  const initial = props.inbox;
  return <p>{props.inbox.value}|{props.inbox.value}|{String(props.inbox === initial)}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        differs: false,
    },
    // A signal holding one JSX node, inserted twice: the same node at every read, the same in
    // the client, SSR and same-build hydration. The local is inserted as it is and the member
    // read in an effect, so one build's markup hydrates apart under the other's client, as for
    // any template change; no fix is held to cross-build hydration (`solid_fuzz::fixes`), and
    // neither are these probes (`same_build`). Kept.
    Probe {
        name: "signal-jsx-twice",
        once: r#"import { createSignal } from "solid-js";
function Twice({ icon }) {
  return <><div>{icon}</div><div>{icon}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
function Twice(props) {
  return <><div>{props.icon}</div><div>{props.icon}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        differs: false,
    },
    // One DOM node inserted at two places through an alias, a function, two render sites, the
    // parent passing it twice: the same in every same-build mode. Kept.
    Probe {
        name: "alias-jsx-twice",
        once: r#"import { createSignal } from "solid-js";
function Twice({ icon }) {
  const again = icon;
  return <><div>{icon}</div><div>{again}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
function Twice(props) {
  const again = props.icon;
  return <><div>{props.icon}</div><div>{again}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        differs: false,
    },
    // Read inside a function written in place: withheld since #224 (such a function may run
    // after a write of the signal), though this one runs at once and renders the same.
    Probe {
        name: "call-jsx-twice",
        once: r#"import { createSignal } from "solid-js";
function Twice({ icon }) {
  return <><div>{icon}</div><div>{(() => icon)()}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
function Twice(props) {
  return <><div>{props.icon}</div><div>{(() => props.icon)()}</div></>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Twice icon={icon()} />;
};
"#,
        differs: false,
    },
    Probe {
        name: "signal-jsx-two-sites",
        once: r#"import { createSignal } from "solid-js";
function Once({ icon }) {
  return <div>{icon}</div>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <><Once icon={icon()} /><Once icon={icon()} /></>;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
function Once(props) {
  return <div>{props.icon}</div>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <><Once icon={icon()} /><Once icon={icon()} /></>;
};
"#,
        differs: false,
    },
    Probe {
        name: "plain-jsx-two-sites",
        once: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
function Once({ icon, label }) {
  return <div>{icon}{label}</div>;
}
export const App = () => {
  const node = <b>x</b>;
  return <><Once icon={node} label={s()} /><Once icon={node} label={s()} /></>;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
function Once(props) {
  return <div>{props.icon}{props.label}</div>;
}
export const App = () => {
  const node = <b>x</b>;
  return <><Once icon={node} label={s()} /><Once icon={node} label={s()} /></>;
};
"#,
        differs: false,
    },
    // A signal holding a node, inserted once at one site. Kept.
    Probe {
        name: "signal-jsx-once",
        once: r#"import { createSignal } from "solid-js";
function Once({ icon }) {
  return <div>{icon}</div>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Once icon={icon()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
function Once(props) {
  return <div>{props.icon}</div>;
}
export const App = () => {
  const [icon, setIcon] = createSignal(<b>x</b>);
  return <Once icon={icon()} />;
};
"#,
        differs: false,
    },
    // A primitive signal inserted as it is, twice, at two render sites: text, never a shared
    // node. Kept.
    Probe {
        name: "primitive-signal-inserted-twice",
        once: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
function Twice({ label }) {
  const again = label;
  return <><div>{label}</div><div>{label}{again}</div></>;
}
export const App = () => <><Twice label={s()} /><Twice label={s()} /></>;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
function Twice(props) {
  const again = props.label;
  return <><div>{props.label}</div><div>{props.label}{again}</div></>;
}
export const App = () => <><Twice label={s()} /><Twice label={s()} /></>;
"#,
        differs: false,
    },
    // A spread of the module's object at the tag: the moved read runs `P.inbox` again, after a
    // call wrote it (#195, the shape of B4 through a spread). Withheld: a binding's spread gives
    // no stable key.
    Probe {
        name: "site-spread-binding",
        once: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
const P = { inbox: "before" };
function A({ inbox, swap, n }) {
  swap();
  return <p>{inbox}{n}</p>;
}
export const App = () => <A {...P} swap={() => { P.inbox = "after"; }} n={s()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
export { setS };
const P = { inbox: "before" };
function A(props) {
  props.swap();
  return <p>{props.inbox}{props.n}</p>;
}
export const App = () => <A {...P} swap={() => { P.inbox = "after"; }} n={s()} />;
"#,
        differs: true,
    },
    // Several text children once the transform drops a comment or `{}` (the C1 review's round
    // 3): `get children() { return ["A", "B"]; }`, a new array at each read, so the moved read
    // is not the local's object. No fix.
    Probe {
        name: "children-text-split-by-comment",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box({ children, label }) {
  const initial = children;
  return <p>{String(children === initial)}|{label}</p>;
}
export const App = () => <Box label={label()}>A{/* c */}B</Box>;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box(props) {
  const initial = props.children;
  return <p>{String(props.children === initial)}|{props.label}</p>;
}
export const App = () => <Box label={label()}>A{/* c */}B</Box>;
"#,
        differs: true,
    },
    Probe {
        name: "children-text-split-by-empty-expression",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box({ children, label }) {
  children.push("!");
  return <p>{children}|{label}</p>;
}
export const App = () => <Box label={label()}>A{}B</Box>;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box(props) {
  props.children.push("!");
  return <p>{props.children}|{props.label}</p>;
}
export const App = () => <Box label={label()}>A{}B</Box>;
"#,
        differs: true,
    },
    // The control: one text child, `children: "AB"`, the same string at every read.
    Probe {
        name: "children-one-text",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box({ children, label }) {
  const initial = children;
  return <p>{String(children === initial)}|{label}</p>;
}
export const App = () => <Box label={label()}>AB</Box>;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Box(props) {
  const initial = props.children;
  return <p>{String(props.children === initial)}|{props.label}</p>;
}
export const App = () => <Box label={label()}>AB</Box>;
"#,
        differs: false,
    },
    // A function child, passed plain, called twice.
    Probe {
        name: "children-function",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
let calls = 0;
function List({ children, label }) {
  return <p>{children(1)}{children(2)}{label}</p>;
}
export const App = () => <List label={label()}>{(n) => <i>{n}:{++calls}</i>}</List>;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
let calls = 0;
function List(props) {
  return <p>{(0, props.children)(1)}{(0, props.children)(2)}{props.label}</p>;
}
export const App = () => <List label={label()}>{(n) => <i>{n}:{++calls}</i>}</List>;
"#,
        differs: false,
    },
    // A reactive write in the component's setup before the moved read: the fix shows the
    // signal's value now ("after"), the source the one read before the write. A difference
    // from a reactive write, which the fix may follow (the owner's ruling): offered.
    Probe {
        name: "signal-written-in-setup",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal("before");
function Mailbox({ inbox }) {
  setBox("after");
  return <p>{inbox}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal("before");
function Mailbox(props) {
  setBox("after");
  return <p>{props.inbox}</p>;
}
export const App = () => <Mailbox inbox={box()} />;
"#,
        differs: true,
    },
    // The same node passed plain, inserted twice: kept as above.
    Probe {
        name: "plain-jsx-twice",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Twice({ icon, label }) {
  return <><div>{icon}</div><div>{icon}</div>{label}</>;
}
export const App = () => {
  const node = <b>x</b>;
  return <Twice icon={node} label={label()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Twice(props) {
  return <><div>{props.icon}</div><div>{props.icon}</div>{props.label}</>;
}
export const App = () => {
  const node = <b>x</b>;
  return <Twice icon={node} label={label()} />;
};
"#,
        differs: false,
    },
    // Inserted once: the same in every mode.
    Probe {
        name: "plain-jsx-once",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function One({ icon, label }) {
  return <div>{icon}{label}</div>;
}
export const App = () => {
  const node = <b>x</b>;
  return <One icon={node} label={label()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function One(props) {
  return <div>{props.icon}{props.label}</div>;
}
export const App = () => {
  const node = <b>x</b>;
  return <One icon={node} label={label()} />;
};
"#,
        differs: false,
    },
    // A node passed on once as a component's child: the same in every mode.
    Probe {
        name: "component-child-once",
        once: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Frame(props) { return <section>{props.children}</section>; }
function One({ icon, label }) {
  return <Frame>{icon}{label}</Frame>;
}
export const App = () => {
  const node = <b>x</b>;
  return <One icon={node} label={label()} />;
};
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Frame(props) { return <section>{props.children}</section>; }
function One(props) {
  return <Frame>{props.icon}{props.label}</Frame>;
}
export const App = () => {
  const node = <b>x</b>;
  return <One icon={node} label={label()} />;
};
"#,
        differs: false,
    },
    // A literal spread at the render site, of a signal's read and a constant: evaluated again at
    // each read, the same values.
    Probe {
        name: "site-spread-stable",
        once: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ value: "v" });
export { setBox };
function Mailbox({ inbox, n }) {
  const initial = inbox;
  return <p>{inbox.value}{n}{String(inbox === initial)}</p>;
}
export const App = () => <Mailbox {...{ inbox: box(), n: 1 }} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const [box, setBox] = createSignal({ value: "v" });
export { setBox };
function Mailbox(props) {
  const initial = props.inbox;
  return <p>{props.inbox.value}{props.n}{String(props.inbox === initial)}</p>;
}
export const App = () => <Mailbox {...{ inbox: box(), n: 1 }} />;
"#,
        differs: false,
    },
    // The control: a value read once (`items={LIST}`), the same array at every read.
    Probe {
        name: "stable-parameter",
        once: r#"import { createSignal } from "solid-js";
const LIST = ["b", "a"];
const [label, setLabel] = createSignal("x");
export { setLabel };
function Mailbox({ items, label }) {
  items.sort();
  return <p>{items.join(",")}{label}</p>;
}
export const App = () => <Mailbox items={LIST} label={label()} />;
"#,
        fixed: r#"import { createSignal } from "solid-js";
const LIST = ["b", "a"];
const [label, setLabel] = createSignal("x");
export { setLabel };
function Mailbox(props) {
  props.items.sort();
  return <p>{props.items.join(",")}{props.label}</p>;
}
export const App = () => <Mailbox items={LIST} label={label()} />;
"#,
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
    // (it cannot reach `inbox` itself), so the fix is offered and renders the same. (Not a
    // member `text` written: a script's `text` is code, and F4 then vouches for no built-in,
    // which withholds the fix: #350.)
    Probe {
        name: "object-spread-own",
        once: r#"const INBOX = { value: { note: "before" } };
function mutate(copy) { copy.value.note = "after"; copy.value = { note: "replaced" }; }
function Mailbox(props) {
  const { value } = props.inbox;
  const done = mutate({ ...props.inbox });
  return <p>{value.note}</p>;
}
export const App = () => <Mailbox inbox={{ value: { note: "before" } }} />;
"#,
        fixed: FIX,
        differs: false,
    },
    // The local's own value handed on: the code mutates the object the moved read returns too.
    // The fix is offered and renders the same.
    Probe {
        name: "own-value",
        once: r#"const INBOX = { value: { note: "before" } };
function mutate(box) { box.note = "after"; }
function Mailbox(props) {
  const { value } = props.inbox;
  mutate(value);
  return <p>{value.note}</p>;
}
export const App = () => <Mailbox inbox={{ value: { note: "before" } }} />;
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
        // An error only cross-build hydration logs is not held to (below).
        let cross_build_error = result.differences.iter().any(|difference| {
            difference.category == "error"
                && (difference.scenario.contains("A→B") || difference.scenario.contains("B→A"))
        });
        if logs.contains("\"error ") && !cross_build_error {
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
        // One build's server and client come from one source: hydrating one build's markup with
        // the other's client breaks with any template change, which no fix is held to (as
        // `solid_fuzz::fixes` runs fixes).
        let same_build: Vec<_> = result
            .differences
            .iter()
            .filter(|difference| {
                !difference.scenario.contains("A→B") && !difference.scenario.contains("B→A")
            })
            .collect();
        let stale = same_build
            .iter()
            .any(|difference| difference.category == "dom");
        if probe.differs != stale || (!probe.differs && !same_build.is_empty()) {
            failures.push(format!(
                "{}: expected {}, got {:#?}",
                probe.name,
                if probe.differs {
                    "a different DOM"
                } else {
                    "no difference"
                },
                same_build
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #262, ruling M: the rule's dead forms (`solid_check/tests/no_destructure.rs`, `DEAD_FORMS`:
/// the same table) and their twins a token apart, each with the bank's reach markers
/// (`bank::instrument`: `__reach_site = 1` right after the destructuring, `__reach_host = 1` at
/// the module's end), run in the client DOM, SSR, hydratable SSR and hydration, production and
/// development. Each dead form the rule leaves silent never reaches the site, each twin the rule
/// reports reaches it in every run. Then the dead forms still reported, which no fact proves
/// (their runs recorded: never, or in one build only).
const DEAD_FORMS: &[(&str, [&str; 4], [&str; 4])] = &[
    (
        "PBM",
        ["", "", "<Show when={false}>TAG</Show>", ""],
        ["", "", "<Show when={true}>TAG</Show>", ""],
    ),
    (
        "PBM",
        ["", "", "{false && TAG}", ""],
        ["", "", "{true && TAG}", ""],
    ),
    (
        "P",
        ["", "", "{false ? TAG : null}", ""],
        ["", "", "{true ? TAG : null}", ""],
    ),
    (
        "P",
        [
            "",
            "",
            "<Switch><Match when={false}>TAG</Match></Switch>",
            "",
        ],
        [
            "",
            "",
            "<Switch><Match when={true}>TAG</Match></Switch>",
            "",
        ],
    ),
    (
        "BM",
        ["", "return;", "TAG", ""],
        ["", "if (false) return;", "TAG", ""],
    ),
    (
        "B",
        ["", "if (true) return null;", "TAG", ""],
        ["", "if (false) return null;", "TAG", ""],
    ),
    (
        "BM",
        ["", "null.x;", "TAG", ""],
        ["", "void null;", "TAG", ""],
    ),
    (
        "B",
        ["", "throw new Error(\"x\");", "TAG", ""],
        ["", "if (false) throw new Error(\"x\");", "TAG", ""],
    ),
    (
        "BM",
        [
            "const boom = () => { throw new Error(\"x\"); };",
            "boom();",
            "TAG",
            "",
        ],
        [
            "const boom = () => { if (false) throw new Error(\"x\"); };",
            "boom();",
            "TAG",
            "",
        ],
    ),
    ("P", ["", "", "APP_NULL", ""], ["", "", "APP_VOID", ""]),
    ("PBM", ["", "", "", ""], ["", "", "TAG", ""]),
    (
        "PB",
        ["const Wrap = (p) => <div />;", "", "<Wrap>TAG</Wrap>", ""],
        [
            "const Wrap = (p) => <div>{p.children}</div>;",
            "",
            "<Wrap>TAG</Wrap>",
            "",
        ],
    ),
    (
        "PB",
        ["", "", "<For each={[]}>{() => TAG}</For>", ""],
        ["", "", "<For each={[1]}>{() => TAG}</For>", ""],
    ),
    (
        "PB",
        ["const make = () => TAG;", "", "", ""],
        ["const make = () => TAG;", "", "{make()}", ""],
    ),
];

/// The probe of [`DEAD_FORMS`] in `form`, `SITE` after the destructuring, `HOST` at the end.
fn dead_form_probe(form: char, [module, pre, app, post]: [&str; 4]) -> String {
    let tag = if form == 'M' {
        "<C inbox={{ value: n() }} />"
    } else {
        "<C label={n()} />"
    };
    let component = match form {
        'P' => "const C = ({ label }) => {\n  SITE\n  return <div>{label}</div>;\n};".to_owned(),
        'B' => format!(
            "const C = (props) => {{\n  {pre}\n  const {{ label }} = props;\n  SITE\n  return <div>{{label}}</div>;\n}};"
        ),
        _ => format!(
            "const C = (props) => {{\n  {pre}\n  const {{ value }} = props.inbox;\n  SITE\n  return <div>{{value}}</div>;\n}};"
        ),
    };
    let app = match app {
        "APP_NULL" => {
            "export const App = () => {\n  null.x;\n  return <main>TAG</main>;\n};".to_owned()
        }
        "APP_VOID" => {
            "export const App = () => {\n  void null;\n  return <main>TAG</main>;\n};".to_owned()
        }
        app => format!(
            "export const App = () => <main>{app}<button onClick={{() => setN(\"c\")}}>w</button></main>;"
        ),
    };
    format!(
        "// @ts-nocheck\nimport {{ createSignal, For, Match, Show, Switch }} from \"solid-js\";\nimport {{ isServer }} from \"@solidjs/web\";\nconst [n, setN] = createSignal(\"a\");\n{module}\n{component}\n{app}\n{post}\nHOST\n"
    )
    .replace("TAG", tag)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dead_forms_never_destructure() {
    // (probe, reported, the site's runs per scenario: client, SSR, hydratable SSR, hydration).
    let mut probes: Vec<(String, bool, [bool; 4])> = Vec::new();
    for (forms, dead, twin) in DEAD_FORMS {
        for form in forms.chars() {
            probes.push((dead_form_probe(form, *dead), false, [false; 4]));
            probes.push((dead_form_probe(form, *twin), true, [true; 4]));
        }
    }
    // Still reported: a TDZ read before (Vite's default build deletes it), a sibling component
    // that throws (solid-refresh may catch it), the server's alone, the client's alone, and a
    // module that throws at load where no bundler is attested (webpack under its defaults
    // hands a later import the exports of a module that threw: `solid_check`'s
    // `a_module_that_throws_at_load`).
    let tdz = dead_form_probe('B', ["", "later;", "TAG", ""])
        .replace("return <div>", "const later = 1;\n  return <div>");
    let boom = dead_form_probe(
        'P',
        [
            "const Boom = () => { throw new Error(\"x\"); };",
            "",
            "<Boom />TAG",
            "",
        ],
    );
    let server = dead_form_probe('P', ["", "", "{isServer ? TAG : null}", ""]);
    let client = dead_form_probe('B', ["", "", "{!isServer ? TAG : null}", ""]);
    probes.push((tdz, true, [false; 4]));
    probes.push((
        dead_form_probe('P', ["", "", "TAG", "null.x;"]),
        true,
        [false; 4],
    ));
    probes.push((boom, true, [false; 4]));
    probes.push((server, true, [false, true, true, false]));
    probes.push((client, true, [true, false, false, true]));

    let mut failures = Vec::new();
    for (source, reported, _) in &probes {
        let plain = source.replace("  SITE\n", "").replace("HOST\n", "");
        if rule(&plain).is_empty() == *reported {
            failures.push(format!(
                "the rule reports it: {}, the probe says {reported}\n{plain}",
                !reported
            ));
        }
    }
    let cases: Vec<CaseInput> = probes
        .iter()
        .enumerate()
        .map(|(at, (source, ..))| {
            let marked = solid_equiv::bank::instrument(
                &source
                    .replace("SITE", "__reach_site = 1;")
                    .replace("HOST", "__reach_host = 1;"),
            );
            pair(&format!("dead-{at}"), &marked, &marked)
        })
        .collect();
    for (build, spec) in [
        (Build::Production, "ours"),
        (Build::Development, "ours+dev=true"),
    ] {
        let backend = Backend::parse(spec).unwrap();
        let config = Config {
            a: &backend,
            b: &backend,
            threads: 3,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        for ((source, _, expected), result) in probes.iter().zip(run_in(&cases, &config, build)) {
            let logs = result.logs.as_ref().and_then(|logs| logs.as_object());
            let Some(logs) = logs.filter(|_| result.crash.is_none()) else {
                failures.push(format!("{build:?}: no runs ({:?})\n{source}", result.crash));
                continue;
            };
            let mut runs = 0;
            for (run, entries) in logs.iter().filter(|(run, _)| run.contains(" a:")) {
                let reach = entries
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.as_str()?.strip_prefix("order log reach "))
                    .next()
                    .unwrap_or("none");
                let scenario = ["a:dom ", "a:ssr ", "a:ssrH ", "a:domH "]
                    .iter()
                    .position(|scenario| run.contains(scenario));
                let Some(scenario) = scenario else {
                    failures.push(format!("{build:?} {run}: an unknown run"));
                    continue;
                };
                runs += 1;
                if reach.ends_with("site=1") != expected[scenario] {
                    failures.push(format!(
                        "{build:?} {run}: {reach}, the probe says {}\n{source}",
                        expected[scenario]
                    ));
                }
            }
            if runs != 5 {
                failures.push(format!("{build:?}: {runs} runs, not 5\n{source}"));
            }
        }
    }
    eprintln!("no-destructure dead forms: {} probes", probes.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #247: what main's parameter fix (`open` read as `props.open`) changes after a write of the
/// signal the key follows, beyond the attribute or text following the prop. Each twin is two
/// modules run with the harness's update step (timers fired in order, then each element's
/// events): `(name, a, b, beyond)`, where `beyond` says whether the sides differ in more than
/// the DOM the fix is for.
///
/// - **Observers and patches** (side A as written, side B main's fix): a `MutationObserver`
///   named by a computed key and a patched `Element.prototype.setAttribute` log at the update,
///   in B only (`console`). The patch logs to the console of the run that loaded it: a worker
///   runs every case in one window, whose prototypes a run does not put back, and a patch left
///   there would log into a later case's run. The control, the same component with nothing observing, differs in
///   the DOM alone: the update the fix is for.
/// - **Falsy `style`, a `children` attribute** (both sides the fixed component, both ending with
///   the same prop): A reaches it through the falsy value, B through a truthy one. Were the fix
///   only "the attribute follows the prop", they would end alike: the falsy `style` removes the
///   attribute and puts it back last (another attribute order than the first render's); the
///   `children` attribute's empty string removes the text node and inserts a new one (a node
///   held from the first render is gone). The controls, a truthy `style` and a non-empty text
///   child, end alike.
///
/// The rule reports each side-A component and offers no fix (`solid_check`'s
/// `later_reads_the_fix_would_change_withhold_it`). The member fix, kept, reads only what the
/// tag passed plain or constant: a write elsewhere changes nothing it reads, and the sides
/// differ in nothing, the DOM included (`member-kept`; the order of its DOM calls:
/// `a_patched_built_in_sees_the_member_fix`).
const LATER: &[(&str, &str, &str, bool)] = &[
    (
        "observer-computed",
        r#"import { createSignal } from "solid-js";
new globalThis["Mutation" + "Observer"](() => console.log("mutated")).observe(document, { attributes: true, subtree: true });
const [o, setO] = createSignal(false);
setTimeout(() => setO(true));
const Child = ({ open }) => <i title={open ? "a" : "b"}>x</i>;
export const App = () => <main><Child open={o()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
new globalThis["Mutation" + "Observer"](() => console.log("mutated")).observe(document, { attributes: true, subtree: true });
const [o, setO] = createSignal(false);
setTimeout(() => setO(true));
const Child = (props) => <i title={props.open ? "a" : "b"}>x</i>;
export const App = () => <main><Child open={o()} /></main>;
"#,
        true,
    ),
    (
        "patched-set-attribute",
        r#"import { createSignal } from "solid-js";
const say = console.log.bind(console);
const set = Element.prototype.setAttribute;
Element.prototype.setAttribute = function (n, v) { say("set", n, v); return set.call(this, n, v); };
const [o, setO] = createSignal(false);
setTimeout(() => setO(true));
const Child = ({ open }) => <i data-x={open ? "a" : "b"}>x</i>;
export const App = () => <main><Child open={o()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const say = console.log.bind(console);
const set = Element.prototype.setAttribute;
Element.prototype.setAttribute = function (n, v) { say("set", n, v); return set.call(this, n, v); };
const [o, setO] = createSignal(false);
setTimeout(() => setO(true));
const Child = (props) => <i data-x={props.open ? "a" : "b"}>x</i>;
export const App = () => <main><Child open={o()} /></main>;
"#,
        true,
    ),
    (
        "control",
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(false);
setTimeout(() => setO(true));
const Child = ({ open }) => <i title={open ? "a" : "b"}>x</i>;
export const App = () => <main><Child open={o()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(false);
setTimeout(() => setO(true));
const Child = (props) => <i title={props.open ? "a" : "b"}>x</i>;
export const App = () => <main><Child open={o()} /></main>;
"#,
        false,
    ),
    (
        "style-falsy",
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(true);
setTimeout(() => setO(false));
setTimeout(() => setO(true));
const Child = (props) => <i style={props.open ? "color: red" : ""} title={props.open ? "a" : "b"}>x</i>;
setTimeout(() => console.log("order", document.querySelector("i")?.getAttributeNames().join(",")));
export const App = () => <main><Child open={o()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(true);
setTimeout(() => setO(true));
setTimeout(() => setO(true));
const Child = (props) => <i style={props.open ? "color: red" : ""} title={props.open ? "a" : "b"}>x</i>;
setTimeout(() => console.log("order", document.querySelector("i")?.getAttributeNames().join(",")));
export const App = () => <main><Child open={o()} /></main>;
"#,
        true,
    ),
    (
        "style-truthy-control",
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(true);
setTimeout(() => setO(false));
setTimeout(() => setO(true));
const Child = (props) => <i style={props.open ? "color: red" : "color: blue"} title={props.open ? "a" : "b"}>x</i>;
setTimeout(() => console.log("order", document.querySelector("i")?.getAttributeNames().join(",")));
export const App = () => <main><Child open={o()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(true);
setTimeout(() => setO(true));
setTimeout(() => setO(true));
const Child = (props) => <i style={props.open ? "color: red" : "color: blue"} title={props.open ? "a" : "b"}>x</i>;
setTimeout(() => console.log("order", document.querySelector("i")?.getAttributeNames().join(",")));
export const App = () => <main><Child open={o()} /></main>;
"#,
        false,
    ),
    (
        "children-attribute",
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(false);
let held;
setTimeout(() => setO(true));
setTimeout(() => setO(false));
setTimeout(() => console.log("same node", held === document.querySelector("i")?.firstChild));
const Child = (props) => <i ref={(el) => queueMicrotask(() => { held = el.firstChild; })} children={props.open ? "" : "b"} />;
export const App = () => <main><Child open={o()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(false);
let held;
setTimeout(() => setO(false));
setTimeout(() => setO(false));
setTimeout(() => console.log("same node", held === document.querySelector("i")?.firstChild));
const Child = (props) => <i ref={(el) => queueMicrotask(() => { held = el.firstChild; })} children={props.open ? "" : "b"} />;
export const App = () => <main><Child open={o()} /></main>;
"#,
        true,
    ),
    (
        "children-text-control",
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(false);
let held;
setTimeout(() => setO(true));
setTimeout(() => setO(false));
setTimeout(() => console.log("same node", held === document.querySelector("i")?.firstChild));
const Child = (props) => <i ref={(el) => queueMicrotask(() => { held = el.firstChild; })} children={props.open ? "c" : "b"} />;
export const App = () => <main><Child open={o()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const [o, setO] = createSignal(false);
let held;
setTimeout(() => setO(false));
setTimeout(() => setO(false));
setTimeout(() => console.log("same node", held === document.querySelector("i")?.firstChild));
const Child = (props) => <i ref={(el) => queueMicrotask(() => { held = el.firstChild; })} children={props.open ? "c" : "b"} />;
export const App = () => <main><Child open={o()} /></main>;
"#,
        false,
    ),
    (
        "member-kept",
        r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
setTimeout(() => setS("y"));
function Mailbox(props) {
  const { value } = props.inbox;
  return <p title={props.label}>{value}</p>;
}
export const App = () => <Mailbox inbox={{ value: "v" }} label={s()} />;
"#,
        "<the rule's fix>",
        false,
    ),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn later_reads_the_fix_would_change() {
    let mut failures = Vec::new();
    let mut runs: Vec<(&str, String, String, bool)> = Vec::new();
    for &(name, a, b, beyond) in LATER {
        // Each destructured side is reported with no fix; the member fix is kept.
        if a.contains("({ open })") {
            let found = rule(a);
            if found.len() != 1 || !found[0].suggestions.is_empty() {
                failures.push(format!("{name}: expected a report, no fix: {found:#?}"));
            }
        }
        let b = if b == FIX {
            match rule(a).as_slice() {
                [found] if found.suggestions.len() == 1 => found.suggestions[0].apply(a),
                found => {
                    failures.push(format!("{name}: expected the member fix: {found:#?}"));
                    continue;
                }
            }
        } else {
            b.to_owned()
        };
        runs.push((name, a.to_owned(), b, beyond));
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
        .map(|(name, a, b, _)| pair(name, a, b))
        .collect();
    for ((name, _, _, beyond), result) in runs.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{name}: crashed: {:?}", result.crash));
            continue;
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if result.stats["rendered"].as_bool() != Some(true) || logs.contains("\"error ") {
            failures.push(format!("{name}: did not render cleanly: {logs}"));
        }
        // One build's server and client from one source (cross-build hydration is not held to,
        // as above).
        let same_build: Vec<_> = result
            .differences
            .iter()
            .filter(|difference| {
                !difference.scenario.contains("A→B") && !difference.scenario.contains("B→A")
            })
            .collect();
        eprintln!(
            "{name}: {:?}",
            same_build
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        // Side A as written against main's fix: the DOM the update changes is the fix's
        // purpose. Both sides fixed (style, children): what the probes log (the attribute
        // order, which the harness's DOM text sorts; whether the first render's text node is
        // still there) tells them apart. A `style` written again reads back as its CSSOM text
        // (`color: red;`) where hydration kept the server's (`color: red`): a DOM difference
        // the truthy control shows too, not the one at stake.
        let more = same_build
            .iter()
            .any(|difference| difference.category != "dom");
        // The member fix kept: nothing differs, the DOM included (#350). Its read is below a
        // literal no write changes, so the update the twin makes reaches the same attribute
        // under both forms.
        if *name == "member-kept" && !same_build.is_empty() {
            failures.push(format!(
                "{name}: expected no difference, got {same_build:#?}"
            ));
            continue;
        }
        if more != *beyond {
            failures.push(format!(
                "{name}: expected {}, got {same_build:#?}",
                if *beyond {
                    "a difference beyond the updated DOM"
                } else {
                    "none beyond the updated DOM"
                }
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// What each run logs of its DOM calls, in order: the attributes set and the nodes inserted,
/// by patches of `Element.prototype.setAttribute` and `Node.prototype.insertBefore` and
/// `appendChild` (a `MutationObserver` sees nothing of it: the runtime builds the element
/// before it is in the document). Each patch wraps the realm's own method and binds the run's
/// console at load. The observer leaves out the harness's own appends to `<body>`.
const OBSERVE: &str = "const say = console.log.bind(console);\nconst E = Element.prototype, N = Node.prototype;\nconst set = E.__set || (E.__set = E.setAttribute);\nconst before = N.__before || (N.__before = N.insertBefore);\nconst append = N.__append || (N.__append = N.appendChild);\nconst log = (parent, node) => { if (parent !== document.body) say(\"insert\", node.nodeName); };\nE.setAttribute = function (n, v) { say(\"set\", n, v); return set.call(this, n, v); };\nN.insertBefore = function (node, next) { log(this, node); return before.call(this, node, next); };\nN.appendChild = function (node) { log(this, node); return append.call(this, node); };\n";

/// #350: the member fix turns a local written when the element is built (`title={title}`,
/// `{value}`) into a member read in an effect. With constant props the DOM ends the same, but
/// the first render calls the DOM in another order (`title` set after `data-a`) and runs more
/// of the runtime (the effect's `Array.prototype.push` calls). Side A destructures, side B is
/// main's fix written out, both under the same patch: they differ in what the patch logs and
/// in nothing else. The rule withholds the fix where the patch is in the module
/// (`CheckCx::builtins_intact`); without one it offers it, and the sides differ in nothing.
///
/// Then the same twins, and `LATER`'s `member-kept`, with the calls observed from another
/// module (`./observe`, unseen by F4: #350's part 2, a premise that awaits a ruling): the rule
/// offers the fix. The attribute's calls come in another order: recorded, not held to be the
/// same, until the ruling. The text's and `member-kept`'s come in the same order, its update
/// included (`observed-same`, one source on both sides, is the observer's control).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_patched_built_in_sees_the_member_fix() {
    // Each patch wraps the realm's own method and logs to the console of the run that loaded it.
    const SET: &str = "const say = console.log.bind(console);\nconst E = Element.prototype;\nconst set = E.__set || (E.__set = E.setAttribute);\nE.setAttribute = function (n, v) { say(\"set\", n, v); return set.call(this, n, v); };\n";
    const PUSH: &str = "const A = Array.prototype;\nconst push = A.__push || (A.__push = A.push);\nlet pushes = 0;\nA.push = function (...a) { pushes++; return push.apply(this, a); };\nsetTimeout(() => console.log(\"pushes\", pushes));\n";
    const ATTRIBUTE: (&str, &str) = (
        "function Mailbox(props) {\n  const { title } = props.inbox;\n  return <p data-a={props.label} title={title}>x</p>;\n}\nexport const App = () => <Mailbox inbox={{ title: \"t\" }} label=\"l\" />;\n",
        "function Mailbox(props) {\n  return <p data-a={props.label} title={props.inbox.title}>x</p>;\n}\nexport const App = () => <Mailbox inbox={{ title: \"t\" }} label=\"l\" />;\n",
    );
    const TEXT: (&str, &str) = (
        "function Mailbox(props) {\n  const { value } = props.inbox;\n  return <p data-a={props.label}>{value}<b /></p>;\n}\nexport const App = () => <Mailbox inbox={{ value: \"t\" }} label=\"l\" />;\n",
        "function Mailbox(props) {\n  return <p data-a={props.label}>{props.inbox.value}<b /></p>;\n}\nexport const App = () => <Mailbox inbox={{ value: \"t\" }} label=\"l\" />;\n",
    );
    // `LATER`'s `member-kept`, its fix written out: a signal's write updates `title` alike.
    const MEMBER_KEPT: (&str, &str) = (
        "import { createSignal } from \"solid-js\";\nconst [s, setS] = createSignal(\"x\");\nsetTimeout(() => setS(\"y\"));\nfunction Mailbox(props) {\n  const { value } = props.inbox;\n  return <p title={props.label}>{value}</p>;\n}\nexport const App = () => <Mailbox inbox={{ value: \"v\" }} label={s()} />;\n",
        "import { createSignal } from \"solid-js\";\nconst [s, setS] = createSignal(\"x\");\nsetTimeout(() => setS(\"y\"));\nfunction Mailbox(props) {\n  return <p title={props.label}>{props.inbox.value}</p>;\n}\nexport const App = () => <Mailbox inbox={{ value: \"v\" }} label={s()} />;\n",
    );
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-destructure-350");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("observe.ts"), OBSERVE).unwrap();
    // (name, side A, side B, whether the rule offers the fix, whether the sides differ).
    let mut twins: Vec<(&str, String, String, bool, bool)> = Vec::new();
    for (name, patch, (once, fixed)) in [("set-attribute", SET, ATTRIBUTE), ("push", PUSH, TEXT)] {
        twins.push((
            name,
            format!("{patch}{once}"),
            format!("{patch}{fixed}"),
            false,
            true,
        ));
    }
    // The text's calls come in the same order: its difference is the runtime's own calls.
    for (name, observed, (once, fixed), reordered) in [
        ("attribute", "observed-attribute", ATTRIBUTE, true),
        ("text", "observed-text", TEXT, false),
        ("member-kept", "observed-member-kept", MEMBER_KEPT, false),
    ] {
        twins.push((name, once.to_owned(), fixed.to_owned(), true, false));
        let import = "import \"./observe\";\n";
        twins.push((
            observed,
            format!("{import}{once}"),
            format!("{import}{fixed}"),
            true,
            reordered,
        ));
    }
    // The observer's control: one source on both sides logs the same calls.
    twins.push((
        "observed-same",
        format!("import \"./observe\";\n{}", TEXT.0),
        format!("import \"./observe\";\n{}", TEXT.0),
        false,
        false,
    ));
    let mut failures = Vec::new();
    for (name, once, fixed, offered, _) in &twins {
        if once == fixed {
            continue;
        }
        let found = rule(once);
        match found.as_slice() {
            [found] if *offered => {
                if found.suggestions.len() != 1 || found.suggestions[0].apply(once) != *fixed {
                    failures.push(format!("{name}: expected main's fix: {found:#?}"));
                }
            }
            [found] if found.suggestions.is_empty() => {}
            found => failures.push(format!("{name}: expected a report, no fix: {found:#?}")),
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
    let input = |name: &str, source: &str| Input {
        path: dir.join(format!("{name}.tsx")),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let cases: Vec<CaseInput> = twins
        .iter()
        .map(|(name, once, fixed, _, _)| {
            let mut case = CaseInput::single(input(name, once));
            case.variants = Some([[None, None], [Some(input(name, fixed)), None]]);
            case
        })
        .collect();
    for ((name, _, _, _, differs), result) in twins.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{name}: crashed: {:?}", result.crash));
            continue;
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if result.stats["rendered"].as_bool() != Some(true) || logs.contains("\"error ") {
            failures.push(format!("{name}: did not render cleanly: {logs}"));
        }
        // One build's server and client from one source (cross-build hydration is not held
        // to, as above).
        let same_build: Vec<_> = result
            .differences
            .iter()
            .filter(|difference| {
                !difference.scenario.contains("A→B") && !difference.scenario.contains("B→A")
            })
            .collect();
        eprintln!(
            "{name}: {:?}",
            same_build
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        // What the patch or the observer logs differs; the DOM never does.
        let logged = same_build
            .iter()
            .any(|difference| difference.category == "console");
        let other = same_build
            .iter()
            .any(|difference| difference.category != "console");
        if logged != *differs || other {
            failures.push(format!(
                "{name}: expected {}, got {same_build:#?}",
                if *differs {
                    "what the patch logs to differ, nothing else"
                } else {
                    "no difference"
                }
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #389: a destructuring whose every local is read once in the component's setup, handed to a
/// call before any other code runs, is not reported (`solid_check`'s
/// `reads_only_in_setup_are_not_reported`): side A against its property-access twin (side B)
/// renders and logs the same, before and after the parent's signal changes, in every mode. The
/// twin a step apart, a call between the destructuring and the read that changes what the
/// parent's getter returns (`label={BOX.v}`), differs on the first render and stays reported.
///
/// (name, side A, side B, whether the rule reports side A and the sides differ).
const SETUP_ONLY: &[(&str, &str, &str, bool)] = &[
    (
        "setup-call",
        r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
setTimeout(() => setS("y"));
const held = [];
const keep = (v) => { held.push(v.action); return v; };
setTimeout(() => console.log("held", held.join(",")));
const Form = ({ onPlain, onModifier }) => {
  keep({ commands: [{ id: "p", action: onPlain }, { id: "m", action: onModifier }] });
  return <input aria-label="note" />;
};
export const App = () => <main><Form onPlain={s()} onModifier={s() + "!"} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
setTimeout(() => setS("y"));
const held = [];
const keep = (v) => { held.push(v.action); return v; };
setTimeout(() => console.log("held", held.join(",")));
const Form = (props) => {
  keep({ commands: [{ id: "p", action: props.onPlain }, { id: "m", action: props.onModifier }] });
  return <input aria-label="note" />;
};
export const App = () => <main><Form onPlain={s()} onModifier={s() + "!"} /></main>;
"#,
        false,
    ),
    (
        "initial-signal",
        r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
setTimeout(() => setS("y"));
const Child = ({ initial }) => {
  const [n] = createSignal(initial);
  return <i title={s()}>{n()}</i>;
};
export const App = () => <main><Child initial={s()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
setTimeout(() => setS("y"));
const Child = (props) => {
  const [n] = createSignal(props.initial);
  return <i title={s()}>{n()}</i>;
};
export const App = () => <main><Child initial={s()} /></main>;
"#,
        false,
    ),
    (
        "body-form",
        r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
setTimeout(() => setS("y"));
const keep = (v) => ({ v });
const Child = (props) => {
  const { label } = props;
  const box = keep(label);
  return <i>{box.v}</i>;
};
export const App = () => <main><Child label={s()} /></main>;
"#,
        r#"import { createSignal } from "solid-js";
const [s, setS] = createSignal("x");
setTimeout(() => setS("y"));
const keep = (v) => ({ v });
const Child = (props) => {
  const box = keep(props.label);
  return <i>{box.v}</i>;
};
export const App = () => <main><Child label={s()} /></main>;
"#,
        false,
    ),
    (
        "intervening-write",
        r#"const BOX = { v: "before" };
const bump = () => { BOX.v = "after"; };
const keep = (v) => ({ v });
const Child = ({ label }) => {
  bump();
  const box = keep(label);
  return <i>{box.v}</i>;
};
export const App = () => { BOX.v = "before"; return <main><Child label={BOX.v} /></main>; };
"#,
        r#"const BOX = { v: "before" };
const bump = () => { BOX.v = "after"; };
const keep = (v) => ({ v });
const Child = (props) => {
  bump();
  const box = keep(props.label);
  return <i>{box.v}</i>;
};
export const App = () => { BOX.v = "before"; return <main><Child label={BOX.v} /></main>; };
"#,
        true,
    ),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn setup_only_reads_render_the_same() {
    let mut failures = Vec::new();
    for &(name, a, _, reported) in SETUP_ONLY {
        let found = rule(a).len();
        if found != usize::from(reported) {
            failures.push(format!(
                "{name}: expected {} reports, got {found}",
                u8::from(reported)
            ));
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
    let cases: Vec<CaseInput> = SETUP_ONLY
        .iter()
        .map(|(name, a, b, _)| pair(name, a, b))
        .collect();
    for ((name, _, _, differs), result) in SETUP_ONLY.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{name}: crashed: {:?}", result.crash));
            continue;
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if result.stats["rendered"].as_bool() != Some(true) || logs.contains("\"error ") {
            failures.push(format!("{name}: did not render cleanly: {logs}"));
        }
        // One build's server and client from one source (cross-build hydration is not held to,
        // as above).
        let same_build: Vec<_> = result
            .differences
            .iter()
            .filter(|difference| {
                !difference.scenario.contains("A→B") && !difference.scenario.contains("B→A")
            })
            .collect();
        eprintln!(
            "{name}: {:?}",
            same_build
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        if same_build.is_empty() == *differs {
            failures.push(format!(
                "{name}: expected {}, got {same_build:#?}",
                if *differs { "a difference" } else { "none" }
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
