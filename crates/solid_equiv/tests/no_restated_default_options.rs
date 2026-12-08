//! `solid/no-restated-default-options` against Solid 2.0.4: every shape the rule reports, and
//! the important ones it leaves alone, run by this compiler in the fresh client (DOM, with an
//! update step: every element clicked, `tick` written), the server (SSR, hydratable SSR) and the
//! client hydrating its own server's HTML, with `lowerShow` on (the production default) and off.
//!
//! For each probe the test runs the rule on the same source and holds its verdict (reported with
//! a fix, or silent) to what the runs show:
//!
//! - **Reported**: the source and the rule's fix, run as a pair, do not differ anywhere (the
//!   `dom`, `html`, `html-bytes`, `hydration`, `order`, `calls`, `console` and `error` logs):
//!   the option or prop restated Solid 2.0.4's default (`solid_semantic::defaults`).
//! - **Silent, and the removal would change something**: the source and the same source with the
//!   option or prop removed by hand differ: `<Match>`'s props are handed out, a lowerable
//!   `<Show>` lowers once `keyed` is gone (sol-pr28 P1, with `lowerShow` on only), a spread
//!   supplies the option, a value that is not the default. (A `__proto__` prop is an own prop
//!   since #55, not the props' prototype: it exposes no inherited `keyed`, and the rule stays
//!   silent on it only because the module may write `Object.prototype`, F4's `Builtin::ObjectProto`.)
//!
//! The probes log through the harness's `log()` (the `order` category), so a memo computed at
//! another time, an effect run at another time or a write refused shows. The production builds
//! never refuse a write, so the options are also run in the development build
//! (`runner/dev_writes.cjs`, as `pure_writes.rs` runs it): each option probe and its fix log
//! the same runs (`__t`, with the phase), writes (`__w`, `__ok`) and errors there, and an
//! `ownedWrite: true` removed by hand does not (the write it allowed throws
//! `REACTIVE_WRITE_IN_OWNED_SCOPE`).
//!
//! What no runtime here decides is not probed: a configured runtime module (`moduleName`, whose
//! `For` may read `keyed` as it likes: the rule is silent on an unbound built-in, tested in
//! `solid_check`), what TypeScript reports (asked of the type layer: `solid_check`'s tests and
//! `tools/types/solid_types_tsrs/tests/no_restated_default_options.rs`).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, Mode, run, runner_dir};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const RULE: &str = "solid/no-restated-default-options";

/// What a probe holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    /// Reported this many times, each with a fix (every restated default the probe writes:
    /// one that stops being reported fails here); the fixes change nothing.
    Fixed(usize),
    /// Silent; removing `from` (replaced by `to`) by hand changes something, under `lowerShow`
    /// on (`lowered_only`: only there) and off.
    Differs {
        from: &'static str,
        to: &'static str,
        lowered_only: bool,
    },
}

use Expect::Fixed;

const fn differs(from: &'static str, to: &'static str) -> Expect {
    Expect::Differs {
        from,
        to,
        lowered_only: false,
    }
}

const PROBES: &[(&str, &str, Expect)] = &[
    // ---- Props -------------------------------------------------------------------------------
    (
        "for-keyed-reorder",
        r#"import { For, createSignal } from "solid-js";
import { log } from "solid-equiv";
const [rows, setRows] = createSignal([{ id: 1 }, { id: 2 }, { id: 3 }]);
export const App = () => (
  <div>
    <button onClick={() => setRows((r) => [r[2], r[0], { id: 4 }])}>shuffle</button>
    <ul>
      <For each={rows()} keyed fallback={<i>none</i>}>
        {(row, i) => {
          log("row " + row.id);
          return <li>{row.id}:{i()}</li>;
        }}
      </For>
    </ul>
  </div>
);
"#,
        Fixed(1),
    ),
    (
        "for-keyed-true-alias-namespace",
        r#"import { For as List } from "@solidjs/web";
import * as S from "solid-js";
const [rows, setRows] = S.createSignal(["a", "b"]);
export const App = () => (
  <p>
    <button onClick={() => setRows((r) => [...r].reverse())}>flip</button>
    <List each={rows()} keyed={true}>{(row) => <b>{row}</b>}</List>
    <S.For each={rows()} keyed={!0}>{(row, i) => <i>{row}{i()}</i>}</S.For>
  </p>
);
"#,
        Fixed(2),
    ),
    // `<Show keyed={false}>` where `lowerShow` keeps it a component either way: a component's
    // non-sole child (an escaped accessor stays guarded), an expression container, a function
    // child it does not lower.
    (
        "show-keyed-false-component",
        r#"import { Show, createSignal } from "solid-js";
import { log } from "solid-equiv";
const [user, setUser] = createSignal<{ name: string } | null>({ name: "ada" });
let read: (() => { name: string }) | undefined;
function A(props: { children: any }) {
  return <section>{props.children}</section>;
}
export const App = () => (
  <div>
    <button onClick={() => setUser(user() ? null : { name: "bob" })}>toggle</button>
    <button onClick={() => { try { log("late " + read?.().name); } catch (e) { log("threw " + String(e)); } }}>late</button>
    <A>
      <Show when={user()} keyed={false} fallback={<i>none</i>}>
        {(u) => { read = u; return <b>{u().name}</b>; }}
      </Show>
      <hr />
    </A>
    <p>{user() !== undefined && <Show when={user()} keyed={false}><em>here</em></Show>}</p>
    <p><Show when={user()} keyed={false}>{function (u) { return <span>{u().name}</span>; }}</Show></p>
  </div>
);
"#,
        Fixed(3),
    ),
    // ---- Primitive options -------------------------------------------------------------------
    (
        "memo-lazy-false",
        r#"import { createMemo, createSignal } from "solid-js";
import { log } from "solid-equiv";
const [n, setN] = createSignal(1);
export const App = () => {
  const double = createMemo(() => { log("double " + n()); return n() * 2; }, { lazy: false });
  const unread = createMemo(() => { log("unread " + n()); return n(); }, { lazy: false });
  void unread;
  return <button onClick={() => setN(n() + 1)}>{double()}</button>;
};
"#,
        Fixed(2),
    ),
    (
        "memo-sync-transparent",
        r#"import { createMemo, createSignal, createUniqueId } from "solid-js";
import { log } from "solid-equiv";
const [n, setN] = createSignal(1);
export const App = () => {
  const a = createMemo(() => { log("a " + n()); return n() + 1; }, { name: "a", sync: false });
  const b = createMemo(() => { log("b " + createUniqueId()); return a() + 1; }, {
    transparent: false,
    name: "b",
  });
  return <p id={createUniqueId()} onClick={() => setN(n() + 1)}>{a()}/{b()}</p>;
};
"#,
        Fixed(2),
    ),
    (
        "effect-defaults",
        r#"import { createEffect, createRenderEffect, createSignal } from "solid-js";
import { log } from "solid-equiv";
const [n, setN] = createSignal(1);
export const App = () => {
  createEffect(() => n(), (v) => { log("effect " + v); }, { defer: false });
  createEffect(() => n() * 2, (v) => { log("scheduled " + v); }, { name: "s", schedule: false });
  createRenderEffect(() => n(), (v) => { log("render " + v); }, { sync: false });
  createRenderEffect(() => n() + 1, (v) => { log("transparent " + v); }, { transparent: false });
  return <button onClick={() => setN(n() + 1)}>{n()}</button>;
};
"#,
        Fixed(4),
    ),
    (
        "signal-owned-write-false",
        r#"import { createMemo, createOptimistic, createSignal } from "solid-js";
import { log } from "solid-equiv";
export const App = () => {
  const [n, setN] = createSignal(1, { ownedWrite: false });
  const [o, setO] = createOptimistic(1, { ownedWrite: false });
  const [d, setD] = createSignal(() => n() * 10, { ownedWrite: false });
  const m = createMemo(() => {
    try { setN(5); log("wrote"); } catch (e) { log("refused " + String(e)); }
    return n();
  });
  return (
    <button onClick={() => { setN(n() + 1); setO(o() + 1); setD(7); }}>
      {m()} {o()} {d()}
    </button>
  );
};
"#,
        Fixed(3),
    ),
    (
        "map-array-keyed-true",
        r#"import { createSignal, mapArray } from "solid-js";
import { log } from "solid-equiv";
const [rows, setRows] = createSignal([1, 2, 3]);
export const App = () => {
  const mapped = mapArray(rows, (row, i) => { log("map " + row); return <li>{row}:{i()}</li>; }, { keyed: true });
  return <ul onClick={() => setRows((r) => [r[1], r[0], 9])}>{mapped()}</ul>;
};
"#,
        Fixed(1),
    ),
    // #71 item 5 (research C5): values written in another form than a literal, which the
    // constants fold to the default and whose evaluation the effects oracle proves runs no user
    // code, in a file TypeScript does not check (elsewhere they wait for its answer).
    (
        "folded-values",
        r#"// @ts-nocheck
import { For, Show, createEffect, createMemo, createSignal, mapArray } from "solid-js";
import { log } from "solid-equiv";
const [rows, setRows] = createSignal([1, 2, 3]);
const [user, setUser] = createSignal({ name: "ada" });
function A(props) {
  return <section>{props.children}</section>;
}
export const App = () => {
  const count = createMemo(() => { log("count " + rows().length); return rows().length * 2; }, { lazy: (0, false) });
  createEffect(() => rows().length, (v) => { log("effect " + v); }, { defer: !!0, name: "e" });
  const mapped = mapArray(rows, (row) => { log("map " + row); return <i>{row}</i>; }, { keyed: 1 === 1 });
  return (
    <div>
      <button onClick={() => setRows((r) => [r[2], r[0], 9])}>shuffle</button>
      <button onClick={() => setUser(user() ? null : { name: "bob" })}>toggle</button>
      <ul>
        <For each={rows()} keyed={(0, true)}>
          {(row, i) => { log("row " + row); return <li>{row}:{i()}</li>; }}
        </For>
        <For each={rows()} keyed={!!1}>{(row) => <li>{row}</li>}</For>
      </ul>
      <A>
        <Show when={user()} keyed={(0, false)} fallback={<i>none</i>}>
          {(u) => <b>{u().name}</b>}
        </Show>
        <hr />
      </A>
      <p>{count()}</p>
      {mapped()}
    </div>
  );
};
"#,
        Fixed(6),
    ),
    // ---- Not reported: the removal changes something -------------------------------------------
    // sol-pr28 P1: `Match` returns its props; a holder sees whether `keyed` is there.
    (
        "match-presence",
        r#"import { Match } from "solid-js";
const Inspect = (p: { children: any }) => {
  const child = p.children;
  const explicit = child && typeof child === "object" && Object.hasOwn(child, "keyed");
  return <span>{explicit ? "explicit" : "missing"}</span>;
};
export const App = () => <Inspect><Match when={true} keyed={false}><b>case</b></Match></Inspect>;
"#,
        differs(" keyed={false}><b>", "><b>"),
    ),
    // sol-pr28 P1: removing `keyed` lets `lowerShow` rewrite the `<Show>`: an escaped accessor
    // stops throwing once stale.
    (
        "show-lowerable",
        r#"import { createSignal, Show } from "solid-js";
import { log } from "solid-equiv";
const [when, setWhen] = createSignal(true);
let read: () => true;
const Expose = (p: { read: () => true }) => {
  read = p.read;
  return <span>yes</span>;
};
export const App = () => (
  <div>
    <button onClick={() => { setWhen(false); queueMicrotask(() => { try { log("late " + read()); } catch (e) { log("threw " + String(e)); } }); }}>off</button>
    <Show when={when()} keyed={false}>{(value) => <Expose read={value} />}</Show>
  </div>
);
"#,
        Expect::Differs {
            from: " keyed={false}>",
            to: ">",
            lowered_only: true,
        },
    ),
    // An earlier spread's `keyed` shows once the own one is gone.
    (
        "for-spread-before",
        r#"import { For } from "solid-js";
const opts = { keyed: false as const };
export const App = () => (
  <ul><For {...opts} keyed each={[1, 2]}>{(row: any) => <li>{typeof row === "function" ? "accessor" : "value"}</li>}</For></ul>
);
"#,
        differs(" keyed each", " each"),
    ),
    // Not the default: `keyed={false}` on `For` hands the row as an accessor.
    (
        "for-keyed-false",
        r#"import { For } from "solid-js";
export const App = () => (
  <ul><For each={[1, 2]} keyed={false}>{(row: any) => <li>{typeof row === "function" ? "accessor" : "value"}</li>}</For></ul>
);
"#,
        differs(" keyed={false}>", ">"),
    ),
    // Not the default: a lazy memo nothing reads is never computed.
    (
        "memo-lazy-true",
        r#"import { createMemo } from "solid-js";
import { log } from "solid-equiv";
export const App = () => {
  createMemo(() => { log("computed"); return 1; }, { lazy: true });
  return <p>memo</p>;
};
"#,
        differs(", { lazy: true }", ""),
    ),
    // A spread before supplies the option once the restated one is gone.
    (
        "memo-spread-before",
        r#"import { createMemo } from "solid-js";
import { log } from "solid-equiv";
const base = { lazy: true };
export const App = () => {
  createMemo(() => { log("computed"); return 1; }, { ...base, lazy: false });
  return <p>memo</p>;
};
"#,
        differs(", lazy: false", ""),
    ),
    // Read by presence: `loadingValue: undefined` is a first value, so the memo is settled
    // where it would be pending.
    (
        "memo-loading-value",
        r#"import { Loading, createMemo } from "solid-js";
export const App = () => {
  const slow = createMemo(() => new Promise<string>(() => {}), { loadingValue: undefined });
  return <Loading fallback={<i>loading</i>}><b>{String(slow())}</b></Loading>;
};
"#,
        differs(", { loadingValue: undefined }", ""),
    ),
    // A defer that is not the default: the first run is skipped.
    (
        "effect-defer-true",
        r#"import { createEffect } from "solid-js";
import { log } from "solid-equiv";
export const App = () => {
  createEffect(() => 1, (v) => { log("effect " + v); }, { defer: true });
  return <p>effect</p>;
};
"#,
        differs(", { defer: true }", ""),
    ),
    // ---- sol-pr28-r2 ------------------------------------------------------------------------
    // P1: a sibling getter reads the options object through `this`: without `schedule`, `defer`
    // answers false and the effect's first apply runs.
    (
        "effect-sibling-getter",
        r#"import { createRenderEffect } from "solid-js";
import { log } from "solid-equiv";
export const App = () => {
  createRenderEffect(() => 1, () => { log("apply"); }, {
    schedule: false,
    get defer() {
      return Object.hasOwn(this, "schedule");
    },
  });
  return <b>ok</b>;
};
"#,
        differs("    schedule: false,\n", ""),
    ),
    // P1: the same through `mapArray`'s `fallback` getter: the output changes.
    (
        "maparray-sibling-getter",
        r#"import { mapArray } from "solid-js";
export const App = () => {
  const rows = mapArray(() => [], (x) => x, {
    keyed: true,
    get fallback() {
      const text = Object.hasOwn(this, "keyed") ? "explicit" : "missing";
      return () => text;
    },
  });
  return <b>{rows()}</b>;
};
"#,
        differs("    keyed: true,\n", ""),
    ),
    // P1: a `fallback` method: the server calls it on the options object.
    (
        "maparray-fallback-method",
        r#"import { mapArray } from "solid-js";
export const App = () => {
  const rows = mapArray(() => [], (x) => x, {
    keyed: true,
    fallback() {
      return "keyed" in this ? "explicit" : "missing";
    },
  });
  return <b>{rows()}</b>;
};
"#,
        differs("    keyed: true,\n", ""),
    ),
    // The same function reached through a name: any value that may be a function with its own
    // `this` refuses.
    (
        "maparray-fallback-by-name",
        r#"import { mapArray } from "solid-js";
function fallback(this: object) {
  return "keyed" in this ? "explicit" : "missing";
}
export const App = () => {
  const rows = mapArray(() => [], (x) => x, { keyed: true, fallback });
  return <b>{rows()}</b>;
};
"#,
        differs("keyed: true, ", ""),
    ),
    // The same with a folded value: the other properties' test asks what a value is, which
    // the effects oracle does not answer (reading `fallback` runs nothing).
    (
        "maparray-fallback-by-name-folded",
        r#"// @ts-nocheck
import { mapArray } from "solid-js";
function fallback() {
  return "keyed" in this ? "explicit" : "missing";
}
export const App = () => {
  const rows = mapArray(() => [], (x) => x, { keyed: !!1, fallback });
  return <b>{rows()}</b>;
};
"#,
        differs("keyed: !!1, ", ""),
    ),
    // #71 item 5 left out: a `const` read the oracle does not prove initialized. Evaluated
    // before the module's `const`, the read throws; without the prop nothing does.
    (
        "for-keyed-const-before-init",
        r#"// @ts-nocheck
import { For } from "solid-js";
import { log } from "solid-equiv";
let early = null;
try {
  early = <For each={[1, 2]} keyed={K}>{(x) => <b>{x}</b>}</For>;
} catch (e) {
  log("threw " + e.name);
}
const K = true;
export const App = () => <div>{early}</div>;
"#,
        differs(" keyed={K}", ""),
    ),
    // A value whose evaluation runs code (a getter): the constants do not know it, and removing
    // it would remove the run.
    (
        "for-keyed-getter-read",
        r#"// @ts-nocheck
import { For } from "solid-js";
import { log } from "solid-equiv";
const flags = { get keyed() { log("read keyed"); return true; } };
export const App = () => <ul><For each={[1, 2]} keyed={flags.keyed}>{(x) => <li>{x}</li>}</For></ul>;
"#,
        differs(" keyed={flags.keyed}", ""),
    ),
    // A `let` written after its declaration: not the constants' value.
    (
        "for-keyed-let-written",
        r#"// @ts-nocheck
import { For, createSignal } from "solid-js";
import { log } from "solid-equiv";
let K = true;
K = false;
const [rows, setRows] = createSignal([{ id: 1 }, { id: 2 }]);
export const App = () => (
  <ul onClick={() => setRows((r) => [{ id: r[1].id }, { id: r[0].id }])}>
    <For each={rows()} keyed={K}>{(row) => { const id = typeof row === "function" ? row().id : row.id; log("row " + id); return <li>{id}</li>; }}</For>
  </ul>
);
"#,
        differs(" keyed={K}", ""),
    ),
    // P1: `createEffect` spreads its options, which runs a sibling getter on the object.
    (
        "effect-name-getter",
        r#"import { createEffect } from "solid-js";
import { log } from "solid-equiv";
export const App = () => {
  createEffect(() => 1, () => {}, {
    defer: false,
    get name() {
      log("keys " + Object.keys(this).join());
      return "e";
    },
  });
  return <b>ok</b>;
};
"#,
        differs("    defer: false,\n", ""),
    ),
    // P2: `Object.prototype` supplies the prop once the own one is gone.
    (
        "for-inherited-keyed",
        r#"import { For } from "solid-js";
export const App = () => {
  Object.defineProperty(Object.prototype, "keyed", { value: false, configurable: true });
  try {
    return <For each={[1]} keyed>{(x: any) => <b>{typeof x}</b>}</For>;
  } finally {
    Reflect.deleteProperty(Object.prototype, "keyed");
  }
};
"#,
        differs(" keyed>", ">"),
    ),
    (
        "show-inherited-keyed",
        r#"import { Show } from "solid-js";
export const App = () => {
  Object.defineProperty(Object.prototype, "keyed", { value: true, configurable: true });
  try {
    return (
      <div>
        <Show when={1} keyed={false}>
          {function (v: any) { return <b>{typeof v}</b>; }}
        </Show>
      </div>
    );
  } finally {
    Reflect.deleteProperty(Object.prototype, "keyed");
  }
};
"#,
        differs(" keyed={false}>", ">"),
    ),
    // P2: an inherited `lazy: true` reorders the memo's computation.
    (
        "memo-inherited-lazy",
        r#"import { createMemo } from "solid-js";
import { log } from "solid-equiv";
export const App = () => {
  Object.defineProperty(Object.prototype, "lazy", { value: true, configurable: true });
  try {
    const m = createMemo(() => { log("computed"); return 1; }, { name: "m", lazy: false });
    log("created");
    return <b>{m()}</b>;
  } finally {
    Reflect.deleteProperty(Object.prototype, "lazy");
  }
};
"#,
        differs(", lazy: false", ""),
    ),
    // P2: the whole options argument removed: the server's default `{}` inherits `keyed`.
    (
        "maparray-inherited-keyed",
        r#"import { mapArray } from "solid-js";
export const App = () => {
  Object.defineProperty(Object.prototype, "keyed", { value: false, configurable: true });
  try {
    const rows = mapArray(() => [1], (x: any) => typeof x, { keyed: true });
    return <b>{rows()}</b>;
  } finally {
    Reflect.deleteProperty(Object.prototype, "keyed");
  }
};
"#,
        differs(", { keyed: true }", ""),
    ),
    // Reported beside properties that can observe no receiver: a literal, a template, an arrow
    // function (`fallback` is what the server calls on the options object).
    (
        "options-beside-blind-siblings",
        r#"import { createEffect, createMemo, createSignal, mapArray } from "solid-js";
import { log } from "solid-equiv";
const [n, setN] = createSignal(0);
const outer = { tag: "outer" };
export const App = function (this: unknown) {
  const empty = mapArray(() => [] as number[], (x) => x, {
    keyed: true,
    fallback: () => "none " + typeof this,
  });
  const rows = mapArray(() => [n(), n() + 1], (x) => "r" + x, { fallback: () => "none", keyed: true });
  const m = createMemo(() => { log("m " + n()); return n(); }, {
    equals: (a, b) => { log("equals " + a + b); return a === b; },
    lazy: false,
    name: `m${1}`,
  });
  createEffect(() => m(), (v) => { log("effect " + v + outer.tag); }, { name: "e", defer: false, sync: false });
  return <p><button onClick={() => setN(n() + 1)}>inc</button>{empty()}{rows()}{m()}</p>;
};
"#,
        Fixed(5),
    ),
    // C9 (#77 item 4): a chain of `const` aliases of the import, read where each holds its
    // value, is the primitive.
    (
        "memo-effect-const-aliases",
        r#"import { createEffect, createMemo, createSignal } from "solid-js";
import { log } from "solid-equiv";
const memo = createMemo;
const derive = (memo);
const effect = createEffect;
const [n, setN] = createSignal(1);
export const App = () => {
  const double = derive(() => { log("double " + n()); return n() * 2; }, { lazy: false });
  effect(() => n(), (v) => { log("effect " + v); }, { defer: false, name: "e" });
  return <button onClick={() => setN(n() + 1)}>{double()}</button>;
};
"#,
        Fixed(2),
    ),
    // The options argument is the primitive's: an initial value that looks like options.
    (
        "signal-initial-value-object",
        r#"import { createSignal } from "solid-js";
const [state, setState] = createSignal({ lazy: false }, { ownedWrite: false });
export const App = () => (
  <p><button onClick={() => setState({ lazy: true })}>set</button>{JSON.stringify(state())}</p>
);
"#,
        Fixed(1),
    ),
    // A sibling prop's expression cannot reach the props object through `this`: the compiler
    // hoists the enclosing `this` out of the getter it writes.
    (
        "for-this-in-sibling-prop",
        r#"import { For } from "solid-js";
import { log } from "solid-equiv";
const view = {
  tag: "view",
  render() {
    return (
      <ul>
        <For each={(log("this " + Object.keys(this).join()), [1, 2])} keyed fallback={<i>{Object.keys(this).length}</i>}>
          {(x) => <li>{x}{Object.keys(this).join()}</li>}
        </For>
      </ul>
    );
  },
};
export const App = () => view.render();
"#,
        Fixed(1),
    ),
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
        path: format!("no-restated-default-options/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(source));
    case.variants = Some([[None, None], [Some(input(other)), None]]);
    case
}

/// Applies every report's first fix, one at a time (each fix's edits are its own: the next
/// report is found again on the fixed source).
fn fix_all(source: &str) -> (usize, String) {
    let mut source = source.to_owned();
    let mut fixed = 0;
    while let Some(diagnostic) = rule(&source).into_iter().next() {
        let fix = diagnostic
            .suggestions
            .first()
            .unwrap_or_else(|| panic!("a report with no fix: {diagnostic:#?}\n{source}"));
        source = fix.apply(&source);
        fixed += 1;
        assert!(fixed < 64, "the fixes do not converge:\n{source}");
    }
    (fixed, source)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_rule_agrees_with_the_runtime() {
    let mut failures = Vec::new();
    let mut cases: Vec<(usize, CaseInput)> = Vec::new();
    for (index, (name, source, expect)) in PROBES.iter().enumerate() {
        let found = rule(source);
        match expect {
            Expect::Fixed(reports) => {
                let (fixed, after) = fix_all(source);
                if fixed != *reports {
                    failures.push(format!("{name}: {fixed} fixed, {reports} expected"));
                    continue;
                }
                cases.push((index, pair(name, source, &after)));
            }
            Expect::Differs { from, to, .. } => {
                if !found.is_empty() {
                    failures.push(format!("{name}: reported: {found:#?}"));
                }
                assert_eq!(source.matches(from).count(), 1, "{name}: {from:?}");
                cases.push((index, pair(name, source, &source.replacen(from, to, 1))));
            }
        }
    }
    let mut checked = 0;
    for lower_show in [true, false] {
        let side = Backend::parse(&format!("ours+lowerShow={lower_show}")).unwrap();
        let config = Config {
            a: &side,
            b: &side,
            threads: 4,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        let inputs: Vec<CaseInput> = cases.iter().map(|(_, case)| case.clone()).collect();
        for ((index, _), result) in cases.iter().zip(run(&inputs, &config)) {
            let (name, _, expect) = PROBES[*index];
            if result.crash.is_some() {
                failures.push(format!(
                    "{name} (lowerShow {lower_show}): crashed: {:?}",
                    result.crash
                ));
                continue;
            }
            let rendered = result.stats["rendered"].as_bool() == Some(true);
            // A scenario the original fails on its first render is not compared (a note): no
            // probe may lean on that.
            if result
                .notes
                .iter()
                .any(|note| note.contains("not compared"))
            {
                failures.push(format!(
                    "{name} (lowerShow {lower_show}): {:?}",
                    result.notes
                ));
            }
            // A reported probe runs clean: an error on both sides would hide what it holds.
            if matches!(expect, Expect::Fixed(_))
                && let Some(logs) = &result.logs
                && logs.to_string().contains("\"error ")
            {
                failures.push(format!(
                    "{name} (lowerShow {lower_show}): logged an error: {logs}"
                ));
            }
            if !rendered {
                failures.push(format!(
                    "{name} (lowerShow {lower_show}): nothing rendered: {}",
                    result.stats
                ));
            }
            let differs = !result.differences.is_empty();
            let expected = match expect {
                Expect::Fixed(_) => false,
                Expect::Differs { lowered_only, .. } => lower_show || !lowered_only,
            };
            if differs == expected {
                checked += 1;
            } else {
                failures.push(format!(
                    "{name} (lowerShow {lower_show}): expected {}, got {:#?}",
                    if expected { "a difference" } else { "none" },
                    result.differences
                ));
            }
        }
    }
    eprintln!("no-restated-default-options: {checked} pairs held");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The development build's probes: each exports `App` (rendered under `createRoot`, then
/// flushed) and `after()` (run after the first flush), and traces through the runner's hooks.
const DEV_PROBES: &[(&str, &str, Expect)] = &[
    (
        "dev-owned-write-false",
        r#"import { createMemo, createOptimistic, createSignal } from "solid-js";
const [n, setN] = createSignal(0, { ownedWrite: false });
const [o, setO] = createOptimistic(0, { ownedWrite: false });
const [d, setD] = createSignal(() => n() + 1, { ownedWrite: false });
export const App = () => {
  createMemo(() => { __t("memo"); __w("n"); setN(1); __ok("n"); return n(); });
  createMemo(() => { __w("o"); setO(1); __ok("o"); return o(); });
  createMemo(() => { __w("d"); setD(5); __ok("d"); return d(); });
  return null;
};
export const after = () => { __w("after"); setN(2); setO(2); setD(3); __ok("after"); __t("after " + n() + o() + d()); };
"#,
        Fixed(3),
    ),
    (
        "dev-memo-effect-options",
        r#"import { createEffect, createMemo, createRenderEffect, createSignal } from "solid-js";
const [n, setN] = createSignal(0);
export const App = () => {
  const a = createMemo(() => { __t("a " + n()); return n(); }, { lazy: false });
  const b = createMemo(() => { __t("b " + n()); return n(); }, { sync: false, name: "b" });
  const c = createMemo(() => { __t("c " + a()); return a(); }, { transparent: false });
  createEffect(() => b() + c(), (v) => { __t("effect " + v); }, { defer: false });
  createEffect(() => n(), (v) => { __t("scheduled " + v); }, { schedule: false });
  createRenderEffect(() => n(), (v) => { __t("render " + v); }, { sync: false, transparent: false });
  return null;
};
export const after = () => { setN(1); };
"#,
        Fixed(7),
    ),
    // #71 item 5: folded values, in a file TypeScript does not check.
    (
        "dev-folded-values",
        r#"// @ts-nocheck
import { createMemo, createSignal } from "solid-js";
const [n, setN] = createSignal(0, { ownedWrite: (0, false) });
export const App = () => {
  createMemo(() => { __t("memo " + n()); __w("n"); setN(1); __ok("n"); return n(); }, { lazy: !!0 });
  return null;
};
export const after = () => { __w("after"); setN(2); __ok("after"); __t("after " + n()); };
"#,
        Fixed(2),
    ),
    // sol-pr28-r2 P1: the development build reads `name` on creation: a sibling getter sees
    // whether the option is there.
    (
        "dev-sibling-name-getter",
        r#"import { createMemo, createSignal } from "solid-js";
const [n] = createSignal(0, { ownedWrite: false, get name() { __t("signal " + Object.keys(this).join()); return "n"; } });
export const App = () => {
  createMemo(() => n(), { lazy: false, get name() { __t("memo " + Object.keys(this).join()); return "m"; } });
  return null;
};
"#,
        differs("lazy: false, ", ""),
    ),
    // C9: through a `const` alias, in the development build too.
    (
        "dev-const-alias-options",
        r#"import { createMemo, createSignal } from "solid-js";
const signal = createSignal;
const memo = createMemo;
const [n, setN] = signal(0, { ownedWrite: false });
export const App = () => {
  memo(() => { __t("memo " + n()); __w("n"); setN(1); __ok("n"); return n(); }, { lazy: false });
  return null;
};
export const after = () => { setN(2); __t("after " + n()); };
"#,
        Fixed(2),
    ),
    // Not the default: an owned write allowed, now refused.
    (
        "dev-owned-write-true",
        r#"import { createMemo, createSignal } from "solid-js";
const [n, setN] = createSignal(0, { ownedWrite: true });
export const App = () => {
  createMemo(() => { __w("n"); setN(1); __ok("n"); return n(); });
  return null;
};
"#,
        differs(", { ownedWrite: true }", ""),
    ),
];

/// Runs each compiled source in the development build (`runner/dev_writes.cjs`): what it logged,
/// its `key` left out.
fn run_dev(sources: &[(String, String)]) -> Vec<serde_json::Value> {
    let backend = Backend::parse("ours+dev=true").unwrap();
    let input: Vec<serde_json::Value> = sources
        .iter()
        .map(|(key, source)| {
            let probe = backend
                .compile(key, "probe.tsx", source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{key}: {error}"));
            serde_json::json!({ "key": key, "probe": probe })
        })
        .collect();
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("dev_writes.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(&input).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut results: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    for result in &mut results {
        result.as_object_mut().unwrap().remove("key");
    }
    results
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_options_agree_with_the_development_build() {
    let mut sources = Vec::new();
    for (name, source, expect) in DEV_PROBES {
        let other = match expect {
            Expect::Fixed(reports) => {
                let (fixed, after) = fix_all(source);
                assert_eq!(fixed, *reports, "{name}: reports fixed");
                after
            }
            Expect::Differs { from, to, .. } => {
                assert!(rule(source).is_empty(), "{name}: reported");
                source.replacen(from, to, 1)
            }
        };
        sources.push((format!("{name}/a"), (*source).to_owned()));
        sources.push((format!("{name}/b"), other));
    }
    let ran = run_dev(&sources);
    let mut failures = Vec::new();
    for ((name, _, expect), sides) in DEV_PROBES.iter().zip(ran.chunks(2)) {
        let differs = sides[0] != sides[1];
        let expected = !matches!(expect, Expect::Fixed(_));
        // The probe ran (something was traced or written) and threw nothing it did not mean to.
        let ran = ["trace", "hits"]
            .iter()
            .any(|field| !sides[0][field].as_array().unwrap().is_empty())
            && sides[0]["errors"].as_array().unwrap().is_empty();
        if differs != expected || !ran {
            failures.push(format!(
                "{name}: expected {}, the source logged {} and the other {}",
                if expected { "a difference" } else { "none" },
                sides[0],
                sides[1]
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
