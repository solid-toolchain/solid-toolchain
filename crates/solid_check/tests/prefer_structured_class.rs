mod support;
use solid_kernel::SourceType;
use solid_semantic::host::{Known, OutputMode, RenderConfig};
use support::*;

const RULE: &str = "solid/prefer-structured-class";

/// Signals and a memo the evaluation fact proves (`Reruns::Yes`), as a module.
const PRELUDE: &str = r#"import { createSignal, createMemo, createStore, untrack } from "solid-js";
const [active, setActive] = createSignal(false);
const [read, setRead] = createSignal(true);
const [n, setN] = createSignal(0);
const [kind, setKind] = createSignal("a");
const memo = createMemo(() => read());
const [store, setStore] = createStore({ on: true });
export const flip = () => { setActive(!active()); setRead(!read()); setN(n() + 1); setKind("b"); setStore("on", false); };
"#;

fn module(body: &str) -> String {
    format!("{PRELUDE}{body}\n")
}

fn reported(body: &str) -> bool {
    let source = module(body);
    let diagnostics = check(RULE, &source);
    assert!(diagnostics.len() <= 1, "{source}\n{diagnostics:#?}");
    for diagnostic in &diagnostics {
        assert!(diagnostic.suggestions.is_empty(), "{source}");
        assert!(
            diagnostic
                .message
                .starts_with("Manually building class strings"),
            "{source}"
        );
    }
    !diagnostics.is_empty()
}

fn assert_reported(bodies: &[&str]) {
    let missed: Vec<&&str> = bodies.iter().filter(|body| !reported(body)).collect();
    assert!(missed.is_empty(), "not reported:\n{missed:#?}");
}

fn assert_silent(bodies: &[&str]) {
    let reported: Vec<&&str> = bodies.iter().filter(|body| reported(body)).collect();
    assert!(reported.is_empty(), "reported:\n{reported:#?}");
}

#[test]
fn reported_without_fix() {
    assert_reported(&[
        r#"export const El = () => <div class={`btn ${active() ? "active" : ""}`} />;"#,
        r#"export const El = () => <div class={"btn " + (active() ? "active" : "")} />;"#,
        r#"export const El = () => <div class={"btn " + (active() ? "on" : "off")} />;"#,
        r#"export const El = () => <div class={"btn " + (n() > 1 ? 'many' : '')} />;"#,
        r#"export const El = () => <div class={["base", active() && "on"].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={["base", read() ? "on" : ""].join(" ")} />;"#,
        // The branch carries the boundary.
        r#"export const El = () => <div class={"comment" + (active() ? " collapsed" : "")} />;"#,
        // A memo and a store read re-run it too.
        r#"export const El = () => <div class={"btn " + (memo() ? "on" : "")} />;"#,
        r#"export const El = () => <div class={"btn " + (store.on ? "on" : "")} />;"#,
        // `const` text and separators.
        r#"const BASE = "btn"; const SEP = " "; export const El = () => <div class={[BASE, read() ? "on" : ""].join(SEP)} />;"#,
        r#"const BASE = "btn "; export const El = () => <div class={BASE + (read() ? "on" : "")} />;"#,
        // ASCII white space separates: tab, line feed, form feed.
        r#"export const El = () => <div class={"a\t" + (read() ? "b" : "")} />;"#,
        r#"export const El = () => <div class={"a\u000C" + (read() ? "b" : "")} />;"#,
        r#"export const El = () => <div class={["a", read() ? "b" : ""].join("\n")} />;"#,
        // A number that is no array index, added before the string.
        r#"export const El = () => <div class={1.5 + 2 + " btn " + (read() ? "on" : "off")} />;"#,
        // Several classes in a branch, and several fixed ones.
        r#"export const El = () => <div class={`a b ${read() ? "c d" : "e"}`} />;"#,
        r#"export const El = () => <div class={["a", "b", read() ? "c" : "d"].join(" ")} />;"#,
        // The same class from both branches of an earlier part is fixed.
        r#"export const El = () => <div class={`${active() ? "a" : "a"} ${read() ? "c" : "d"}`} />;"#,
        // White space after the part that changes is no class.
        r#"export const El = () => <div class={`btn ${read() ? "on" : ""} `} />;"#,
        // SVG.
        r#"export const El = () => <svg class={"btn " + (read() ? "on" : "")} />;"#,
        // A hole and null in a join print nothing.
        r#"export const El = () => <div class={["base", , read() ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", null, read() ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", undefined, read() ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", read() ? "on" : null].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={["base", read() ? "on" : undefined].join(" ")} />;"#,
        // TypeScript wrappers are transparent.
        r#"export const El = () => <div class={["base", (read() ? "on" : "") as string].join(" ")} />;"#,
    ]);
}

#[test]
fn not_reported() {
    assert_silent(&[
        // Structured forms.
        r#"export const El = () => <div class={["btn", { active: active() }]} />;"#,
        r#"export const El = () => <div class={{ btn: true, active: active() }} />;"#,
        // Static strings.
        r#"export const El = () => <div class="btn primary" />;"#,
        r#"export const El = () => <div class={"btn"} />;"#,
        r#"export const El = () => <div class={"btn" + "-primary"} />;"#,
        // One class name built (no structured form avoids it).
        r#"export const El = () => <div class={`btn-${read() ? "a" : "b"}`} />;"#,
        r#"export const El = () => <div class={"btn-" + (read() ? "a" : "b")} />;"#,
        r#"export const El = () => <div class={["a", read() ? "b" : ""].join("-")} />;"#,
        r#"export const El = () => <div class={["a", read() ? "b" : ""].join("")} />;"#,
        r#"export const El = () => <div class={["a", read() ? "b" : ""].join()} />;"#,
        // Not known: the text a part prints.
        r#"export const El = () => <div class={`btn ${kind()}`} />;"#,
        r#"export const El = () => <div class={"btn " + kind() + " large"} />;"#,
        r#"export const El = (props) => <div class={`btn ${props.kind}`} />;"#,
        // Not a literal array.
        r#"const parts = ["a", "b"]; export const El = () => <div class={parts.join(" ")} />;"#,
        // Evaluated once: nothing re-runs.
        r#"const on = true; export const El = () => <div class={"btn " + (on ? "on" : "")} />;"#,
        r#"export const El = () => <div class={/*@static*/ "btn " + (active() ? "on" : "")} />;"#,
        r#"export const El = () => <div class={"btn " + (untrack(read) ? "on" : "")} />;"#,
        // A parameter or a prop: not proven to re-run it.
        r#"export const El = (on: () => boolean) => <div class={"btn " + (on() ? "on" : "")} />;"#,
        r#"export const El = (props) => <div class={"btn " + (props.on ? "on" : "")} />;"#,
        // Other attributes, components, member tags.
        r#"export const El = () => <div title={"a " + (read() ? "c" : "")} />;"#,
        r#"const Button = (props) => <button class={props.class} />; export const El = () => <Button class={"btn " + (active() ? "on" : "")} />;"#,
        // Server-only code.
        r#"async function f() { 'use server'; return <div class={"btn " + (read() ? "on" : "")} />; }"#,
    ]);
    let source =
        module(r#"export const El = () => <mesh class={"btn " + (read() ? "on" : "")} />;"#);
    assert!(check_with(RULE, &source, true).is_empty());
}

#[test]
fn eslint_plugin_solid_cases() {
    // eslint-plugin-solid 0.20.1's suite (MIT). Its fix (`["btn", active() && "active"]`) is not
    // offered (the module documentation: no fact proves nothing outside the element adds a
    // class).
    assert_silent(&[
        r#"export const El = () => <div class={["btn", { active: active() }]} />;"#,
        r#"export const El = () => <div class={{ btn: true, active: active() }} />;"#,
        r#"export const El = () => <div class="btn primary" />;"#,
        r#"export const El = () => <div class={"btn"} />;"#,
        r#"const kind = "x"; export const El = () => <div class={`btn-${kind}`} />;"#,
        r#"export const El = () => <div class={"btn" + "-primary"} />;"#,
        r#"export const El = () => <div title={"a " + (read() ? "c" : "")} />;"#,
        // Reported by the plugin; `base` and `variant()` print text the facts do not know.
        r#"export const El = (base: string) => <div class={[base, active() && "on"].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={"btn " + kind() + " large"} />;"#,
    ]);
    assert_reported(&[
        r#"export const El = () => <div class={"btn " + (active() ? "active" : "")} />;"#,
        r#"export const El = () => <div class={`btn ${active() ? "active" : ""}`} />;"#,
    ]);
}

// sol-pr33: the six findings and their sibling shapes. Each is held to Solid 2.0.4 in
// `solid_equiv/tests/structured_class.rs` and `evaluation.rs`.

/// The host of a DOM compile, with `hydratable` and the effect wrapper as given.
fn host(hydratable: Option<bool>, effect_wrapper: Option<bool>) -> RenderConfig {
    RenderConfig {
        hydratable: hydratable.into(),
        effect_wrapper: effect_wrapper.into(),
        ..dom_render()
    }
}

fn reported_under(body: &str, render: &RenderConfig) -> bool {
    !check_under(RULE, &module(body), false, SourceType::tsx(), render).is_empty()
}

#[test]
fn names_a_plain_object_inherits_are_never_removed_by_an_array() {
    // sol-pr33 #1: `className` reads `value[key]` before it removes a class it applied, and
    // `({}).toString` is truthy, so the array form keeps such a class for good.
    for name in solid_plan::effective::print::INHERITED {
        for body in [
            format!(
                r#"export const El = () => <div class={{`base ${{read() ? "{name}" : ""}}`}} />;"#
            ),
            format!(
                r#"export const El = () => <div class={{"base " + (read() ? "on {name}" : "off")}} />;"#
            ),
            format!(
                r#"export const El = () => <div class={{["base", read() && "{name}"].filter(Boolean).join(" ")}} />;"#
            ),
            format!(
                r#"export const El = () => <div class={{`{name} ${{read() ? "on" : ""}}`}} />;"#
            ),
        ] {
            assert!(!reported(&body), "{body}");
            assert!(
                !reported_under(&body, &host(Some(false), Some(true))),
                "{body}"
            );
        }
    }
    // A name that only holds one is a class like any other.
    assert_reported(&[
        r#"export const El = () => <div class={`base ${read() ? "toStringy" : ""}`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "tostring" : ""}`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "value-of" : ""}`} />;"#,
    ]);
}

#[test]
fn a_third_outcome_needs_a_host_that_never_hydrates() {
    // sol-pr33 #2: a hydrating client records its own first value over the server's markup, so
    // an array never removes a class only the server's value held. With two outcomes the next
    // different value is the server's; with three it shows.
    let three = [
        r#"export const El = () => <div class={`base ${kind() === "a" ? "x" : kind() === "b" ? "y" : "z"}`} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "later" : active() ? "server" : "client")} />;"#,
        r#"export const El = () => <div class={["base", read() ? "a" : active() ? "b" : ""].join(" ")} />;"#,
        r#"import { isServer } from "@solidjs/web"; export const El = () => <div class={`base ${read() ? "later" : isServer ? "server" : "client"}`} />;"#,
    ];
    for body in three {
        assert!(!reported(body), "{body}");
        assert!(
            !reported_under(body, &host(Some(true), Some(true))),
            "{body}"
        );
        assert!(
            reported_under(body, &host(Some(false), Some(true))),
            "{body}"
        );
    }
    // Two outcomes are reported whatever hydrates; three of which two print the same are two.
    for body in [
        r#"export const El = () => <div class={`base ${read() ? "on" : "off"}`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "on" : active() ? "on" : ""}`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "on" : active() ? " on " : "off"}`} />;"#,
    ] {
        for hydratable in [None, Some(true), Some(false)] {
            assert!(
                reported_under(body, &host(hydratable, Some(true))),
                "{body}"
            );
        }
    }
}

#[test]
fn one_part_changes_and_it_is_the_last_class() {
    // sol-pr33 #3: an array is applied as a difference, so a class added is appended after the
    // ones that stay. Any shape where that is not the string's order is silent.
    for body in [
        // A class that stays inside the part that changes.
        r#"export const El = () => <div class={`base ${read() ? "on shared" : "shared"}`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "shared on" : "shared"}`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "x y" : "y x"}`} />;"#,
        // A fixed class after the part that changes.
        r#"export const El = () => <div class={`${active() ? "on" : "off"} btn`} />;"#,
        r#"export const El = () => <div class={`${read() ? "on" : ""} base`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "on" : ""} end`} />;"#,
        r#"export const El = () => <div class={[read() ? "on" : "", "base"].join(" ")} />;"#,
        // Two parts that change.
        r#"export const El = () => <div class={`${read() ? "a" : "b"} ${active() ? "c" : "d"}`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "a" : ""} ${active() ? "c" : ""}`} />;"#,
        r#"export const El = () => <div class={["base", read() && "a", active() && "b"].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={`a${read() ? " b " : " c "}${active() ? "x" : "y"}`} />;"#,
        // An array index is printed first by an array, wherever it is written.
        r#"export const El = () => <div class={`base ${read() ? "1" : "0"}`} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? 10 : 2)} />;"#,
        r#"export const El = () => <div class={["btn", read() ? 0 : 1].join(" ")} />;"#,
        r#"export const El = () => <div class={1 + (read() ? 2 : 3) + " btn"} />;"#,
        r#"export const El = () => <div class={`base 7 ${read() ? "on" : ""}`} />;"#,
        r#"export const El = () => <div class={`4294967294 ${read() ? "on" : ""}`} />;"#,
    ] {
        assert!(!reported(body), "{body}");
        assert!(
            !reported_under(body, &host(Some(false), Some(true))),
            "{body}"
        );
    }
    // A number that is no index is a class where it is written.
    assert_reported(&[
        r#"export const El = () => <div class={`base 1.5 ${read() ? "on" : ""}`} />;"#,
        r#"export const El = () => <div class={`base 01 ${read() ? "on" : ""}`} />;"#,
        r#"export const El = () => <div class={`4294967295 ${read() ? "on" : ""}`} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "-1" : "1e3"}`} />;"#,
    ]);
}

#[test]
fn the_write_is_bound_in_an_effect() {
    // sol-pr33 #4: `effectWrapper: false` writes every value once; the host says whether it is
    // on (a compile's option, a project's `render.effectWrapper`), and a host that does not
    // know is silent. So is a compile for the server, where nothing runs again.
    let body = r#"export const El = () => <div class={`base ${active() ? "on" : ""}`} />;"#;
    assert!(reported_under(body, &host(None, Some(true))));
    assert!(!reported_under(body, &host(None, Some(false))));
    assert!(!reported_under(body, &host(None, None)));
    assert!(!reported_under(body, &host(Some(false), Some(false))));
    assert!(!reported_under(body, &RenderConfig::UNKNOWN));
    let server = RenderConfig {
        generate: Known::Known(OutputMode::Ssr),
        ..host(Some(false), Some(true))
    };
    assert!(!reported_under(body, &server));
    // An unknown output mode may be a universal renderer's: fact M6 (the template's parts, #277)
    // holds of the DOM's output only, which the host attests.
    let unknown_mode = RenderConfig {
        generate: Known::Unknown,
        ..host(None, Some(true))
    };
    assert!(!reported_under(body, &unknown_mode));
    for generate in [
        OutputMode::Universal,
        OutputMode::Dynamic(vec!["div".into()]),
    ] {
        let other = RenderConfig {
            generate: Known::Known(generate),
            ..host(None, Some(true))
        };
        assert!(!reported_under(body, &other));
    }
}

#[test]
fn an_unattested_marker_or_built_in_checks_no_module_it_may_change() {
    // W4 (#202): `/*@once*/` is the build's marker under `staticMarker: "@once"`, which writes
    // the class once; a host that does not attest the marker (a project with no configuration
    // and no Vite config read) does not check a module with a comment in its JSX. Likewise an
    // unbound tag under unattested built-ins.
    let unattested = |marker: bool, built_ins: bool| RenderConfig {
        static_marker: if marker {
            dom_render().static_marker
        } else {
            Known::Unknown
        },
        built_ins: if built_ins {
            dom_render().built_ins
        } else {
            Known::Unknown
        },
        ..host(None, Some(true))
    };
    let plain = r#"export const El = () => <div class={`base ${active() ? "on" : ""}`} />;"#;
    let marked =
        r#"export const El = () => <div class={/*@once*/ `base ${active() ? "on" : ""}`} />;"#;
    let before =
        r#"export const El = () => /*@once*/ (<div class={`base ${active() ? "on" : ""}`} />);"#;
    let outside = r#"// @once
export const El = () => <div class={`base ${active() ? "on" : ""}`} />;"#;
    // Comments no marker reading takes: an empty container's, one inside a handler's body.
    let note = r#"export const El = () => <div class={`base ${active() ? "on" : ""}`}>{/* @once */}</div>;"#;
    let handler = r#"export const El = () => <div class={`base ${active() ? "on" : ""}`} onClick={() => { /* @once */ setActive(true); }} />;"#;
    let unbound = r#"export const El = () => <div class={`base ${active() ? "on" : ""}`} />;
export const Other = () => <Show when={read()}><i /></Show>;"#;
    // A comment before a property's value: the marker read only in an object written as an
    // attribute's whole value (#323), not in one a handler builds.
    let part = r#"export const El = () => <div class={`base ${active() ? "on" : ""}`}><p class={{ on: /* @once */ active() }} /></div>;"#;
    let object = r#"export const El = () => <div class={`base ${active() ? "on" : ""}`} onClick={() => setActive({ on: /* @once */ true })} />;"#;
    // Attested: `@once` is not the marker (the analysis's `@static` is), so it re-runs.
    for body in [plain, marked, before, outside, note, handler, unbound] {
        assert!(reported_under(body, &unattested(true, true)), "{body}");
    }
    // The marker unknown: a comment where the analysis reads a marker silences the module;
    // one elsewhere does not.
    for (body, reported) in [
        (plain, true),
        (marked, false),
        (before, false),
        (outside, true),
        (note, true),
        (handler, true),
        (part, false),
        (object, true),
        (unbound, true),
    ] {
        assert_eq!(
            reported_under(body, &unattested(false, true)),
            reported,
            "{body}"
        );
    }
    // The built-ins unknown: an unbound component tag silences the module.
    for (body, reported) in [
        (plain, true),
        (marked, true),
        (outside, true),
        (unbound, false),
    ] {
        assert_eq!(
            reported_under(body, &unattested(true, false)),
            reported,
            "{body}"
        );
    }
    let bound = format!("import {{ Show }} from \"solid-js\";\n{unbound}");
    assert!(reported_under(&bound, &unattested(true, false)));
}

#[test]
fn a_source_nothing_changes_proves_no_re_run() {
    // sol-pr33 #5: the read subscribes, and nothing ever notifies (`Undecided::Unchanging`).
    assert_silent(&[
        r#"const fixed = createMemo(() => untrack(read)); export const El = () => <div class={`base ${fixed() ? "on" : ""}`} />;"#,
        r#"const fixed = createMemo(() => untrack(() => read())); export const El = () => <div class={`base ${fixed() ? "on" : ""}`} />;"#,
        r#"const always = createMemo(() => true); export const El = () => <div class={`base ${always() ? "on" : ""}`} />;"#,
        r#"const initial = read(); const first = createMemo(() => initial); export const El = () => <div class={`base ${first() ? "on" : ""}`} />;"#,
        r#"const outer = createMemo(() => untrack(read)); const inner = createMemo(() => outer()); export const El = () => <div class={`base ${inner() ? "on" : ""}`} />;"#,
        r#"const maybe = createMemo(() => false && read()); export const El = () => <div class={`base ${maybe() ? "on" : ""}`} />;"#,
        r#"const lazy = createMemo(() => () => read()); export const El = () => <div class={`base ${lazy() ? "on" : ""}`} />;"#,
        r#"const compute = () => read(); const named = createMemo(compute); export const El = () => <div class={`base ${named() ? "on" : ""}`} />;"#,
        r#"const later = createMemo(async () => { await 0; return read(); }); export const El = () => <div class={`base ${later() ? "on" : ""}`} />;"#,
        // A signal or a store nothing writes.
        r#"const [idle] = createSignal(true); export const El = () => <div class={`base ${idle() ? "on" : ""}`} />;"#,
        r#"const [idle, setIdle] = createSignal(true); export const El = () => <div class={`base ${idle() ? "on" : ""}`} />;"#,
        r#"const [fixed] = createStore({ on: true }); export const El = () => <div class={`base ${fixed.on ? "on" : ""}`} />;"#,
        r#"const [idle] = createSignal(true); const over = createMemo(() => idle()); export const El = () => <div class={`base ${over() ? "on" : ""}`} />;"#,
    ]);
    assert_reported(&[
        // A memo over a memo, a block body, a setter only passed on.
        r#"const outer = createMemo(() => memo()); export const El = () => <div class={`base ${outer() ? "on" : ""}`} />;"#,
        r#"const block = createMemo(() => { const value = read(); return value; }); export const El = () => <div class={`base ${block() ? "on" : ""}`} />;"#,
        r#"const [late, setLate] = createSignal(true); export const hand = setLate; export const El = () => <div class={`base ${late() ? "on" : ""}`} />;"#,
        // A source nothing changes beside one that does.
        r#"const always = createMemo(() => true); export const El = () => <div class={`base ${read() && always() ? "on" : ""}`} />;"#,
    ]);
}

#[test]
fn a_repeat_of_a_class_is_no_second_class() {
    // sol-pr33 #6: the string prints the repeat, the array one token.
    for body in [
        r#"export const El = () => <div class={`base ${read() ? "base" : ""}`} />;"#,
        r#"export const El = () => <div class={`base on off ${read() ? "on" : "off"}`} />;"#,
        r#"export const El = () => <div class={"on " + (read() ? "on" : "")} />;"#,
        r#"export const El = () => <div class={`base ${read() ? "on on" : "off"}`} />;"#,
        r#"export const El = () => <div class={`base base ${read() ? "on" : ""}`} />;"#,
        r#"export const El = () => <div class={["base", "base", read() ? "on" : ""].join(" ")} />;"#,
    ] {
        assert!(!reported(body), "{body}");
        assert!(
            !reported_under(body, &host(Some(false), Some(true))),
            "{body}"
        );
    }
}

// gate-pr33 and opus-pr33.

#[test]
fn needs_a_list() {
    assert_silent(&[
        // Zero or one class token.
        r#"export const El = () => <div class={["", read() ? "" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["panel", (read(), "")].join(" ")} />;"#,
        r#"export const El = () => <div class={["", read() ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={[" ", read() ? "on" : "off"].join(" ")} />;"#,
        r#"export const El = () => <div class={[null, read() ? "on" : "off"].join(" ")} />;"#,
        r#"export const El = () => <div class={["btn", read() ? "on" : ""].slice(0, 1).join(" ")} />;"#,
        r#"export const El = () => <div class={["btn", read() ? "on" : ""].filter(() => false).join(" ")} />;"#,
        r#"const parts = ["panel"]; export const El = () => <div class={parts.join(" ")} />;"#,
        r#"export const El = () => <div class={` ${""} ${read() ? "on" : "off"}`} />;"#,
        r#"export const El = () => <div class={"label " + (read() ? " " : "\t")} />;"#,
        r#"export const El = () => <div class={`${read() ? "a" : "b"}`} />;"#,
        r#"export const El = () => <div class={"" + (read() ? "a" : "b")} />;"#,
        // Two parts that are never both a class (correlated): no part always is one.
        r#"export const El = () => <div class={[read() ? "on" : "", read() ? "" : "off"].join(" ")} />;"#,
        r#"export const El = () => <div class={[read() && "on", !read() && "off"].filter(Boolean).join(" ")} />;"#,
        // The value never changes.
        r#"export const El = () => <div class={`base ${(read(), "on")}`} />;"#,
    ]);
}

#[test]
fn only_html_white_space_separates_classes() {
    // HTML splits class tokens on ASCII white space only; JavaScript's `\s` (which the array
    // form splits keys on) holds more: either kind of difference silences.
    assert_silent(&[
        r#"export const El = () => <div class={"a " + (read() ? "b" : "")} />;"#,
        r#"export const El = () => <div class={(read() ? "b" : "") + " a"} />;"#,
        r#"export const El = () => <div class={`a ${read() ? "b" : ""}`} />;"#,
        r#"export const El = () => <div class={["a", read() ? "b" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["a", read() ? "b" : ""].join("\u000b")} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "a b" : "off")} />;"#,
        r#"export const El = () => <div class={"base " + `a ${read() ? "b" : "c"}`} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "a　b" : "off")} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "a﻿b" : "off")} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "a b" : "off")} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "a\u0085b" : "off")} />;"#,
        // A carriage return the server's parser turns into a line feed.
        r#"export const El = () => <div class={"base " + (read() ? "a\rb" : "off")} />;"#,
    ]);
}

#[test]
fn an_empty_operand_is_no_boundary() {
    assert_silent(&[
        r#"export const El = () => <div class={"btn" + "" + (read() ? "on" : "")} />;"#,
        r#"const cls = "btn"; export const El = () => <div class={cls + "" + (read() ? "a" : "b")} />;"#,
        r#"export const El = () => <div class={"btn-" + `` + (read() ? "a" : "b")} />;"#,
        r#"export const El = () => <div class={(read() ? "on" : "") + "" + "btn"} />;"#,
        r#"export const El = () => <div class={`btn${""}${read() ? "on" : ""}`} />;"#,
        // A part that may print nothing passes what is before it on.
        r#"export const El = () => <div class={`a${read() ? "" : " b"}${active() ? "c" : "d"}`} />;"#,
    ]);
    assert_reported(&[
        r#"export const El = () => <div class={"btn" + "" + (read() ? " on" : "")} />;"#,
        r#"export const El = () => <div class={`a${read() ? " b " : " c "}`} />;"#,
    ]);
}

#[test]
fn tokens_the_array_forms_treat_apart_have_no_structured_form() {
    assert_silent(&[
        r#"export const El = () => <div class={"btn " + (read() ? "undefined" : "")} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? "__proto__" : "")} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? "constructor" : "")} />;"#,
        r#"export const El = () => <div class={`un${read() ? "defined" : "known"} ${read() ? "on" : "off"}`} />;"#,
        r#"export const El = () => <div class={"un" + (read() ? "defined" : "") + " x"} />;"#,
        r#"const U = "undefined"; export const El = () => <div class={"btn " + (read() ? U : "")} />;"#,
        // Converted, `undefined`, `null`, `true`, `false` and `NaN` print text the array skips.
        r#"export const El = () => <div class={"btn " + (read() ? undefined : "x")} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? void 0 : "x")} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? null : "x")} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? false : true)} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? NaN : 1)} />;"#,
        r#"export const El = () => <div class={`base ${read() && "on"}`} />;"#,
        // A join prints `false` and `true`; a filtered join keeps `true` and `0`.
        r#"export const El = () => <div class={[false, "a", read() ? "b" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["a", read() && "b"].join(" ")} />;"#,
        r#"export const El = () => <div class={["a", read() || 0].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={["a", read() ? true : "b"].filter(Boolean).join(" ")} />;"#,
    ]);
    // Filtered, every falsy value is dropped in both forms (the structured form keeps the
    // filter); a number that is no array index is a class in both.
    assert_reported(&[
        r#"export const El = () => <div class={["a", n() && "b"].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? 1.5 : 2.5)} />;"#,
    ]);
}

#[test]
fn the_class_must_be_written_alone() {
    assert_silent(&[
        // A spread before or after.
        r#"export const El = () => <div class={"base " + (read() ? "on" : "")} {...{ class: "override" }} />;"#,
        r#"export const El = (p: object) => <div {...p} class={"base " + (read() ? "on" : "")} />;"#,
        r#"export const El = () => <div {...{}} class={"base " + (read() ? "on" : "")} />;"#,
        // A repeated `class` (TS17001), and a static one merged into it.
        r#"export const El = () => <div class="z" class={"base " + (read() ? "on" : "")} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "on" : "")} class="z" />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "on" : "")} class={"base " + (read() ? "on" : "")} />;"#,
        // Another spelling.
        r#"export const El = () => <div class={"base " + (read() ? "on" : "")} className="z" />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "on" : "")} prop:className="z" />;"#,
        // Refused Solid 1.x forms targeting the classes.
        r#"export const El = () => <div class={"base " + (read() ? "on" : "")} classList={{ z: read() }} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "on" : "")} attr:class="z" />;"#,
        // A custom element's callbacks.
        r#"export const El = () => <my-el class={"base " + (read() ? "on" : "")} />;"#,
    ]);
}

#[test]
fn any_ref_declines() {
    // opus-pr33 #2, sol-facts-pr33 #2, sol2 #2, rev5 B3: a `ref` runs user code with the
    // element, which may write its classes (the array form keeps what it adds, the string form
    // wipes it).
    assert_silent(&[
        r#"export const El = () => <div ref={(el) => { el.classList.add("external"); }} class={"base " + (read() ? "on" : "")} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? "on" : "")} ref={(el) => { el.focus(); }} />;"#,
        r#"export const El = () => <div ref={(...args: [HTMLDivElement]) => { args[0].classList.add("x"); }} class={"base " + (read() ? "on" : "")} />;"#,
        r#"export const El = () => <div ref={[...[(el: HTMLDivElement) => { el.classList.add("x"); }]]} class={"base " + (read() ? "on" : "")} />;"#,
        r#"const setup = (el: HTMLElement) => { el.classList.add("x"); }; export const El = () => <div ref={setup} class={"base " + (read() ? "on" : "")} />;"#,
        r#"function setup(el: HTMLElement) { el.classList.add("x"); } export const El = () => <div ref={setup} class={"base " + (read() ? "on" : "")} />;"#,
        r#"let el: HTMLDivElement; export const El = () => <div ref={el} class={"base " + (read() ? "on" : "")} />;"#,
        r#"const setup = (el: HTMLElement) => {}; export const El = (i: number) => <div ref={i ? setup : undefined} class={"base " + (read() ? "on" : "")} />;"#,
    ]);
}

#[test]
fn values_evaluated_once_are_not_reported() {
    // rev-facts-pr33 B1 (EditButton), sol-facts-pr33 #3, rev5 B1/B2, rev6 B1/B2: the
    // evaluation fact (`Reruns::Yes` only).
    assert_silent(&[
        r#"export const El = (props: object) => { const isDraft = !("noteId" in props); return <a class={["edit-button", isDraft ? "edit-button--solid" : "edit-button--outline"].join(" ")} />; };"#,
        r#"export const El = (props: object) => { const isDraft = !("noteId" in props); return <a class={["edit-button", isDraft && "solid"].filter(Boolean).join(" ")} />; };"#,
        r#"export const El = () => <div class={["base", untrack(read) ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", untrack(() => read()) ? "on" : ""].join(" ")} />;"#,
        r#"import { untrack as u } from "solid-js"; export const El = () => <div class={["base", u(read) ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", (() => read())() ? "on" : ""].join(" ")} />;"#,
        r#"const pure = () => true; export const El = () => <div class={"btn " + (pure() ? "on" : "")} />;"#,
        // The Card story: a `.map` index and a stylesheet import.
        r#"import style from "./card.module.css"; export const El = () => <>{[0, 1].map((row, i) => <div class={[style.a, i > 0 ? style.b : ""].join(" ")} />)}</>;"#,
        r#"import style from "./card.module.css"; export const El = () => <>{[0, 1].map((row, i) => <div class={`${style.a} ${i > 0 ? style.b : ""}`} />)}</>;"#,
        r#"export const El = () => <>{[0, 1].map((row, i) => <div class={["a", i > 0 ? "b" : ""].join(" ")} />)}</>;"#,
        r#"export const El = () => <>{[0, 1].map((row, i) => <div class={["a", i > 0 && "b"].filter(Boolean).join(" ")} />)}</>;"#,
    ]);
}

#[test]
fn members_of_closed_plain_data_are_read_once() {
    // rev5 B2, rev6 B1 (TypeScript wrappers) and B2 (a method, a primitive write, `delete`):
    // the closed-data fact (`Calls::data`) through the evaluation fact.
    let candidate = r#"export const El = () => <div class={"base " + (o.on ? "on" : "")} />;"#;
    for object in [
        "const o = { on: true };",
        "const o = { on: true } as const;",
        "type F = { on: boolean }; const o = { on: true } satisfies F;",
        "const o = Object.freeze({ on: true } as const);",
        "const o = Object.freeze({ on: true });",
        "type F = { on: boolean }; const o: F = { on: true };",
        "const o = { on: true }!;",
        "const o = { on: true, f() { return read(); } };",
        "const o = { on: true }; o.on = false;",
        "const o = { on: true }; export const flipO = () => { o.on = !o.on; };",
        "const o = { on: true }; delete (o as { on?: boolean }).on;",
        "const o = { on: true, inner: { on: false } };",
    ] {
        assert!(!reported(&format!("{object}\n{candidate}")), "{object}");
    }
    // Joins and templates of closed data.
    assert_silent(&[
        r#"const o = { a: "x", on: true } as const; export const El = () => <div class={[o.a, o.on ? "on" : ""].join(" ")} />;"#,
        r#"const o = { on: true } as const; export const El = () => <div class={`base ${o.on ? "on" : ""}`} />;"#,
    ]);
    // A reactive read beside closed data still reports; a store is not closed data.
    assert_reported(&[
        r#"const o = { on: true } as const; export const El = () => <div class={"base " + (read() && o.on ? "on" : "")} />;"#,
        r#"export const El = () => <div class={"base " + (store.on ? "on" : "")} />;"#,
    ]);
}

#[test]
fn known_text_inside_a_part_is_checked() {
    // sol-facts-pr33 #1, sol2 #4/#5, sol3 #1–#3, rev6 T1/T2: the printed text, from the facts.
    assert_silent(&[
        r#"export const El = () => <div class={`base ${read() ? `a ${String(read())}` : "off"}`} />;"#,
        r#"export const El = () => <div class={["base", ...["undefined"], read() ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", ...["a b"], read() ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={[...[], read() ? "on" : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", ...[read() ? "on" : ""]].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", read() ? [] : []].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", [read() ? "x" : "y", "z"]].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", read() ? ["a", "b"] : "off"].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", read() ? void read() : ""].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", read() ? "" : " "].join(" ")} />;"#,
        r#"const empty: string[] = []; export const El = () => <div class={["base", read() ? empty : empty].join(" ")} />;"#,
        r#"const nested = ["a b"]; export const El = () => <div class={["base", read() ? nested : "off"].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", read() ? Array.from([1, 2]) : "off"].join(" ")} />;"#,
        r#"function nested(): string[] { return ["a b", "also"]; } export const El = () => <div class={["base", read() ? nested() : "off"].join(" ")} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? String("a b") : "off")} />;"#,
        r#"export const El = () => <div class={["base", read() ? "a b".trim() : "off"].join(" ")} />;"#,
        r#"const text = "a b"; export const El = () => <div class={"base " + (read() ? String(text) : "off")} />;"#,
        r#"const text = "a b"; export const El = () => <div class={"base " + (read() ? text.trim() : "off")} />;"#,
        r#"export const El = () => <div class={"base " + (read() ? new String("a b") : "off")} />;"#,
        r#"export const El = () => <div class={["base", (read() && "on") && ""].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={["base", ((read(), "") && "on")].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={["base", ((read(), "") ?? "on")].join(" ")} />;"#,
        r#"export const El = () => <div class={["base", (read() ? "" : "") && "on"].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={`base ${read() ? kind() : undefined}`} />;"#,
        r#"export const El = () => <div class={["base", { b: read() }].join(" ")} />;"#,
        // TypeScript reports these (TS2731, TS2365); the text is not known either way.
        r#"export const El = () => <div class={`base ${read() ? "on" : Symbol()}`} />;"#,
        r#"export const El = () => <div class={1n + (read() ? 2n : 3n) + " base"} />;"#,
    ]);
    // Known text that is clean, through `String` and `.trim()`, reports.
    assert_reported(&[
        r#"const text = "ab"; export const El = () => <div class={"base " + (read() ? String(text) : "off")} />;"#,
        r#"export const El = () => <div class={["base", read() ? " on ".trim() : "off"].join(" ")} />;"#,
    ]);
}

#[test]
fn classic_scripts_are_opaque() {
    // No `import` or `export`: the constants answer nothing (it may be a classic script), so
    // no text and no tracked read is known.
    for source in [
        r#"const [read] = createSignal(true); let el = <div class={"base " + (read() ? "on" : "")} />;"#,
        r#"let el = <div class={["base", read() ? void read() : ""].join(" ")} />;"#,
        r#"let el = <div class={["base", (read() && "on") && ""].filter(Boolean).join(" ")} />;"#,
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn spans_point_at_the_value() {
    let source =
        module(r#"export const El = () => <div id="x" class={"btn " + (read() ? "on" : "")} />;"#);
    let diagnostics = check(RULE, &source);
    assert_eq!(
        spans(&source, &diagnostics),
        [r#""btn " + (read() ? "on" : "")"#]
    );
}

// Cost: linear by design (the module documentation), held at n, 2n and 4n by counted work.

fn many(n: usize, item: impl Fn(usize) -> String, separator: &str) -> String {
    (0..n).map(item).collect::<Vec<_>>().join(separator)
}

fn reports(source: &str) -> usize {
    check(RULE, source).len()
}

#[test]
fn many_class_attributes_cost_linear_time() {
    support::scaling::assert_linear(
        "repeated class attributes",
        200,
        |n| {
            module(&format!(
                "export const El = () => <div {} />;",
                many(
                    n,
                    |i| format!(r#"class={{"c{i} " + (read() ? "on" : "")}}"#),
                    " "
                )
            ))
        },
        |source| assert_eq!(reports(source), 0),
    );
}

#[test]
fn long_chains_cost_linear_time() {
    // A `+` chain and a template of `n` conditional tokens, and a chain whose first string is
    // its last operand (the number prefix is one piece).
    // At most 4n = 200 operands: a chain deeper than the facts' depth gate (256 levels) is
    // silent.
    support::scaling::assert_linear(
        "long + chain",
        50,
        |n| {
            module(&format!(
                "export const El = () => <div class={{\"base\" + {}}} />;",
                many(n, |i| format!(r#"(read() ? " c{i}" : "")"#), " + ")
            ))
        },
        // More than one part changes.
        |source| assert_eq!(reports(source), 0),
    );
    // From 60: past the constant region where F4 (asked for `executes`' premises, its own walk:
    // a fold of at most 64 nodes per attribute, then 150 units per operand) costs less per
    // operand while its budget fills; 4n = 240 stays under the depth gate.
    support::scaling::assert_linear(
        "long + chain of fixed classes",
        60,
        |n| {
            module(&format!(
                "export const El = () => <div class={{\"base\" + {} + (read() ? \" on\" : \"\")}} />;",
                many(n, |i| format!(r#"" c{i}""#), " + ")
            ))
        },
        |source| assert_eq!(reports(source), 1),
    );
    support::scaling::assert_linear(
        "long template",
        200,
        |n| {
            module(&format!(
                "export const El = () => <div class={{`base {}`}} />;",
                many(n, |i| format!(r#"${{read() ? "c{i}" : ""}}"#), " ")
            ))
        },
        |source| assert_eq!(reports(source), 0),
    );
    support::scaling::assert_linear(
        "long template of fixed classes",
        200,
        |n| {
            module(&format!(
                "export const El = () => <div class={{`base {} ${{read() ? \"on\" : \"\"}}`}} />;",
                many(n, |i| format!(r#"${{"c{i}"}}"#), " ")
            ))
        },
        |source| assert_eq!(reports(source), 1),
    );
    support::scaling::assert_linear(
        "long number prefix",
        50,
        |n| {
            module(&format!(
                "export const El = () => <div class={{0.25 + {} + \" btn \" + (read() ? \"on\" : \"\")}} />;",
                many(n, |i| format!("{i}"), " + ")
            ))
        },
        |source| assert_eq!(reports(source), 1),
    );
}

#[test]
fn many_conditional_tokens_cost_linear_time() {
    support::scaling::assert_linear(
        "join of conditional tokens",
        200,
        |n| {
            module(&format!(
                "export const El = () => <div class={{[\"base\", {}].join(\" \")}} />;",
                many(n, |i| format!(r#"read() ? "c{i}" : """#), ", ")
            ))
        },
        |source| assert_eq!(reports(source), 0),
    );
    support::scaling::assert_linear(
        "join of fixed tokens and one conditional",
        200,
        |n| {
            module(&format!(
                "export const El = () => <div class={{[\"base\", {}, read() ? \"on\" : \"\"].join(\" \")}} />;",
                many(n, |i| format!(r#""c{i}""#), ", ")
            ))
        },
        |source| assert_eq!(reports(source), 1),
    );
    support::scaling::assert_linear(
        // At most 8n = 200 branches: a chain deeper than the facts' depth gate is silent.
        "one conditional of many branches",
        25,
        |n| {
            module(&format!(
                "export const El = () => <div class={{`base ${{{} \"last\"}}`}} />;",
                many(n, |i| format!(r#"n() === {i} ? "c{i}" :"#), " ")
            ))
        },
        // More than two outcomes where the element may hydrate.
        |source| assert_eq!(reports(source), 0),
    );
    support::scaling::assert_linear(
        "filtered join of conditional tokens",
        200,
        |n| {
            module(&format!(
                "export const El = () => <div class={{[\"base\", {}].filter(Boolean).join(\" \")}} />;",
                many(n, |i| format!(r#"read() && "c{i}""#), ", ")
            ))
        },
        |source| assert_eq!(reports(source), 0),
    );
}

#[test]
fn many_elements_cost_linear_time() {
    support::scaling::assert_linear(
        "sibling candidates",
        200,
        |n| {
            module(&format!(
                "export const El = () => <section>{}</section>;",
                many(
                    n,
                    |i| format!(r#"<p class={{"c{i} " + (read() ? "on" : "")}} />"#),
                    ""
                )
            ))
        },
        // The first only (research F1, #264): each later element's creation follows a
        // sibling's dynamic `class`, which `executes` does not prove completes (a recall loss).
        |source| assert_eq!(reports(source), 1),
    );
    support::scaling::assert_linear(
        "one-element components",
        200,
        |n| {
            module(&many(
                n,
                |i| {
                    format!(
                        r#"export const C{i} = () => <p class={{["c{i}", read() ? "on" : ""].join(" ")}} />;"#
                    )
                },
                "\n",
            ))
        },
        |source| assert_eq!(reports(source), reports_expected(source)),
    );
}

/// The candidates a generated source holds (one per `<p `).
fn reports_expected(source: &str) -> usize {
    source.matches("<p ").count()
}

#[test]
fn many_const_objects_cost_linear_time() {
    support::scaling::assert_linear(
        "const objects",
        200,
        |n| {
            module(&many(
                n,
                |i| {
                    format!(
                        r#"const o{i} = {{ on: true }} as const;
export const C{i} = () => <p class={{"c{i} " + (read() && o{i}.on ? "x" : "")}} />;"#
                    )
                },
                "\n",
            ))
        },
        |source| assert_eq!(reports(source), reports_expected(source)),
    );
    support::scaling::assert_linear(
        "reads of one const object",
        200,
        |n| {
            module(&format!(
                "const o = {{ on: true }} as const;\nexport const El = () => <section>{}</section>;",
                many(
                    n,
                    |i| format!(r#"<p class={{"c{i} " + (o.on ? "on" : "")}} />"#),
                    ""
                )
            ))
        },
        |source| assert_eq!(reports(source), 0),
    );
    // sol3-facts-pr33 #4: one stylesheet declaration with many bindings and a long specifier.
    support::scaling::assert_linear(
        "stylesheet bindings",
        200,
        |n| {
            module(&format!(
                "import {{ {} }} from \"./{}.module.css\";\nexport const El = () => <p class={{`base ${{read() ? v0.row : \"\"}}`}} />;",
                many(n, |i| format!("v{i}"), ", "),
                "a".repeat(n)
            ))
        },
        |source| assert_eq!(reports(source), 0),
    );
}

#[test]
fn a_deep_module_does_not_overflow_a_worker() {
    // rev3-facts-pr33 N2: the facts the rule reads are gated by the depth, measured once per
    // module, before any walk recurses; on a 2 MB thread (a multi-file run's workers).
    // Sizes the parser and the analysis survive on such a thread without the rule (about 3/4
    // of their limit; `solid_scaling`'s crash parity holds every rule to that limit).
    let size = if cfg!(debug_assertions) {
        1_500
    } else {
        12_000
    };
    let chain = format!("export const s = o{};", ".a".repeat(size));
    let plus = format!(
        "export const t = <div class={{\"a \" + (read() ? \"b\" : \"\")}} />{};",
        " + 1".repeat(size)
    );
    let candidate = r#"export const El = () => <div class={"a " + (read() ? "b" : "")} />;"#;
    for body in [format!("const o: any = {{}};\n{chain}\n{candidate}"), plus] {
        let source = module(&body);
        let count = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || check(RULE, &source).len())
            .expect("a thread")
            .join()
            .expect("no overflow");
        assert_eq!(count, 0);
    }
}

#[test]
fn a_long_piece_is_declined_before_it_is_read() {
    // At most 1 KiB of text per piece is read (the work per outcome is bounded).
    let body = |length: usize| {
        format!(
            r#"export const El = () => <div class={{"{} " + (read() ? "on" : "")}} />;"#,
            "a".repeat(length)
        )
    };
    assert!(reported(&body(1_000)));
    assert!(!reported(&body(1_100)));
    // The constants hold a `const` string up to 8 KiB; many class values reading it cost as
    // many bounded reads.
    support::scaling::assert_linear(
        "reads of one long const",
        200,
        |n| {
            module(&format!(
                "const LONG = \"{}\";\nexport const El = () => <section>{}</section>;",
                "a".repeat(8_000),
                many(
                    n,
                    |i| format!(r#"<p class={{LONG + " c{i} " + (read() ? "on" : "")}} />"#),
                    ""
                )
            ))
        },
        |source| assert_eq!(reports(source), 0),
    );
}

/// Issue #264 (the bank audit, S1): the class value under `if (false)`. The rule filters on
/// `executes` (research F1) at the element's tag: silent where the client build is not proven to
/// create the element. Its twin, under `if (true)`, still reports.
#[test]
fn an_element_never_created_is_silent() {
    let module = |test: &str| {
        format!(
            "// @ts-nocheck\nimport {{ createSignal }} from \"solid-js\";\nconst [on, setOn] = createSignal(true);\nexport const App = () => {{\n  let v = \"none\";\n  if ({test}) v = <div class={{`a ${{on() ? \"b\" : \"c\"}}`}} />;\n  return <main>{{v}}<button onClick={{() => setOn(!on())}}>t</button></main>;\n}};\n"
        )
    };
    assert!(check(RULE, &module("false")).is_empty());
    assert_eq!(check(RULE, &module("true")).len(), 1);
    // The rule's own logic reports both: the silence is the filter's.
    assert_eq!(
        solid_check::unfiltered(|| check(RULE, &module("false"))).len(),
        1
    );
}

/// Research F1, section S: each row silent, beside a control the rule reports (the same element
/// where it is created), so the silence is the row's. The runtime's verdicts for the bank's
/// shapes: `solid_equiv`'s `review_bank` audit.
#[test]
fn section_s_rows_are_silent() {
    const CLASS: &str = r#"<div class={`btn ${active() ? "on" : ""}`} />"#;
    let head = "import { Show } from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\nfunction fail() { throw new Error(\"x\"); }\nfunction pass() { return 1; }\n";
    let component = |body: &str| {
        module(&format!(
            "{head}export const El = () => {{ let v; {} return <main>{{v}}</main>; }};",
            body.replace("@EL@", CLASS)
        ))
    };
    for (row, silent, live) in [
        (
            "S1 if (false)",
            "if (false) v = @EL@;",
            "if (true) v = @EL@;",
        ),
        (
            "S1 after a return",
            "return <main />; v = @EL@;",
            "v = @EL@; return <main>{v}</main>;",
        ),
        (
            "S1 a dead else if",
            "if (true) {} else if (active()) v = @EL@;",
            "if (false) {} else v = @EL@;",
        ),
        // The control without the loop: a loop before the element is not proven to end, even
        // `while (false) {}` (a recall loss).
        (
            "S1 after while (true) {}",
            "while (true) {} v = @EL@;",
            "v = @EL@;",
        ),
        (
            "S1 an isServer branch",
            "if (isServer) v = @EL@;",
            "if (!isServer) v = @EL@;",
        ),
        (
            "S2 a throwing helper",
            "fail(); v = @EL@;",
            "pass(); v = @EL@;",
        ),
        (
            "S2 a throwing IIFE",
            "try { (() => { throw 0; })(); v = @EL@; } catch {}",
            "try { (() => 0)(); v = @EL@; } catch {}",
        ),
        (
            "S2 null.x",
            "try { null.x; v = @EL@; } catch {}",
            "try { null; v = @EL@; } catch {}",
        ),
        (
            "S2 a temporal dead zone",
            "try { late; v = @EL@; } catch {} const late = 1;",
            "const late = 1; try { late; v = @EL@; } catch {}",
        ),
        (
            "S3 a function never called",
            "function never() { return @EL@; }",
            "v = @EL@;",
        ),
        (
            "S3 a generator",
            "function* rows() { yield @EL@; } rows();",
            "v = @EL@;",
        ),
        (
            "S3 forEach on []",
            "[].forEach(() => { v = @EL@; });",
            "v = @EL@;",
        ),
        (
            "S3 under <Show when={false}>",
            "v = <Show when={false}>@EL@</Show>;",
            "v = <section>@EL@</section>;",
        ),
        (
            "S3 a wrapper that drops its children",
            "const Wrap = () => <i />; v = <Wrap>@EL@</Wrap>;",
            "v = <section>@EL@</section>;",
        ),
        (
            "S8 a let callback never called",
            "let render = () => @EL@;",
            "v = @EL@;",
        ),
    ] {
        assert!(check(RULE, &component(silent)).is_empty(), "{row}");
        assert_eq!(check(RULE, &component(live)).len(), 1, "{row}: control");
    }
    // S2, an `await` that never settles: an `async` function is no component `executes`
    // follows. S3, a local component never rendered.
    for (row, rest) in [
        (
            "S2 an await that never settles",
            "export const El = async () => { await new Promise(() => {}); return @EL@; };",
        ),
        (
            "S3 a local component never rendered",
            "const Row = () => @EL@;\nexport const El = () => <main />;",
        ),
    ] {
        let source = module(&format!("{head}{}", rest.replace("@EL@", CLASS)));
        assert!(check(RULE, &source).is_empty(), "{row}");
    }
}

/// Facts C7 and F2 (#70 item 3): a call of a derived accessor whose body makes a changing read
/// whenever it runs (`Slots::derived`) re-runs the class where fact F2 proves the plain signal
/// flips after the component's run read it (`CheckCx::flips`). Its own module: F2 declines
/// anything the shared prelude does (a memo's compute reading a signal). Runtime: `solid_equiv`
/// `writes` `consumers_hold_at_runtime` (six builds).
#[test]
fn a_derived_accessors_call_re_runs_the_class() {
    let el = |accessors: &str, class: &str, rest: &str| {
        format!(
            "import {{ createSignal, createMemo, untrack, flush, Show }} from 'solid-js';\nexport function El() {{\nconst [o, setO] = createSignal(false);\nconst [c, setC] = createSignal(0);\n{accessors}\nreturn <div class={{{class}}}>{rest}</div>;\n}}"
        )
    };
    let on = "`btn ${on() ? 'active' : ''}`";
    let read = "{on() ? 'y' : 'n'}";
    let button = format!("<button onClick={{() => setO(true)}}>x</button>{read}");
    let open = "const on = () => o();";
    for source in [
        el(open, on, &button),
        el("const on = () => !o();", on, &button),
        el(
            open,
            on,
            "<button onClick={() => setO(true)}>x</button>{o() ? 'y' : 'n'}",
        ),
        // F2-b: the class's own read counts (the compiler computes it as the element is
        // created, in the run), and `+` and comparisons of primitives are calm.
        el(open, on, "<button onClick={() => setO(true)}>x</button>"),
        el(open, "'btn ' + (on() ? 'active' : '')", &button),
        el(
            open,
            "'btn ' + (on() ? 'active' : '')",
            "<button onClick={() => setO(true)}>x</button>",
        ),
        el(
            "const many = () => c() > 1;",
            "`btn ${many() ? 'many' : ''}`",
            "<button onClick={() => setC(2)}>x</button>{many() ? 'y' : 'n'}",
        ),
        el(
            "const many = () => c() > 1;",
            "`btn ${many() ? 'many' : ''}`",
            "<button onClick={() => setC(2)}>x</button>",
        ),
    ] {
        assert_eq!(reports(&source), 1, "{source}");
    }
    let silent = [
        // F2-b's twins, one token apart: the value held, the same truthiness, the read in a
        // branch of the class (no read when the element is created), an object's `+`.
        el(open, on, "<button onClick={() => setO(false)}>x</button>"),
        el(
            open,
            "'btn ' + (on() ? 'active' : '')",
            "<button onClick={() => setO(false)}>x</button>",
        ),
        el(
            "const many = () => c() > 1;",
            "`btn ${many() ? 'many' : ''}`",
            "<button onClick={() => setC(0)}>x</button>",
        ),
        el(
            open,
            "`btn ${c() ? on() : ''}`",
            "<button onClick={() => setO(true)}>x</button>",
        ),
        el(
            open,
            "'btn ' + (on() ? 'active' : '') + {}",
            "<button onClick={() => setO(true)}>x</button>",
        ),
        // Not a derived accessor read where it is initialized.
        el("const on = () => o(); untrack(on);", on, &button),
        el(
            "const on = () => o(); const m2 = createMemo(on);",
            on,
            &button,
        ),
        el("let on = () => o();", on, &button),
        el("const on = () => { return o(); };", on, &button),
        el(
            "const inner = () => o(); const on = () => inner();",
            on,
            &button,
        ),
        el(open, "`btn ${on(1) ? 'active' : ''}`", &button),
        el(open, "`btn ${on?.() ? 'active' : ''}`", &button),
        el(
            "let x = Math.random() > 0.5; const on = () => (x ? o() : false);",
            on,
            &button,
        ),
        // A memo that re-runs to the same value; JSX in the body.
        el(
            "const m = createMemo(() => { o(); return true; }); const on = () => m();",
            on,
            &button,
        ),
        el("const on = () => (<i />, o());", on, &button),
        // No write provably changes it after the read (C7 round 1).
        el("if (false) setO(true); const on = () => o();", on, read),
        el("setO(true); flush(); const on = () => o();", on, &button),
        el(
            open,
            on,
            &format!("<button onClick={{() => setO(false)}}>x</button>{read}"),
        ),
        el(
            open,
            on,
            &format!("<button onClick={{() => setC(1)}}>x</button>{read}"),
        ),
        // Something may stop the event, or no pointer reaches the listener (C7 rounds 2 and
        // 3, the open findings: the class element's ancestors, a string handler).
        el(
            open,
            on,
            &format!(
                "<p ref={{(el) => el.addEventListener('click', (e) => e.stopPropagation(), true)}} />{button}"
            ),
        ),
        el(open, on, &format!("<Show when={{true}}>x</Show>{button}")),
        el(
            open,
            on,
            &format!("<template><button onClick={{() => setO(true)}}>x</button></template>{read}"),
        ),
        el(
            open,
            on,
            &format!("<p hidden><button onClick={{() => setO(true)}}>x</button></p>{read}"),
        ),
        el(
            open,
            on,
            &format!("<p onclick=\"event.stopPropagation()\">{button}</p>"),
        ),
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function El() {{\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div class={{{on}}} onClick={{() => setO(false)}}>{button}</div>;\n}}"
        ),
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function El() {{\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <p><input class={{{on}}} type=\"hidden\" onClick={{() => setO(true)}} />{read}</p>;\n}}"
        ),
        // A signal of the module (another run's write); a component the module renders.
        format!(
            "import {{ createSignal }} from 'solid-js';\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nexport const El = () => <div class={{{on}}} onClick={{() => setO(true)}}>{read}</div>;"
        ),
        format!(
            "import {{ createSignal }} from 'solid-js';\nfunction El() {{\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div class={{{on}}}>{button}</div>;\n}}\nexport const Page = () => <El />;"
        ),
    ];
    for source in silent {
        assert_eq!(reports(&source), 0, "{source}");
    }
}

/// Fact F2's questions share one visit of the module (`solid_semantic::writes::Module`), and
/// each reads only its component's code: asked once per signal and component (memoized), with
/// no bound on the module's primitive calls. n exported components each with such a class,
/// each reported; one component with n signals, each read by a class (F2 declines a component
/// creating more than 16); one component with n classes reading one signal: asked once.
#[test]
fn derived_classes_cost_linear_time() {
    let components = |n: usize| {
        let mut source = String::from("import { createSignal } from 'solid-js';\n");
        for index in 0..n {
            source.push_str(&format!(
                "export function A{index}() {{\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div class={{`btn ${{on() ? 'active' : ''}}`}}><button onClick={{() => setO(true)}}>x</button>{{on() ? 'y' : 'n'}}</div>;\n}}\n"
            ));
        }
        source
    };
    // Past the 16 primitive calls #288 bounded F2 to.
    assert_eq!(reports(&components(17)), 17);
    assert_eq!(reports(&components(40)), 40);
    support::scaling::assert_linear(
        "prefer-structured-class: derived classes, one per component",
        32,
        components,
        |source| reports(source),
    );
    // F2-b: the class each component's only read, built with `+`.
    let only_classes = |n: usize| {
        let mut source = String::from("import { createSignal } from 'solid-js';\n");
        for index in 0..n {
            source.push_str(&format!(
                "export function A{index}() {{\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div class={{'btn ' + (on() ? 'active' : '')}}><button onClick={{() => setO(true)}}>x</button></div>;\n}}\n"
            ));
        }
        source
    };
    assert_eq!(reports(&only_classes(17)), 17);
    support::scaling::assert_linear(
        "prefer-structured-class: classes the only reads, one per component",
        32,
        only_classes,
        |source| reports(source),
    );
    // One component with n signals, each read by a class (the review of #293's B1): F2
    // answers only for a component creating at most `writes::SIGNALS` (16) signals.
    let signals = |n: usize| {
        let declared: String = (0..n)
            .map(|k| {
                format!("const [s{k}, set{k}] = createSignal(false);\nconst g{k} = () => s{k}();\n")
            })
            .collect();
        let items: String = (0..n)
            .map(|k| {
                format!(
                    "<p class={{`btn ${{g{k}() ? 'a' : ''}}`}} onClick={{() => set{k}(true)}}>x</p>"
                )
            })
            .collect();
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\n{declared}return <div>{items}</div>;\n}}\n"
        )
    };
    support::scaling::assert_linear(
        "prefer-structured-class: one component, n signals read by classes",
        32,
        signals,
        |source| reports(source),
    );
    let classes = |n: usize| {
        let items: String = (0..n)
            .map(|_| "<p class={`btn ${on() ? 'active' : ''}`}>x</p>")
            .collect();
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div>{items}<button onClick={{() => setO(true)}}>x</button>{{on() ? 'y' : 'n'}}</div>;\n}}\n"
        )
    };
    // The first class: F1 proves no element after a sibling's dynamic attribute created.
    assert_eq!(reports(&classes(3)), 1);
    support::scaling::assert_linear(
        "prefer-structured-class: n classes reading one signal",
        32,
        classes,
        |source| reports(source),
    );
}

/// F2-b's shapes as plain sources (the delta gate reads string literals, not `format!`): the
/// class the template's only read, a class built with `+`, a comparison in the accessor; each
/// reported, its twin one token apart (the value written back, a disabled button) silent. Each
/// is a `solid_equiv` `writes` consumer probe, its class recomputed in all six builds.
#[test]
fn f2b_literal_sources() {
    const ONLY_READ: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div class={`btn ${on() ? 'active' : ''}`}><button id=\"t\" onClick={() => setO(true)}>x</button></div>;\n}\n";
    const ONLY_READ_HELD: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div class={`btn ${on() ? 'active' : ''}`}><button id=\"t\" onClick={() => setO(false)}>x</button></div>;\n}\n";
    const PLUS: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div class={'btn ' + (on() ? 'active' : '')}><button id=\"t\" onClick={() => setO(true)}>x</button></div>;\n}\n";
    const PLUS_DISABLED: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [o, setO] = createSignal(false);\nconst on = () => o();\nreturn <div class={'btn ' + (on() ? 'active' : '')}><button id=\"t\" disabled onClick={() => setO(true)}>x</button></div>;\n}\n";
    const COMPARED: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [o, setO] = createSignal(false);\nconst on = () => o() === false;\nreturn <div class={`btn ${on() ? 'off' : 'on'}`}><button id=\"t\" onClick={() => setO(true)}>x</button></div>;\n}\n";
    for source in [ONLY_READ, PLUS, COMPARED] {
        assert_eq!(reports(source), 1, "{source}");
    }
    for source in [ONLY_READ_HELD, PLUS_DISABLED] {
        assert_eq!(reports(source), 0, "{source}");
    }
}

/// Fact M1 (effective change): a class whose every read is of a signal no write of which can
/// change it is computed once, so no "re-runs on every change" is claimed; each twin, one token
/// apart, re-runs and is reported.
#[test]
fn a_signal_no_write_changes_is_no_rerun() {
    let class = r#"export const El = () => <div class={"btn " + (on() ? "on" : "")} />;"#;
    for (writer, expected) in [
        (
            "import { Show } from \"solid-js\";\nexport const W = () => <Show when={false}><i onClick={() => setOn(true)} /></Show>;",
            false,
        ),
        (
            "import { Show } from \"solid-js\";\nexport const W = () => <Show when={true}><i onClick={() => setOn(true)} /></Show>;",
            true,
        ),
        (
            "export const W = () => <i onClick={() => setOn(on())} />;",
            false,
        ),
        (
            "export const W = () => <i onClick={() => setOn(!on())} />;",
            true,
        ),
        (
            "export const W = () => <i onClick={() => setOn((p) => p)} />;",
            false,
        ),
        (
            "export const W = () => <i onClick={() => setOn((p) => !p)} />;",
            true,
        ),
    ] {
        let body = format!("const [on, setOn] = createSignal(false);\n{writer}\n{class}");
        assert_eq!(reported(&body), expected, "{body}");
    }
}

/// Issue #277, fact M6 (P1: `Oracle::template`): Solid 2.0.4's client compiler binds a
/// template's eager parts and runs its inserts, then creates one effect computing every
/// attribute of every element of the template. A throw in any of them stops the class effect
/// (computed never, or once and never again). The rule reports only where every other part of
/// the element's template is proven to complete, with a value the renderer takes without
/// running code. Each row silent, beside a live twin that still reports. The runtime's class
/// computations: `solid_equiv`'s `structured_class`
/// (`a_throw_elsewhere_in_the_template_stops_the_class_effect`), the same rows.
#[test]
fn a_throw_elsewhere_in_the_template_is_silent() {
    const CLASS: &str = r#"class={`btn ${active() ? "on" : ""}`}"#;
    let head = "function fail() { throw new Error(\"x\"); }\nfunction boom() { throw new Error(\"boom\"); }\nfunction Boom() { throw new Error(\"boom\"); }\nfunction Pass() { return <i />; }\nfunction Reads(props) { return props.a; }\nfunction Fn() { return () => null.x; }\nconst fnVar = () => null.x;\nconst odd = { get nodeType() { throw new Error(\"n\"); } };\nconst sp = {};\n";
    let component = |jsx: &str| {
        module(&format!(
            "{head}export const El = (props) => {};",
            jsx.replace("@C@", CLASS)
        ))
    };
    for (row, silent, live) in [
        // The issue's rows: each throws at runtime.
        (
            "an attribute before class throws",
            "<div title={null.x} @C@ />",
            "<div title={kind()} @C@ />",
        ),
        (
            "an attribute before class calls a throwing helper",
            "<div title={fail()} @C@ />",
            r#"<div title={kind() ? "a" : "b"} @C@ />"#,
        ),
        (
            "a child insert throws",
            "<div @C@>{null.x}</div>",
            "<div @C@>{kind()}</div>",
        ),
        (
            "a child function throws when the insert calls it",
            "<div @C@>{() => null.x}</div>",
            r#"<div @C@>{active() ? "y" : "n"}</div>"#,
        ),
        (
            "a file input's value property throws given a string",
            r#"<input type="file" value={kind()} @C@ />"#,
            r#"<input type="text" value={kind()} @C@ />"#,
        ),
        (
            "an input whose type is not static",
            "<input type={kind()} value={kind()} @C@ />",
            "<input value={kind()} @C@ />",
        ),
        (
            "a child binding holding a function",
            "<div @C@>{fnVar}</div>",
            "<div @C@>{undefined}</div>",
        ),
        (
            "a child array of a function",
            "<div @C@>{[() => null.x]}</div>",
            "<div @C@>{<b />}</div>",
        ),
        (
            "a child object whose nodeType throws",
            "<div @C@>{odd}</div>",
            "<div @C@>{null}</div>",
        ),
        (
            "a sibling insert after the element throws",
            "<section><div @C@ />{null.x}</section>",
            "<section><div @C@ />{kind()}</section>",
        ),
        (
            "a sibling component after the element throws",
            "<section><div @C@ /><Boom /></section>",
            "<section><div @C@ /><b /></section>",
        ),
        (
            "an attribute after class throws",
            "<div @C@ id={null.x} />",
            "<div @C@ id={kind()} />",
        ),
        (
            "an attribute after class converts an object whose toString throws",
            "<div @C@ title={{ toString() { throw 0; } }} />",
            r#"<div @C@ title={"a" + (active() ? "x" : "y")} />"#,
        ),
        (
            "a nested element's attribute throws",
            "<div @C@><span title={null.x} /></div>",
            "<div @C@><span title={kind()} /></div>",
        ),
        (
            "a later element's class throws",
            r#"<section><div @C@ /><p class={null.x ? "on" : ""} /></section>"#,
            r#"<section><div @C@ /><p class={active() ? "on" : ""} /></section>"#,
        ),
        (
            "an event handler evaluated at creation throws",
            "<div @C@ onClick={boom()} />",
            "<div @C@ onClick={() => boom()} />",
        ),
        (
            "a static-marked attribute throws",
            "<div @C@ data-x={/*@static*/ boom()} />",
            "<div @C@ data-x={/*@static*/ 1} />",
        ),
        (
            "a primitive value whose steps throw",
            "<div title={!fail()} @C@ />",
            "<div title={!kind()} @C@ />",
        ),
        (
            "a nested attribute whose steps throw",
            "<div @C@><b title={typeof null.x} /></div>",
            "<div @C@><b title={typeof kind()} /></div>",
        ),
        // Not proven, whether or not they throw (recall losses where they do not).
        (
            "a ref",
            "<div @C@ ref={(el) => null.x} />",
            "<div @C@ onClick={() => flip()} />",
        ),
        ("a spread on the root", "<div @C@ {...sp} />", "<div @C@ />"),
        (
            "a spread on a nested element",
            "<div @C@><span {...sp} /></div>",
            "<div @C@><span /></div>",
        ),
        (
            "under <template>",
            "<template><div @C@ /></template>",
            "<section><div @C@ /></section>",
        ),
        (
            "under <noscript>",
            "<noscript><div @C@ /></noscript>",
            "<section><div @C@ /></section>",
        ),
        // (An element in an insert is never proven created: `executes` at its tag.)
        (
            "a template under <textarea>",
            "<textarea>{<div @C@ />}</textarea>",
            "<div @C@ />",
        ),
        (
            "markup the parser restructures",
            "<p><div @C@ /></p>",
            "<p><span @C@ /></p>",
        ),
        (
            "a custom element ancestor",
            "<my-el><div @C@ /></my-el>",
            "<section><div @C@ /></section>",
        ),
        (
            "a template literal of a string signal",
            "<div @C@>{`n ${props.t}`}</div>",
            "<div @C@>{`n ${kind()}`}</div>",
        ),
        (
            "a concatenation of an object",
            r#"<div @C@ title={"a" + props.t} />"#,
            r#"<div @C@ title={"a" + kind()} />"#,
        ),
        (
            "a component given a throwing prop",
            "<section><div @C@ /><Pass a={null.x} /></section>",
            "<section><div @C@ /><i a={kind()} /></section>",
        ),
        // Fact M6, P3a: a props-blind local component returning what the renderer takes.
        (
            "a component child that throws",
            "<section><div @C@ /><Boom /></section>",
            "<section><div @C@ /><Pass /></section>",
        ),
        (
            "a component child reading its props",
            "<section><div @C@ /><Reads a={kind()} /></section>",
            "<section><div @C@ /><Pass a={kind()} /></section>",
        ),
        (
            "a component child returning a function",
            "<section><div @C@ /><Fn /></section>",
            "<section><div @C@ /><Pass>{kind()}</Pass></section>",
        ),
        (
            "a component child given a spread",
            "<section><div @C@ /><Pass {...sp} /></section>",
            "<div @C@><Pass /><b /></div>",
        ),
        (
            "a props member",
            "<div title={props.t} @C@ />",
            "<div title={kind()} @C@ />",
        ),
        (
            "an insert of the children",
            "<div @C@>{props.children}</div>",
            "<div @C@>{kind()}</div>",
        ),
        (
            "a signal whose values may be objects",
            "<div title={obj()} @C@ />",
            "<div title={kind()} @C@ />",
        ),
    ] {
        let silent = component(silent).replace(
            "const sp = {};",
            "const sp = {};\nconst [obj, setObj] = createSignal(\"a\");\nexport const put = () => setObj({});",
        );
        let live = component(live);
        assert!(check(RULE, &silent).is_empty(), "{row}\n{silent}");
        assert_eq!(check(RULE, &live).len(), 1, "{row}: twin\n{live}");
    }
    // A module that may install Solid's read hook vouches for no signal read.
    let hooked = module(&format!(
        "import {{ setReadWatch }} from \"solid-js\";\nexport const install = () => setReadWatch(() => {{ throw 0; }});\nexport const El = () => <div title={{kind()}} {CLASS} />;"
    ));
    assert!(check(RULE, &hooked).is_empty());
    // A universal renderer's elements, or an output the host does not attest: not proven.
    let universal = module(&format!(
        "export const El = () => <div title={{kind()}} {CLASS} />;"
    ));
    assert!(check_with(RULE, &universal, true).is_empty());
    assert_eq!(check(RULE, &universal).len(), 1);
}

/// Issue #277, fact M6's piece P2 (`CheckCx::survives`): a throw after the template, up to
/// the entry, disposes its effect after one computation (`solid_equiv`'s `structured_class`
/// probes). Each row's live twin reports.
#[test]
fn a_throw_after_the_template_is_silent() {
    const CLASS: &str = r#"class={`btn ${active() ? "on" : ""}`}"#;
    let head = "import { createEffect, Errored } from \"solid-js\";\nfunction Boom() { throw new Error(\"boom\"); }\nfunction Pass() { return <i />; }\nfunction Reads(props) { return props.a; }\nconst odd = { get nodeType() { throw new Error(\"n\"); } };\n";
    let component = |body: &str| {
        module(&format!(
            "{head}export const El = (props) => {};",
            body.replace("@C@", CLASS)
        ))
    };
    for (row, silent, live) in [
        (
            "a later sibling in an array",
            "[<div @C@ />, <Boom />]",
            "<div @C@ />",
        ),
        // Fact M6, P3a: a later props-blind component that completes.
        (
            "a later sibling component that reads its props",
            "{ const Kid = () => <div @C@ />; return <section><Kid /><Reads a={1} /></section>; }",
            "{ const Kid = () => <div @C@ />; return <section><Kid /><Pass /></section>; }",
        ),
        (
            "a statement after the template",
            "{ const t = <div @C@ />; null.x; return t; }",
            "{ const t = <div @C@ />; return t; }",
        ),
        (
            "the parent's later component",
            "{ const Kid = () => <div @C@ />; return <section><Kid /><Boom /></section>; }",
            "{ const Kid = () => <div @C@ />; return <section><Kid /></section>; }",
        ),
        (
            "the parent's later insert",
            "{ const Kid = () => <div @C@ />; return <section><Kid />{null.x}</section>; }",
            r#"{ const Kid = () => <div @C@ />; return <section><Kid />{"x"}</section>; }"#,
        ),
        (
            "a finally that throws",
            "{ try { return <div @C@ />; } finally { null.x; } }",
            "{ try { return <div @C@ />; } finally {} }",
        ),
        (
            "rendered twice, the first render's later code throwing",
            "{ const Kid = () => <div @C@ />; const Two = () => { const k = <Kid />; null.x; return k; }; return <section><Two /><Kid /></section>; }",
            "{ const Kid = () => <div @C@ />; const Two = () => { const k = <Kid />; null.x; return k; }; return <section><Kid /></section>; }",
        ),
        (
            "a local Errored around the component",
            "{ const Kid = () => { const t = <div @C@ />; null.x; return t; }; return <Errored fallback={<i />}><Kid /></Errored>; }",
            "{ const Kid = () => <div @C@ />; return <section><Kid /></section>; }",
        ),
        (
            "a returned object whose nodeType throws",
            "{ const t = <div @C@ />; return odd; }",
            "{ const t = <div @C@ />; return null; }",
        ),
        (
            "a returned array",
            "{ const t = <div @C@ />; return [t, () => null.x]; }",
            "{ const t = <div @C@ />; return true ? t : null; }",
        ),
        (
            "an insert of a binding holding a function",
            "{ const t = <div @C@ />; let v = () => null.x; return <section>{t}{v}</section>; }",
            "{ let v = 1; v = <div @C@ />; return <section>{v}</section>; }",
        ),
        (
            "an effect half that throws at the flush",
            "{ createEffect(() => 0, () => { null.x; }); return <div @C@ />; }",
            "{ createEffect(() => 0, () => {}); return <div @C@ />; }",
        ),
        (
            "an effect's compute half that throws",
            "{ const t = <div @C@ />; createEffect(() => null.x, () => {}); return t; }",
            "{ const t = <div @C@ />; createMemo(() => null.x); return t; }",
        ),
        (
            "an async function",
            "{ const Kid = async () => <div @C@ />; return <section><Kid /></section>; }",
            "{ const Kid = () => <div @C@ />; return <section><Kid /></section>; }",
        ),
        (
            "a generator called after",
            "{ function* g() {} const t = <div @C@ />; g(); return t; }",
            "{ function g() {} const t = <div @C@ />; g(); return t; }",
        ),
        (
            "a component reached by a compute function",
            "{ const m = createMemo(() => <div @C@ />); return <section>{m()}</section>; }",
            "<section><div @C@ /></section>",
        ),
    ] {
        assert!(check(RULE, &component(silent)).is_empty(), "{row}");
        assert_eq!(check(RULE, &component(live)).len(), 1, "{row}: live twin");
    }
    // The parent template's attribute, written before the site, is computed after its inserts:
    // every step from the start of the JSX holding the site counts.
    let parent = |title: &str| {
        module(&format!(
            "const Kid = () => <div {CLASS} />;\nexport const El = () => <main><Kid /></main>;\nexport const Two = () => <section title={{{title}}}><Kid /></section>;"
        ))
    };
    assert!(check(RULE, &parent("null.x")).is_empty());
    assert_eq!(check(RULE, &parent(r#""t""#)).len(), 1);
}
