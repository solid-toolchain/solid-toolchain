//! `solid/prefer-structured-class` against Solid 2.0.4: every reported shape, and the
//! not-reported shapes the reviews of PR #33 found (gate-pr33, opus-pr33, rev-facts-pr33
//! through rev6, sol-facts-pr33 through sol3, sol-pr33), each beside the structured form its
//! report claims leaves the same class tokens in the same order (the same parts as a class
//! array; a join's receiver, its `.filter(Boolean)` kept).
//!
//! Each probe writes `class={EXPR}` on an element under a `<section>` whose `ref` keeps the
//! element (so the probe's own element has no `ref`: the rule reads that source as it is). The
//! signals `read`, `active` and `n` start from one of the states `true, false, 0, 1, "", "x",
//! null, undefined`, the server from one and the client from another ([`INITIAL`]: `isServer`
//! picks, so a hydrating client meets markup of a state it does not compute). A timer chain
//! then writes them through [`STEPS`] (each signal on its own schedule, so one changes while
//! another stays), the store's `on` with `read`, and logs the class after each write, with the
//! `<section>`'s `data-from` (`server` when the element is the server's, adopted).
//!
//! Both forms run in the fresh client (DOM), the server (SSR, read back through the HTML
//! parser) and the hydrating client (hydratable SSR, then `hydrate`, then the writes), and
//! their class tokens are compared at every state **as a sequence**: as HTML splits them, in
//! order, repeats kept (what `classList` and a selector on the attribute's tokens read; the
//! white space around them is not compared, and differs in most reports: `"btn "` and `"btn"`).
//!
//! - a **reported** probe must be reported under a DOM compile that may hydrate, and its two
//!   forms must hold the same sequence everywhere, the mismatched hydrations included;
//! - a **fresh** probe must be reported only where the host says nothing hydrates
//!   (`hydratable: false`); its two forms must agree in the fresh client and on the server,
//!   and differ in some hydration (the witness that the silence is needed there);
//! - a **silent** probe must not be reported, under either host; when it is marked `differs`,
//!   its two forms must differ somewhere; otherwise the silence is a missed report (an
//!   `untrack`, closed data, a correlated pair, a source nothing changes) and nothing is held.
//!
//! No run may throw, both forms must log every state, and a hydration must have adopted the
//! server's element. `effectWrapper: false` has its own test: the class is written once, and
//! the rule is silent.
//!
//! Issue #277 has its own test (`runner/modes.cjs`): the class's computations counted, in the
//! client and the hydratable builds, where another part of the element's template throws.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, Mode, run, runner_dir};
use solid_kernel::{Document, Severity};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const RULE: &str = "solid/prefer-structured-class";

/// The states the signals take.
const STATES: &str = r#"[true, false, 0, 1, "", "x", null, undefined]"#;

/// The writes of the timer chain: the indexes into [`STATES`] of `read` (and the store's
/// `on`), `active` and `n`. Each of `read` and `active` turns truthy while the other stays
/// truthy, and falsy while the other stays falsy.
const STEPS: &str = "[[0,3,2],[1,4,3],[2,5,4],[3,5,5],[4,6,6],[5,7,7],[6,0,0],[7,0,1],[0,0,0],[1,1,1],[0,1,3],[0,3,3]]";

/// The writes of the timer chain (the logs after each, and the first before any).
const STEPS_LEN: usize = 12;

/// The initial states each probe starts from: the server's and the client's (indexes into
/// [`STATES`]). Two agree, three do not (the last: the server holds a third value, then the
/// client's first write is neither).
const INITIAL: [(usize, usize); 5] = [(0, 0), (1, 1), (0, 1), (1, 0), (5, 1)];

/// A probe: its id, its declarations, its tag and extra attributes, the original value, the
/// structured form, and what is expected.
struct Probe {
    id: &'static str,
    declarations: &'static str,
    tag: &'static str,
    extra: &'static str,
    original: &'static str,
    structured: &'static str,
    expect: Expect,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expect {
    Reported,
    /// Reported only where nothing hydrates: the same in the fresh client and on the server,
    /// different in some hydration.
    Fresh,
    /// Silent, and the two forms differ somewhere.
    Differs,
    /// Silent (a missed report or a decline with no witness here).
    Silent,
}

const fn probe(
    id: &'static str,
    original: &'static str,
    structured: &'static str,
    expect: Expect,
) -> Probe {
    Probe {
        id,
        declarations: "",
        tag: "div",
        extra: "",
        original,
        structured,
        expect,
    }
}

const PROBES: &[Probe] = &[
    // ---- Reported: the plugin's shapes and the reviews' reported controls.
    probe(
        "plus",
        r#""btn " + (read() ? "active" : "")"#,
        r#"["btn ", read() ? "active" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "template",
        r#"`btn ${read() ? "active" : ""}`"#,
        r#"["btn ", read() ? "active" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "template-first",
        r#"`${read() ? "on" : "off"} btn`"#,
        r#"[read() ? "on" : "off", " btn"]"#,
        Expect::Differs,
    ),
    probe(
        "plus-both",
        r#""btn " + (read() ? "on" : "off")"#,
        r#"["btn ", read() ? "on" : "off"]"#,
        Expect::Reported,
    ),
    probe(
        "comparison",
        r#""btn " + (n() > 0 ? 'many' : '')"#,
        r#"["btn ", n() > 0 ? "many" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "filtered-join",
        r#"["base", read() && "on"].filter(Boolean).join(" ")"#,
        r#"["base", read() && "on"].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "filtered-number",
        r#"["base", n() && "on"].filter(Boolean).join(" ")"#,
        r#"["base", n() && "on"].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "join",
        r#"["base", read() ? "on" : ""].join(" ")"#,
        r#"["base", read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "branch-boundary",
        r#""comment" + (read() ? " collapsed" : "")"#,
        r#"["comment", read() ? " collapsed" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "memo",
        r#""btn " + (memo() ? "on" : "")"#,
        r#"["btn ", memo() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "store",
        r#""btn " + (store.on ? "on" : "")"#,
        r#"["btn ", store.on ? "on" : ""]"#,
        Expect::Reported,
    ),
    Probe {
        declarations: r#"const BASE = "btn"; const SEP = " ";"#,
        ..probe(
            "const-join",
            r#"[BASE, read() ? "on" : ""].join(SEP)"#,
            r#"[BASE, read() ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    probe(
        "tab",
        r#""a\t" + (read() ? "b" : "")"#,
        r#"["a\t", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "form-feed",
        r#""a\u000C" + (read() ? "b" : "")"#,
        r#"["a\u000C", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "newline-join",
        r#"["a", read() ? "b" : ""].join("\n")"#,
        r#"["a", read() ? "b" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "number-prefix",
        r#"1 + (read() ? 2 : 3) + " btn""#,
        r#"[1 + (read() ? 2 : 3), " btn"]"#,
        Expect::Differs,
    ),
    probe(
        "two-parts",
        r#"`${read() ? "a" : "b"} ${active() ? "c" : "d"}`"#,
        r#"[read() ? "a" : "b", " ", active() ? "c" : "d"]"#,
        Expect::Differs,
    ),
    Probe {
        tag: "svg",
        ..probe(
            "svg",
            r#""btn " + (read() ? "on" : "")"#,
            r#"["btn ", read() ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    probe(
        "hole",
        r#"["base", , read() ? "on" : ""].join(" ")"#,
        r#"["base", , read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "null-item",
        r#"["base", null, read() ? "on" : ""].join(" ")"#,
        r#"["base", null, read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "undefined-item",
        r#"["base", undefined, read() ? "on" : ""].join(" ")"#,
        r#"["base", undefined, read() ? "on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "undefined-branch",
        r#"["base", read() ? "on" : undefined].join(" ")"#,
        r#"["base", read() ? "on" : undefined]"#,
        Expect::Reported,
    ),
    probe(
        "null-filtered",
        r#"["base", read() ? "on" : null].filter(Boolean).join(" ")"#,
        r#"["base", read() ? "on" : null].filter(Boolean)"#,
        Expect::Reported,
    ),
    probe(
        "empty-glue",
        r#""btn" + "" + (read() ? " on" : "")"#,
        r#"["btn", "", read() ? " on" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "neighbour-space",
        r#"`a${read() ? " b " : " c "}${active() ? "x" : "y"}`"#,
        r#"["a", read() ? " b " : " c ", active() ? "x" : "y"]"#,
        Expect::Differs,
    ),
    probe(
        "numbers",
        r#""btn " + (read() ? 10 : 2)"#,
        r#"["btn ", read() ? 10 : 2]"#,
        Expect::Differs,
    ),
    probe(
        "zero-item",
        r#"["btn", read() ? 0 : 1].join(" ")"#,
        r#"["btn", read() ? 0 : 1]"#,
        Expect::Differs,
    ),
    Probe {
        declarations: "const o = { on: true } as const;",
        ..probe(
            "closed-and-signal",
            r#""base " + (read() && o.on ? "on" : "")"#,
            r#"["base ", read() && o.on ? "on" : ""]"#,
            Expect::Reported,
        )
    },
    Probe {
        declarations: r#"const text = "ab";"#,
        ..probe(
            "string-call",
            r#""base " + (read() ? String(text) : "off")"#,
            r#"["base ", read() ? String(text) : "off"]"#,
            Expect::Reported,
        )
    },
    probe(
        "trim",
        r#"["base", read() ? " on ".trim() : "off"].join(" ")"#,
        r#"["base", read() ? " on ".trim() : "off"]"#,
        Expect::Reported,
    ),
    probe(
        "duplicate-token",
        r#""on " + (read() ? "on" : "")"#,
        r#"["on ", read() ? "on" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "multi-token",
        r#""a  b " + (read() ? " c  d" : "")"#,
        r#"["a  b ", read() ? " c  d" : ""]"#,
        Expect::Reported,
    ),
    probe(
        "escaped",
        r#""a&b " + (read() ? "<x>" : "'q'")"#,
        r#"["a&b ", read() ? "<x>" : "'q'"]"#,
        Expect::Reported,
    ),
    probe(
        "numeric-keys",
        r#""10 2 " + (read() ? "1" : "")"#,
        r#"["10 2 ", read() ? "1" : ""]"#,
        Expect::Differs,
    ),
    // ---- Reported only where the host says nothing hydrates: the same on a fresh client and
    // on the server, and a class only the server's value held stays after hydration.
    probe(
        "three-way",
        r#""base " + (read() === true ? "t" : read() === false ? "f" : "o")"#,
        r#"["base ", read() === true ? "t" : read() === false ? "f" : "o"]"#,
        Expect::Fresh,
    ),
    // sol-pr33 #2: a class only the server renders, behind a read that proves the re-run.
    // Reported where nothing hydrates before research F1; silent since (#264): the module's
    // `createSignal(isServer)` reads an import `executes` does not vouch for in this host, so
    // the module is not proven to complete and `App` is no entry (a recall loss).
    Probe {
        declarations: "const [server] = createSignal(isServer);",
        ..probe(
            "server-only-after",
            r#"`base ${read() ? "later" : server() ? "server" : "client"}`"#,
            r#"["base ", read() ? "later" : server() ? "server" : "client"]"#,
            Expect::Silent,
        )
    },
    probe(
        "server-only-join-after",
        r#"["base", read() ? "later" : isServer ? "server" : "client"].join(" ")"#,
        r#"["base", read() ? "later" : isServer ? "server" : "client"]"#,
        Expect::Fresh,
    ),
    // ---- Silent, the two forms differ: the declines.
    // sol-pr33 #2 as reviewed: the server's class stays after hydration. Silent wherever it is
    // compiled: its first read is of a signal nothing writes, the next one is on a branch.
    Probe {
        declarations: "const [server] = createSignal(isServer);",
        ..probe(
            "server-only",
            r#"`base ${server() ? "server" : read() ? "later" : "client"}`"#,
            r#"["base ", server() ? "server" : read() ? "later" : "client"]"#,
            Expect::Differs,
        )
    },
    probe(
        "server-only-join",
        r#"["base", isServer ? "server" : read() ? "later" : "client"].join(" ")"#,
        r#"["base", isServer ? "server" : read() ? "later" : "client"]"#,
        Expect::Differs,
    ),
    // sol-pr33 #1: a name a plain object inherits is never removed by the array form.
    probe(
        "inherited-to-string",
        r#"`base ${read() ? "toString" : ""}`"#,
        r#"["base ", read() ? "toString" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-value-of",
        r#""base " + (read() ? "valueOf" : "")"#,
        r#"["base ", read() ? "valueOf" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-has-own-property",
        r#"["base", read() ? "hasOwnProperty" : ""].join(" ")"#,
        r#"["base", read() ? "hasOwnProperty" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-is-prototype-of",
        r#"["base", read() && "isPrototypeOf"].filter(Boolean).join(" ")"#,
        r#"["base", read() && "isPrototypeOf"].filter(Boolean)"#,
        Expect::Differs,
    ),
    probe(
        "inherited-property-is-enumerable",
        r#"`base ${read() ? "propertyIsEnumerable" : ""}`"#,
        r#"["base ", read() ? "propertyIsEnumerable" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-to-locale-string",
        r#"`base ${read() ? "toLocaleString" : ""}`"#,
        r#"["base ", read() ? "toLocaleString" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-define-getter",
        r#"`base ${read() ? "__defineGetter__" : ""}`"#,
        r#"["base ", read() ? "__defineGetter__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-define-setter",
        r#"`base ${read() ? "__defineSetter__" : ""}`"#,
        r#"["base ", read() ? "__defineSetter__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-lookup-getter",
        r#"`base ${read() ? "__lookupGetter__" : ""}`"#,
        r#"["base ", read() ? "__lookupGetter__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-lookup-setter",
        r#"`base ${read() ? "__lookupSetter__" : ""}`"#,
        r#"["base ", read() ? "__lookupSetter__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-constructor",
        r#"`base ${read() ? "constructor" : ""}`"#,
        r#"["base ", read() ? "constructor" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "inherited-among-others",
        r#"`base ${read() ? "on toString" : "off"}`"#,
        r#"["base ", read() ? "on toString" : "off"]"#,
        Expect::Differs,
    ),
    // sol-pr33 #3: a class that stays moves against the ones that change.
    probe(
        "shared-token",
        r#"`base ${read() ? "on shared" : "shared"}`"#,
        r#"["base ", read() ? "on shared" : "shared"]"#,
        Expect::Differs,
    ),
    probe(
        "shared-token-last",
        r#"`base ${read() ? "shared on" : "shared"}`"#,
        r#"["base ", read() ? "shared on" : "shared"]"#,
        Expect::Silent,
    ),
    probe(
        "changing-first",
        r#"`${read() ? "on" : ""} base`"#,
        r#"[read() ? "on" : "", " base"]"#,
        Expect::Differs,
    ),
    probe(
        "changing-middle",
        r#"`base ${read() ? "on" : ""} end`"#,
        r#"["base ", read() ? "on" : "", " end"]"#,
        Expect::Differs,
    ),
    probe(
        "two-toggles",
        r#"["base", read() && "a", active() && "b"].filter(Boolean).join(" ")"#,
        r#"["base", read() && "a", active() && "b"].filter(Boolean)"#,
        Expect::Differs,
    ),
    probe(
        "reordered-branches",
        r#"`base ${read() ? "x y" : "y x"}`"#,
        r#"["base ", read() ? "x y" : "y x"]"#,
        Expect::Differs,
    ),
    probe(
        "index-key",
        r#"`base ${read() ? "1" : "0"}`"#,
        r#"["base ", read() ? "1" : "0"]"#,
        Expect::Differs,
    ),
    probe(
        "index-key-fixed",
        r#"`base 7 ${read() ? "on" : ""}`"#,
        r#"["base 7 ", read() ? "on" : ""]"#,
        Expect::Differs,
    ),
    // sol-pr33 #6: a repeat of a class already there is no second class.
    probe(
        "anchor-repeated",
        r#"`base ${read() ? "base" : ""}`"#,
        r#"["base ", read() ? "base" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "membership-constant",
        r#"`base on off ${read() ? "on" : "off"}`"#,
        r#"["base on off ", read() ? "on" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "repeat-in-branch",
        r#"`base ${read() ? "on on" : "off"}`"#,
        r#"["base ", read() ? "on on" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp",
        r#""a " + (read() ? "b" : "")"#,
        r#"["a ", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-branch",
        r#""base " + (read() ? "a b" : "off")"#,
        r#"["base ", read() ? "a b" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-nested-quasi",
        r#""base " + `a ${read() ? "b" : "c"}`"#,
        r#"["base ", `a ${read() ? "b" : "c"}`]"#,
        Expect::Differs,
    ),
    probe(
        "nbsp-string-call",
        r#""base " + (read() ? String("a b") : "off")"#,
        r#"["base ", read() ? String("a b") : "off"]"#,
        Expect::Differs,
    ),
    Probe {
        declarations: r#"const text = "a b";"#,
        ..probe(
            "nbsp-string-alias",
            r#""base " + (read() ? String(text) : "off")"#,
            r#"["base ", read() ? String(text) : "off"]"#,
            Expect::Differs,
        )
    },
    probe(
        "vertical-tab",
        r#""a\u000b" + (read() ? "b" : "")"#,
        r#"["a\u000b", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "undefined-token",
        r#""btn " + (read() ? "undefined" : "")"#,
        r#"["btn ", read() ? "undefined" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "proto-token",
        r#""btn " + (read() ? "__proto__" : "")"#,
        r#"["btn ", read() ? "__proto__" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "glued-undefined",
        r#"`un${read() ? "defined" : "known"} ${read() ? "on" : "off"}`"#,
        r#"["un" + (read() ? "defined" : "known"), read() ? "on" : "off"]"#,
        Expect::Differs,
    ),
    probe(
        "converted-logical",
        r#"`base ${read() && "on"}`"#,
        r#"["base ", read() && "on"]"#,
        Expect::Differs,
    ),
    probe(
        "false-item",
        r#"[false, "a", read() ? "b" : ""].join(" ")"#,
        r#"[false, "a", read() ? "b" : ""]"#,
        Expect::Differs,
    ),
    probe(
        "logical-item",
        r#"["a", read() && "b"].join(" ")"#,
        r#"["a", read() && "b"]"#,
        Expect::Differs,
    ),
    probe(
        "true-filtered",
        r#"["a", read() ? true : "b"].filter(Boolean).join(" ")"#,
        r#"["a", read() ? true : "b"].filter(Boolean)"#,
        Expect::Differs,
    ),
    probe(
        "null-converted",
        r#""btn " + (read() ? null : "x")"#,
        r#"["btn ", read() ? null : "x"]"#,
        Expect::Differs,
    ),
    probe(
        "nan",
        r#""btn " + (read() ? NaN : 1)"#,
        r#"["btn ", read() ? NaN : 1]"#,
        Expect::Differs,
    ),
    probe(
        "one-name",
        r#""btn-" + (read() ? "a" : "b")"#,
        r#"["btn-", read() ? "a" : "b"]"#,
        Expect::Differs,
    ),
    probe(
        "nested-array",
        r#"["base", [read() ? "x" : "y", "z"]].join(" ")"#,
        r#"["base", [read() ? "x" : "y", "z"]]"#,
        Expect::Differs,
    ),
    Probe {
        declarations: r#"function nested(): string[] { return ["a b", "also"]; }"#,
        ..probe(
            "array-call",
            r#"["base", read() ? nested() : "off"].join(" ")"#,
            r#"["base", read() ? nested() : "off"]"#,
            Expect::Differs,
        )
    },
    probe(
        "spread-undefined",
        r#"["base", ...["undefined"], read() ? "on" : ""].join(" ")"#,
        r#"["base", ...["undefined"], read() ? "on" : ""]"#,
        Expect::Differs,
    ),
    Probe {
        extra: r#"ref={(el: any) => { el.classList.add("external"); }}"#,
        ..probe(
            "ref",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Differs,
        )
    },
    Probe {
        declarations: r#"const setup = (el: any) => { el.classList.add("external"); };"#,
        extra: "ref={setup}",
        ..probe(
            "ref-named",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Differs,
        )
    },
    // ---- Silent, no witness: missed reports and declines whose forms agree here.
    probe(
        "untrack",
        r#"["base", untrack(read) ? "on" : ""].join(" ")"#,
        r#"["base", untrack(read) ? "on" : ""]"#,
        Expect::Silent,
    ),
    Probe {
        declarations: "const o = { on: true } as const;",
        ..probe(
            "closed-data",
            r#""base " + (o.on ? "on" : "")"#,
            r#"["base ", o.on ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    probe(
        "correlated",
        r#"[read() ? "on" : "", read() ? "" : "off"].join(" ")"#,
        r#"[read() ? "on" : "", read() ? "" : "off"]"#,
        Expect::Silent,
    ),
    probe(
        "unreachable-leaf",
        r#"["base", (read() && "on") && ""].filter(Boolean).join(" ")"#,
        r#"["base", (read() && "on") && ""].filter(Boolean)"#,
        Expect::Silent,
    ),
    probe(
        "single-class",
        r#"[" ", read() ? "on" : "off"].join(" ")"#,
        r#"[" ", read() ? "on" : "off"]"#,
        Expect::Silent,
    ),
    Probe {
        extra: r#"{...{ class: "override" }}"#,
        ..probe(
            "spread-after",
            r#""base " + (read() ? "on" : "")"#,
            r#"["base ", read() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    // sol-pr33 #5: sources nothing changes prove no re-run (`evaluation.rs` holds the counts).
    Probe {
        declarations: "const fixed = createMemo(() => untrack(read));",
        ..probe(
            "memo-over-untrack",
            r#"`base ${fixed() ? "on" : ""}`"#,
            r#"["base ", fixed() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    Probe {
        declarations: "const always = createMemo(() => true);",
        ..probe(
            "memo-over-constant",
            r#"`base ${always() ? "on" : ""}`"#,
            r#"["base ", always() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    Probe {
        declarations: "const [idle] = createSignal(true);",
        ..probe(
            "signal-never-written",
            r#"`base ${idle() ? "on" : ""}`"#,
            r#"["base ", idle() ? "on" : ""]"#,
            Expect::Silent,
        )
    },
    probe(
        "carriage-return",
        r#""base " + (read() ? "a\rb" : "off")"#,
        r#"["base ", read() ? "a\rb" : "off"]"#,
        Expect::Silent,
    ),
];

/// The probe's module: the signals from the server's and the client's initial states, the
/// timer chain, and the element writing `class={value}`.
fn source(probe: &Probe, value: &str, (server, client): (usize, usize)) -> String {
    let tag = probe.tag;
    format!(
        r#"import {{ createSignal, createMemo, createStore, untrack }} from "solid-js";
import {{ isServer }} from "@solidjs/web";
import {{ log }} from "solid-equiv";
const __states: any[] = {STATES};
const __steps: number[][] = {STEPS};
const __at = isServer ? {server} : {client};
const [read, setRead] = createSignal<any>(__states[__at]);
const [active, setActive] = createSignal<any>(__states[(__at + 3) % __states.length]);
const [n, setN] = createSignal<any>(__states[(__at + 2) % __states.length]);
const memo = createMemo(() => read());
const [store, setStore] = createStore<any>({{ on: __states[__at] }});
{declarations}
let __el: any;
let __i = 0;
const __step = () => {{
  if (__el) log("cls " + JSON.stringify([__el.getAttribute("class"), __el.parentNode.getAttribute("data-from")]));
  if (__i < __steps.length) {{
    const [r, a, m] = __steps[__i++];
    setRead(__states[r]);
    setActive(__states[a]);
    setN(__states[m]);
    setStore((s: any) => {{ s.on = __states[r]; }});
    setTimeout(__step);
  }}
}};
setTimeout(__step);
export const App = () => <section data-from={{isServer ? "server" : "client"}} ref={{(el: any) => (__el = el.firstChild)}}><{tag} class={{{value}}} {extra} /></section>;
"#,
        declarations = probe.declarations,
        extra = probe.extra,
    )
}

/// A DOM compile's host: the effect wrapper on, and whether it hydrates (`None`: not known).
fn host(hydratable: Option<bool>, effect_wrapper: bool) -> RenderConfig {
    RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        hydratable: hydratable.into(),
        effect_wrapper: Known::Known(effect_wrapper),
        ..RenderConfig::UNKNOWN
    }
}

/// The module the rule reads for the probe module `source` (any placement): the runner's own
/// top-level code left out, which `executes` (research F1) does not prove completes (the
/// `isServer` read, the states read by index, the timer, the section's `ref` and `data-from`),
/// so the exported `App` is an entry the client build runs; the signals start from no state.
/// The rule filters on `executes` (#264): with the runner's code, it would prove no element
/// is created. The runner runs `source` itself.
fn checked(source: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in source.lines() {
        if line.starts_with("const __at = ") || line == "setTimeout(__step);" {
            continue;
        }
        lines.push(
            line.replace("__states[(__at + 3) % __states.length]", "null")
                .replace("__states[(__at + 2) % __states.length]", "null")
                .replace("__states[__at]", "null")
                // F4 (#328): a computed read whose key the module cannot tell is opaque; the
                // checked module reads the states by a method instead, the same value.
                .replace("__states[r]", "__states.at(r)")
                .replace("__states[a]", "__states.at(a)")
                .replace("__states[m]", "__states.at(m)")
                .replace(
                    r#"<section data-from={isServer ? "server" : "client"} ref={(el: any) => (__el = el.firstChild)}>"#,
                    "<section>",
                ),
        );
    }
    let checked = lines.join("\n");
    assert!(
        !checked.contains("__at") && !checked.contains("<section data-from"),
        "{checked}"
    );
    checked
}

/// Whether the rule reports on `source` (as [`checked`] reads it) under the host configuration
/// `render`.
fn reported(source: &str, render: &RenderConfig) -> bool {
    let source = &checked(source);
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let options = AnalysisOptions {
        host: Host {
            render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    !diagnostics.is_empty()
}

/// The class tokens of `class` as HTML splits them, in order, repeats kept (`None`: no
/// attribute).
fn classes(class: Option<&str>) -> Vec<String> {
    class
        .unwrap_or("")
        .split(['\t', '\n', '\u{c}', '\r', ' '])
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The `class` attribute of the probe's element in a serialized tree (`<tag a="v" .p=v>`).
fn class_in(tree: &str, tag: &str) -> Option<Option<String>> {
    let start = tree.find(&format!("<{tag}"))? + tag.len() + 1;
    let bytes = tree.as_bytes();
    let mut at = start;
    while at < bytes.len() && bytes[at] == b' ' {
        at += 1;
        let eq = tree[at..].find('=')? + at;
        let name = tree[at..eq].to_owned();
        at = eq + 1;
        let value = if bytes[at] == b'"' {
            let begin = at;
            at += 1;
            while bytes[at] != b'"' {
                if bytes[at] == b'\\' {
                    at += 1;
                }
                at += 1;
            }
            at += 1;
            serde_json::from_str::<String>(&tree[begin..at]).ok()?
        } else {
            let begin = at;
            while at < bytes.len() && !matches!(bytes[at], b' ' | b'>') {
                at += 1;
            }
            tree[begin..at].to_owned()
        };
        if name.eq_ignore_ascii_case("class") {
            return Some(Some(value));
        }
    }
    Some(None)
}

/// What one mode of a run left: the class tokens at each observed state, and where the
/// element came from at each logged one (`server`: adopted; `client`: created).
#[derive(Debug, PartialEq, Eq)]
struct Observed {
    states: Vec<Vec<String>>,
    from: Vec<String>,
}

/// What a run left, per mode (DOM, hydration, SSR).
fn observed(logs: &serde_json::Value, tag: &str) -> [Option<Observed>; 3] {
    let lines = |run: &str| -> Option<Vec<String>> {
        let (_, lines) = logs
            .as_object()?
            .iter()
            .find(|(name, _)| name.starts_with(run))?;
        Some(
            lines
                .as_array()?
                .iter()
                .filter_map(|line| line.as_str().map(str::to_owned))
                .collect(),
        )
    };
    let client = |run: &str, settled: &str| -> Option<Observed> {
        let lines = lines(run)?;
        let mut states = Vec::new();
        let mut from = Vec::new();
        for state in lines
            .iter()
            .filter_map(|line| line.strip_prefix("order log cls "))
        {
            let (class, origin): (Option<String>, Option<String>) =
                serde_json::from_str(state).expect("a JSON state");
            states.push(classes(class.as_deref()));
            from.push(origin.unwrap_or_default());
        }
        let tree = lines.iter().find_map(|line| line.strip_prefix(settled))?;
        states.push(classes(class_in(tree, tag)?.as_deref()));
        Some(Observed { states, from })
    };
    let server = || -> Option<Observed> {
        let lines = lines("server a:ssr #")?;
        let tree = lines.iter().find_map(|line| line.strip_prefix("html "))?;
        Some(Observed {
            states: vec![classes(class_in(tree, tag)?.as_deref())],
            from: Vec::new(),
        })
    };
    [
        client("client a:dom", "dom settled: "),
        client("hydrate a:domH", "dom hydrated: "),
        server(),
    ]
}

fn cases(sources: &[String]) -> Vec<CaseInput> {
    sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            CaseInput::single(Input {
                path: format!("structured-class/{index}.tsx").into(),
                filename: format!("structured-class-{index}.tsx"),
                source: source.clone(),
                kind: InputKind::Jsx,
            })
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_shapes_render_the_same_as_their_structured_form() {
    let ours = Backend::parse("ours").unwrap();
    // One case per probe, form and pair of initial states.
    let mut sources = Vec::new();
    for probe in PROBES {
        for initial in INITIAL {
            sources.push(source(probe, probe.original, initial));
            sources.push(source(probe, probe.structured, initial));
        }
    }
    let cases = cases(&sources);
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 8,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let results = run(&cases, &config);
    let mut failures = Vec::new();
    let (mut reported_probes, mut fresh_probes, mut witnesses, mut compared) =
        (0usize, 0usize, 0usize, 0usize);
    let (may_hydrate, never_hydrates) = (host(None, true), host(Some(false), true));
    let (hydrates, wrapper_unknown, wrapper_off) = (
        host(Some(true), true),
        RenderConfig {
            effect_wrapper: Known::Unknown,
            ..host(Some(false), true)
        },
        host(Some(false), false),
    );
    let server_compile = RenderConfig {
        generate: Known::Known(OutputMode::Ssr),
        ..host(Some(false), true)
    };
    for (index, probe) in PROBES.iter().enumerate() {
        let module = &sources[index * INITIAL.len() * 2];
        let lint = reported(module, &may_hydrate);
        let lint_fresh = reported(module, &never_hydrates);
        let (expected, expected_fresh) = match probe.expect {
            Expect::Reported => (true, true),
            Expect::Fresh => (false, true),
            Expect::Differs | Expect::Silent => (false, false),
        };
        if (lint, lint_fresh) != (expected, expected_fresh) {
            failures.push(format!(
                "{}: reported {lint} (may hydrate), {lint_fresh} (never hydrates), expected {:?}",
                probe.id, probe.expect
            ));
        }
        // A host that hydrates is one that may; no effect, or a compile for the server: silent.
        if reported(module, &hydrates) != lint
            || reported(module, &wrapper_unknown)
            || reported(module, &wrapper_off)
            || reported(module, &server_compile)
            || reported(module, &RenderConfig::UNKNOWN)
        {
            failures.push(format!("{}: the host premises are not held", probe.id));
        }
        let (mut differs, mut hydration_differs) = (false, false);
        for (step, initial) in INITIAL.iter().enumerate() {
            let at = (index * INITIAL.len() + step) * 2;
            let (original, structured) = (&results[at], &results[at + 1]);
            for (form, result) in [("original", original), ("structured", structured)] {
                if result.crashed() {
                    failures.push(format!(
                        "{} ({form}, from {initial:?}): {:?}",
                        probe.id, result.crash
                    ));
                }
            }
            let (Some(left), Some(right)) = (&original.logs, &structured.logs) else {
                failures.push(format!("{} (from {initial:?}): no logs", probe.id));
                continue;
            };
            let left = observed(left, probe.tag);
            let right = observed(right, probe.tag);
            for (mode, (left, right)) in ["dom", "hydration", "ssr"]
                .iter()
                .zip(left.iter().zip(right.iter()))
            {
                let (Some(left), Some(right)) = (left, right) else {
                    failures.push(format!(
                        "{} {mode} (from {initial:?}): no tree ({left:?} / {right:?})",
                        probe.id
                    ));
                    continue;
                };
                // Both forms logged every state, on an element of the expected origin.
                let origin = match *mode {
                    "dom" => "client",
                    _ => "server",
                };
                for (form, side) in [("original", left), ("structured", right)] {
                    if *mode == "ssr" {
                        continue;
                    }
                    if side.states.len() != STEPS_LEN + 2 {
                        failures.push(format!(
                            "{} {mode} {form} (from {initial:?}): {} states logged",
                            probe.id,
                            side.states.len()
                        ));
                    }
                    if side.from.iter().any(|from| from != origin) {
                        failures.push(format!(
                            "{} {mode} {form} (from {initial:?}): the element is not the {origin}'s: {:?}",
                            probe.id, side.from
                        ));
                    }
                }
                compared += left.states.len();
                if left.states != right.states {
                    differs = true;
                    hydration_differs |= *mode == "hydration";
                    let held = match probe.expect {
                        Expect::Reported => true,
                        Expect::Fresh => *mode != "hydration",
                        Expect::Differs | Expect::Silent => false,
                    };
                    if held {
                        failures.push(format!(
                            "{} {mode} (from {initial:?}): `{}` left {:?}, `{}` left {:?}",
                            probe.id, probe.original, left.states, probe.structured, right.states
                        ));
                    }
                }
            }
        }
        match probe.expect {
            Expect::Reported => reported_probes += 1,
            Expect::Fresh if !hydration_differs => failures.push(format!(
                "{}: silent where it may hydrate, but no hydration differed",
                probe.id
            )),
            Expect::Fresh => fresh_probes += 1,
            Expect::Differs if !differs => failures.push(format!(
                "{}: silent as a decline, but `{}` and `{}` rendered the same everywhere",
                probe.id, probe.original, probe.structured
            )),
            Expect::Differs => witnesses += 1,
            Expect::Silent => {}
        }
    }
    eprintln!(
        "structured class: {reported_probes} reported shapes and {fresh_probes} fresh-only ones held the same class sequences, {witnesses} declines witnessed, {compared} states compared"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(reported_probes >= 25, "{reported_probes} reported probes");
    // 3 before research F1 (#264): `server-only-after` is a recall loss (above).
    assert!(fresh_probes >= 2, "{fresh_probes} fresh-only probes");
    assert!(witnesses >= 50, "{witnesses} witnesses");
}

/// sol-pr33 #4: with `effectWrapper` off the compiler binds nothing in an effect, so the class
/// is written once and stays whatever the signals do; with it on, the same sources change.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn without_the_effect_wrapper_the_class_is_written_once() {
    let on = Backend::parse("ours").unwrap();
    let off = Backend::parse("ours+effectWrapper=").unwrap();
    let probes: Vec<&Probe> = PROBES
        .iter()
        .filter(|probe| probe.expect == Expect::Reported)
        .collect();
    let sources: Vec<String> = probes
        .iter()
        .map(|probe| source(probe, probe.original, (0, 0)))
        .collect();
    let cases = cases(&sources);
    let mut changed = [0usize; 2];
    for (side, backend) in [&on, &off].into_iter().enumerate() {
        let config = Config {
            a: backend,
            b: backend,
            threads: 8,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        for (probe, result) in probes.iter().zip(run(&cases, &config)) {
            assert!(!result.crashed(), "{}: {:?}", probe.id, result.crash);
            let logs = result.logs.as_ref().expect("the logs");
            let [dom, hydration, _] = observed(logs, probe.tag);
            for (mode, observed) in [("dom", dom), ("hydration", hydration)] {
                let observed = observed.unwrap_or_else(|| panic!("{} {mode}: no tree", probe.id));
                assert_eq!(observed.states.len(), STEPS_LEN + 2, "{} {mode}", probe.id);
                let moved = observed
                    .states
                    .iter()
                    .any(|state| *state != observed.states[0]);
                changed[side] += usize::from(moved);
                assert_eq!(
                    moved,
                    side == 0,
                    "{} {mode}, effect wrapper {}: {:?}",
                    probe.id,
                    if side == 0 { "on" } else { "off" },
                    observed.states
                );
            }
        }
    }
    assert!(changed[0] >= 50 && changed[1] == 0, "{changed:?}");
}

/// A placement of the probe's element: its name, and the probe's module rewritten.
type Placement = (&'static str, fn(String) -> String);

/// Where else the reported shapes are written: JSX outside any component, an effect shared
/// with other attributes, under `Show`, in a `For` row.
const PLACEMENTS: &[Placement] = &[
    ("top-level", |module| {
        module
            .replace(
                "export const App = () => <section",
                "const __jsx = <section",
            )
            .replace(
                "</section>;",
                "</section>;\nexport const App = () => __jsx;",
            )
    }),
    // The other attributes proven to complete (#277): `title={String(read())}`, a call, is not.
    ("merged-effect", |module| {
        module.replace(
            " class={",
            " title={read() ? \"t\" : \"f\"} lang={active() ? \"a\" : \"b\"} class={",
        )
    }),
    ("in-show", |module| {
        module
            .replace(
                "import { isServer }",
                "import { Show } from \"solid-js\";\nimport { isServer }",
            )
            .replace("<section data-from", "<Show when={true}><section data-from")
            .replace("</section>;", "</section></Show>;")
    }),
    ("in-for", |module| {
        module
            .replace(
                "import { isServer }",
                "import { For } from \"solid-js\";\nimport { isServer }",
            )
            .replace(
                "<section data-from",
                "<For each={[1]}>{() => <section data-from",
            )
            .replace("</section>;", "</section>}</For>;")
    }),
];

/// The reported shapes hold in the other placements of the element and in dev output too: the
/// rule reports each, the string re-runs, and both forms leave the same sequences (agreeing
/// and mismatched hydrations included).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_shapes_hold_in_other_placements_and_in_dev_output() {
    let probes: Vec<&Probe> = PROBES
        .iter()
        .filter(|probe| probe.expect == Expect::Reported)
        .collect();
    let initials = [(0, 0), (0, 1), (5, 1)];
    let mut failures = Vec::new();
    let mut moved = 0usize;
    for backend in ["ours", "ours+dev=true"] {
        let ours = Backend::parse(backend).unwrap();
        for (name, place) in PLACEMENTS {
            // The dev output of the plain placement is the first test's sources under `dev`.
            let mut sources = Vec::new();
            for probe in &probes {
                for initial in initials {
                    for value in [probe.original, probe.structured] {
                        let module = source(probe, value, initial);
                        let placed = place(module.clone());
                        assert_ne!(placed, module, "{name}: the placement applies");
                        sources.push(placed);
                    }
                }
            }
            let cases = cases(&sources);
            let config = Config {
                a: &ours,
                b: &ours,
                threads: 8,
                save_a: None,
                normalize_keys: false,
                fix_check: None,
                dump: true,
                progress: false,
            };
            let results = run(&cases, &config);
            // Under `<Show>`'s children or in a `<For>` callback, silent since research F1
            // (#264): neither is an entry `executes` follows (a component's children are
            // deferred; a callback is F2's), so it proves no element there is created (recall
            // losses: each re-ran below).
            let lost = matches!(*name, "in-show" | "in-for");
            for (index, probe) in probes.iter().enumerate() {
                let id = format!("{backend} {name} {}", probe.id);
                if reported(&sources[index * initials.len() * 2], &host(None, true)) == lost {
                    failures.push(format!("{id}: reported {}", !lost));
                }
                for (step, initial) in initials.iter().enumerate() {
                    let at = (index * initials.len() + step) * 2;
                    let (original, structured) = (&results[at], &results[at + 1]);
                    if original.crashed() || structured.crashed() {
                        failures.push(format!(
                            "{id} (from {initial:?}): {:?} / {:?}",
                            original.crash, structured.crash
                        ));
                        continue;
                    }
                    let left = observed(original.logs.as_ref().expect("logs"), probe.tag);
                    let right = observed(structured.logs.as_ref().expect("logs"), probe.tag);
                    for (mode, (left, right)) in ["dom", "hydration", "ssr"]
                        .iter()
                        .zip(left.iter().zip(right.iter()))
                    {
                        let (Some(left), Some(right)) = (left, right) else {
                            failures.push(format!("{id} {mode} (from {initial:?}): no tree"));
                            continue;
                        };
                        if left.states != right.states {
                            failures.push(format!(
                                "{id} {mode} (from {initial:?}): {:?} / {:?}",
                                left.states, right.states
                            ));
                        }
                        if *mode != "ssr" {
                            if left.states.len() != STEPS_LEN + 2
                                || right.states.len() != STEPS_LEN + 2
                            {
                                failures.push(format!("{id} {mode}: states missing"));
                            }
                            if left.states.iter().all(|state| *state == left.states[0]) {
                                failures.push(format!("{id} {mode}: the string never re-ran"));
                            }
                            moved += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(moved >= 1_000, "{moved} client runs");
}

/// What a #277 probe's class effect does at runtime, and what the rule says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Runs {
    /// Reported: the class is computed at creation and at each of the three writes.
    Live,
    /// Silent: a throw elsewhere in the template stops the effect (computed at most once).
    Dead,
    /// Silent, yet the effect re-runs at each write: a part not proven (a recall loss).
    Lost,
}

/// Issue #277's probes (fact M6, P1: `Oracle::template`): the element's JSX (`@C@` its class
/// attribute), and what it does. The design's live twins (each stays unproven) beside its
/// positive controls (reported, four computations).
const TEMPLATE_PROBES: &[(&str, Runs)] = &[
    ("<div @C@ />", Runs::Live),
    ("<div title={null.x} @C@ />", Runs::Dead),
    ("<div title={kind()} @C@ />", Runs::Live),
    ("<div title={fail()} @C@ />", Runs::Dead),
    (r#"<div title={kind() ? "a" : "b"} @C@ />"#, Runs::Live),
    ("<div @C@>{null.x}</div>", Runs::Dead),
    ("<div @C@>{kind()}</div>", Runs::Live),
    ("<section><div @C@ />{null.x}</section>", Runs::Dead),
    ("<section><div @C@ />{kind()}</section>", Runs::Live),
    ("<section><div @C@ /><Boom /></section>", Runs::Dead),
    // A component child: a props-blind local one whose body returns what the renderer takes
    // (fact M6, P3a); one reading its props, returning a function, given a spread: not.
    ("<section><div @C@ /><Pass /></section>", Runs::Live),
    (
        "<section><div @C@ /><Reads a={null.x} /></section>",
        Runs::Dead,
    ),
    (
        "<section><div @C@ /><Reads a={kind()} /></section>",
        Runs::Lost,
    ),
    ("<section><div @C@ /><Fn /></section>", Runs::Dead),
    ("<section><div @C@ /><Pass {...sp} /></section>", Runs::Lost),
    // A component child reading its props (fact M6, P3b): each read runs the tag's getter,
    // judged at the tag; a signal read in one is not vouched there, and P1 judges a getter no
    // read runs all the same (recall losses).
    ("<section><div @C@ /><Reader a={1} /></section>", Runs::Live),
    ("<section><div @C@ /><Reader /></section>", Runs::Live),
    (
        "<section><div @C@ /><Reader a={1} b={null.x} /></section>",
        Runs::Lost,
    ),
    (
        "<section><div @C@ /><Reader a={null.x} /></section>",
        Runs::Dead,
    ),
    (
        "<section><div @C@ /><Reader a={fail()} /></section>",
        Runs::Dead,
    ),
    (
        "<section><div @C@ /><Reader a={kind()} /></section>",
        Runs::Lost,
    ),
    ("<section><div @C@ /><Picks a={1} /></section>", Runs::Live),
    (
        "<section><div @C@ /><Picks a={null.x} /></section>",
        Runs::Dead,
    ),
    ("<div @C@ id={null.x} />", Runs::Dead),
    ("<div @C@ id={kind()} />", Runs::Live),
    ("<div @C@><span title={null.x} /></div>", Runs::Dead),
    ("<div @C@><span title={kind()} /></div>", Runs::Live),
    ("<template><div @C@ /></template>", Runs::Dead),
    ("<section><div @C@ /></section>", Runs::Live),
    (
        r#"<section><div @C@ /><p class={null.x ? "on" : ""} /></section>"#,
        Runs::Dead,
    ),
    (
        r#"<section><div @C@ /><p class={active() ? "on" : ""} /></section>"#,
        Runs::Live,
    ),
    ("<div @C@ onClick={() => flip()} />", Runs::Live),
    ("<div @C@ ref={(el) => el} />", Runs::Lost),
    ("<div @C@ {...{}} />", Runs::Lost),
    ("<div @C@>{`n ${kind()}`}</div>", Runs::Live),
    (r#"<div @C@ title={"a" + kind()} />"#, Runs::Live),
    (
        r#"<div @C@ title={"a" + (active() ? "x" : "y")} />"#,
        Runs::Live,
    ),
    ("<my-el><div @C@ /></my-el>", Runs::Lost),
    (
        "<section><div @C@ /><Pass a={null.x} /></section>",
        Runs::Lost,
    ),
    (
        "<section><div @C@ /><Pass a={kind()} /></section>",
        Runs::Live,
    ),
    (
        "<section><div @C@ /><Pass>{null.x}</Pass></section>",
        Runs::Lost,
    ),
    (
        "<section><div @C@ /><Pass>{kind()}</Pass></section>",
        Runs::Live,
    ),
    // A props member's value may be an object or a function: not proven.
    ("<div title={props.t} @C@ />", Runs::Lost),
    ("<div title={props.t.x} @C@ />", Runs::Lost),
    ("<div @C@>{props.children}</div>", Runs::Lost),
    ("<div @C@>{props.children.x}</div>", Runs::Lost),
    // P2 (survival after creation): a throw after the template, up to the entry, disposes
    // its effect after one computation.
    ("[<div @C@ />, <Boom />]", Runs::Dead),
    ("{ const t = <div @C@ />; null.x; return t; }", Runs::Dead),
    ("{ const t = <div @C@ />; return t; }", Runs::Live),
    (
        "{ const Kid = () => <div @C@ />; return <section><Kid /><Boom /></section>; }",
        Runs::Dead,
    ),
    (
        "{ const Kid = () => <div @C@ />; return <section><Kid /></section>; }",
        Runs::Live,
    ),
    (
        "{ const Kid = () => <div @C@ />; return <section><Kid /><Pass /></section>; }",
        Runs::Live,
    ),
    (
        "{ const Kid = () => <div @C@ />; return <section><Kid /><Reads a={null.x} /></section>; }",
        Runs::Dead,
    ),
    (
        "{ const Kid = () => <div @C@ />; return <section><Kid /><Reader a={1} /></section>; }",
        Runs::Live,
    ),
    (
        "{ const Kid = () => <div @C@ />; return <section><Kid /><Reader a={null.x} /></section>; }",
        Runs::Dead,
    ),
    (
        "{ const Kid = () => <div @C@ />; return <section><Kid />{null.x}</section>; }",
        Runs::Dead,
    ),
    (
        "{ try { return <div @C@ />; } finally { null.x; } }",
        Runs::Dead,
    ),
    ("{ try { return <div @C@ />; } finally {} }", Runs::Live),
    // Under `<Errored>` the effect lives on past the throw: silent all the same (completion is
    // required either way; a recall loss).
    (
        "{ const Kid = () => { const t = <div @C@ />; null.x; return t; }; return <Errored fallback={<i />}><Kid /></Errored>; }",
        Runs::Lost,
    ),
    (
        "<Errored fallback={<i />}>{[<div @C@ />, <Boom />]}</Errored>",
        Runs::Lost,
    ),
    // Rendered twice, the first render's later code throwing.
    (
        "{ const Kid = () => <div @C@ />; const Two = () => { const k = <Kid />; null.x; return k; }; return <section><Two /><Kid /></section>; }",
        Runs::Dead,
    ),
    // Every site must survive, but one in a function that never runs.
    (
        "{ const Kid = () => <div @C@ />; const Two = () => { const k = <Kid />; null.x; return k; }; return <section><Kid /></section>; }",
        Runs::Live,
    ),
    // What the function returns: an insert reads `nodeType`, calls a function.
    ("{ const t = <div @C@ />; return odd; }", Runs::Dead),
    (
        "{ const t = <div @C@ />; return [t, () => null.x]; }",
        Runs::Dead,
    ),
    (
        "{ const t = <div @C@ />; let v = odd; return <section>{t}{v}</section>; }",
        Runs::Dead,
    ),
    // Each guard alone: a local binding the insert calls, a local object whose `nodeType`
    // throws.
    (
        "{ const t = <div @C@ />; let v = () => null.x; return <section>{t}{v}</section>; }",
        Runs::Dead,
    ),
    (
        "{ const t = <div @C@ />; const o = { get nodeType() { throw 0; } }; return o; }",
        Runs::Dead,
    ),
    (
        "{ const t = <div @C@ />; return <section>{t}</section>; }",
        Runs::Live,
    ),
    (
        "{ let v = 1; v = <div @C@ />; return <section>{v}</section>; }",
        Runs::Live,
    ),
    (
        r#"{ let v = <div @C@ />; if (kind() === "z") v = () => null.x; return <section>{v}</section>; }"#,
        Runs::Lost,
    ),
    // An effect half runs at the flush, after the render: its throw disposes the template,
    // wherever the effect is created. A compute half's or a memo's throw is caught.
    (
        "{ createEffect(() => 0, () => { null.x; }); return <div @C@ />; }",
        Runs::Dead,
    ),
    (
        "{ const t = <div @C@ />; createEffect(() => 0, () => { null.x; }); return t; }",
        Runs::Dead,
    ),
    (
        "{ const t = <div @C@ />; createEffect(() => 0, () => () => null.x); return t; }",
        Runs::Lost,
    ),
    (
        "{ const t = <div @C@ />; createEffect(() => 0, () => {}); return t; }",
        Runs::Live,
    ),
    // Caught, but logged by the error handler, which an unseen `<Errored>` answers.
    (
        "{ const t = <div @C@ />; createEffect(() => null.x, () => {}); return t; }",
        Runs::Lost,
    ),
    // A store's derive function: caught, and handed to no handler.
    (
        "{ const t = <div @C@ />; createStore(() => { null.x; }, {}); return t; }",
        Runs::Live,
    ),
    (
        "{ const t = <div @C@ />; createProjection(() => { null.x; }, {}); return t; }",
        Runs::Live,
    ),
    (
        "{ const t = <div @C@ />; createMemo(() => null.x); return t; }",
        Runs::Live,
    ),
    (
        "{ const t = <div @C@ />; createRenderEffect(() => 0, () => {}); return t; }",
        Runs::Live,
    ),
    // A call F1 does not prove completes: silent (recall losses).
    (
        "{ function* g() { null.x; } const t = <div @C@ />; g(); return t; }",
        Runs::Lost,
    ),
    (
        "{ const t = <div @C@ />; onCleanup(() => {}); return t; }",
        Runs::Lost,
    ),
    // The design's live twins: an insert calls a function, walks an array, reads `nodeType`.
    ("<div @C@>{() => null.x}</div>", Runs::Dead),
    ("<div @C@>{fnVar}</div>", Runs::Dead),
    ("<div @C@>{[() => null.x]}</div>", Runs::Dead),
    ("<div @C@>{odd}</div>", Runs::Dead),
    // The apply half converts the value after the class's compute: computed once.
    (
        "<div @C@ title={{ toString() { throw 0; } }} />",
        Runs::Dead,
    ),
    ("<div @C@ onClick={boom()} />", Runs::Dead),
    ("<div @C@ ref={(e) => null.x} />", Runs::Dead),
    ("<div @C@ {...sp} />", Runs::Lost),
    ("<div @C@><span {...sp} /></div>", Runs::Lost),
    ("<div @C@ data-x={/*@static*/ boom()} />", Runs::Dead),
    ("<textarea>{<div @C@ />}</textarea>", Runs::Lost),
    ("<p><div @C@ /></p>", Runs::Dead),
    // A primitive value whose own steps throw: the steps, not the value's kind, decide.
    ("<div title={!fail()} @C@ />", Runs::Dead),
    ("<div @C@>{fail() === 1}</div>", Runs::Dead),
    (r#"<div @C@ id={fail() ? "a" : "b"} />"#, Runs::Dead),
    ("<div @C@><b title={typeof null.x} /></div>", Runs::Dead),
    // An `<input>`'s `value` is a property write, which throws on a file input.
    (r#"<input @C@ type="file" value={kind()} />"#, Runs::Dead),
    ("<input @C@ value={kind()} />", Runs::Live),
    // Fact M6, P4: an element in an insert container is created where the insert runs; the
    // outer template's later parts and its effect still decide whether its owner lives on
    // (P2 follows no site in an insert container: silent, a recall loss).
    (
        "<section>{!isServer ? <div @C@ /> : null}</section>",
        Runs::Lost,
    ),
    (
        "<section title={kind()}>{!isServer ? <div @C@ /> : null}</section>",
        Runs::Lost,
    ),
    (
        "<section title={null.x}>{!isServer ? <div @C@ /> : null}</section>",
        Runs::Dead,
    ),
    (
        "<section>{!isServer ? <div @C@ /> : null}{null.x}</section>",
        Runs::Dead,
    ),
    (
        "<section>{null.x}{!isServer ? <div @C@ /> : null}</section>",
        Runs::Dead,
    ),
    (
        "<section onClick={boom()}>{!isServer ? <div @C@ /> : null}</section>",
        Runs::Dead,
    ),
    // Positive controls: literals, a literal-only signal's read, a nested native element.
    (r#"<div title="t" lang={"en"} @C@ />"#, Runs::Live),
    (
        "<div @C@><span><b>{undefined}</b></span>{<i />}</div>",
        Runs::Live,
    ),
];

/// Runs the harness's Node script `script` on `input` (its stdin): its stdout.
fn node(script: &str, input: &str) -> Vec<u8> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join(script))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// A #277 probe's module, its class `class`: the signals, the writer, the helpers and `El`.
fn template_module(jsx: &str, class: &str) -> String {
    format!(
        "// @ts-nocheck\nimport {{ createSignal, flush, onCleanup, Errored, createEffect, createMemo, createRenderEffect, createStore, createProjection }} from \"solid-js\";\nimport {{ render, isServer }} from \"@solidjs/web\";\nconst [active, setActive] = createSignal(false);\nconst [kind, setKind] = createSignal(\"a\");\nexport const flip = () => {{ setActive(!active()); setKind(\"b\"); }};\nfunction fail() {{ throw new Error(\"x\"); }}\nfunction boom() {{ throw new Error(\"boom\"); }}\nconst fnVar = () => null.x;\nconst odd = {{ get nodeType() {{ throw new Error(\"n\"); }} }};\nconst sp = {{}};\nfunction Boom() {{ throw new Error(\"boom\"); }}\nfunction Pass() {{ return <i />; }}\nfunction Reads(props) {{ return props.a; }}\nfunction Reader(props) {{ props.a; return <i />; }}\nfunction Picks({{ a }}) {{ return <i />; }}\nfunction Fn() {{ return () => null.x; }}\nexport const El = (props) => {};\n",
        jsx.replace("@C@", &format!("class={{{class}}}"))
    )
}

/// Issue #277, fact M6 (P1): a throw elsewhere in the element's template (an attribute before
/// or after the class, an eager handler or `ref`, an insert, a later sibling, a component
/// created there, a nested element's attribute, a value the renderer calls, walks or converts,
/// a `<template>`) stops the class effect: Solid 2.0.4's client compilers bind a template's
/// eager parts and run its inserts first, then one effect computing every attribute of every
/// element of the template. Each probe's `El` is rendered (`t="t"`, a text child) in the
/// client and the hydratable builds (run fresh), production and development, compiled by this
/// compiler and by `@solidjs/babel-plugin` (`runner/babel.cjs`); the class marks each
/// computation, then `flip` writes `active` three times, each write flushed. A reported probe
/// computes its class four times in every build; a dead one at most once.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_throw_elsewhere_in_the_template_stops_the_class_effect() {
    const CHECKED: &str = r#"`btn ${active() ? "on" : ""}`"#;
    const MARKED: &str = r#"`btn ${(m("class"), active()) ? "on" : ""}`"#;
    const DRIVER: &str = "if (!isServer) {\n  try { render(() => <El t=\"t\">c</El>, document.body); } catch { m(\"threw\"); }\n  for (let i = 0; i < 3; i++) { try { flush(); flip(); flush(); } catch { m(\"threw\"); } }\n}\n";
    let environments = [("production", "ours"), ("development", "ours+dev=true")];
    // The official compiler (`@solidjs/babel-plugin`), each probe in each build and mode.
    let sources: Vec<String> = TEMPLATE_PROBES
        .iter()
        .map(|(jsx, _)| format!("{}{DRIVER}", template_module(jsx, MARKED)))
        .collect();
    let mut requests = Vec::new();
    for source in &sources {
        for dev in [false, true] {
            for hydratable in [false, true] {
                requests.push(serde_json::json!({
                    "source": source, "hydratable": hydratable, "dev": dev,
                }));
            }
        }
    }
    let babel: Vec<String> = serde_json::from_slice(&node(
        "babel.cjs",
        &serde_json::to_string(&requests).unwrap(),
    ))
    .unwrap();
    let mut input = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        for (at, (env, side)) in environments.into_iter().enumerate() {
            let backend = Backend::parse(side).unwrap();
            let key = format!("template/{index}");
            let compile = |mode: Mode| match backend.compile(&key, "probe.tsx", source, mode) {
                Ok(code) => code,
                Err(error) => format!("throw new Error({:?});", format!("compile: {error}")),
            };
            input.push(serde_json::json!({
                "key": key,
                "env": env,
                "client": compile(Mode::Dom),
                "hydrate": compile(Mode::DomHydratable),
                "server": "",
            }));
            let official = &babel[index * 4 + at * 2..];
            input.push(serde_json::json!({
                "key": format!("{key}/babel"),
                "env": env,
                "client": official[0],
                "hydrate": official[1],
                "server": "",
            }));
        }
    }
    let stdout = node("modes.cjs", &serde_json::to_string(&input).unwrap());
    let results: Vec<serde_json::Value> = serde_json::from_slice(&stdout).unwrap();
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut seen = [0usize; 3];
    for (index, (jsx, runs)) in TEMPLATE_PROBES.iter().enumerate() {
        let lint = reported(&template_module(jsx, CHECKED), &host(None, true));
        if lint != (*runs == Runs::Live) {
            failures.push(format!("{jsx}: reported {lint}, expected {runs:?}"));
        }
        let mut counts = Vec::new();
        for result in &results[index * 4..index * 4 + 4] {
            let compiler = if result["key"].as_str().unwrap().ends_with("/babel") {
                "babel"
            } else {
                "ours"
            };
            let env = format!("{} {compiler}", result["env"].as_str().unwrap());
            for build in ["client", "hydrate"] {
                let marks = result[build].as_array().unwrap();
                let count = marks.iter().filter(|mark| *mark == "class").count();
                counts.push(format!("{env} {build} {count}"));
                let expected = match runs {
                    Runs::Live | Runs::Lost => count == 4,
                    Runs::Dead => count <= 1,
                };
                if !expected {
                    failures.push(format!(
                        "{jsx} ({runs:?}) {env} {build}: {count} class computations, {:?}",
                        result["errors"]
                    ));
                }
                // A live probe throws nothing.
                if *runs == Runs::Live
                    && (marks.iter().any(|mark| mark == "threw")
                        || !result["errors"].as_array().unwrap().is_empty())
                {
                    failures.push(format!("{jsx} {env} {build}: {:?}", result["errors"]));
                }
            }
        }
        seen[*runs as usize] += 1;
        table.push(format!(
            "{jsx} | {runs:?} | reported {lint} | {}",
            counts.join(", ")
        ));
    }
    println!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(seen, [35, 47, 25], "{seen:?}");
}
