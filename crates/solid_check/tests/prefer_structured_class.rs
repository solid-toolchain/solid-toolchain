mod support;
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
        r#"export const El = () => <div class={`${active() ? "on" : "off"} btn`} />;"#,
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
        // A number prefix added before the string.
        r#"export const El = () => <div class={1 + (read() ? 2 : 3) + " btn"} />;"#,
        // Two parts that change, each always a class.
        r#"export const El = () => <div class={`${read() ? "a" : "b"} ${active() ? "c" : "d"}`} />;"#,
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
        r#"export const El = () => <div class={`a${read() ? " b " : " c "}${active() ? "x" : "y"}`} />;"#,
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
    // A number's text is a class in both forms; `0` too, unfiltered; filtered, every falsy
    // value is dropped in both (the structured form keeps the filter).
    assert_reported(&[
        r#"export const El = () => <div class={["a", n() && "b"].filter(Boolean).join(" ")} />;"#,
        r#"export const El = () => <div class={"btn " + (read() ? 10 : 2)} />;"#,
        r#"export const El = () => <div class={["btn", read() ? 0 : 1].join(" ")} />;"#,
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
        |source| assert_eq!(reports(source), 1),
    );
    support::scaling::assert_linear(
        "long number prefix",
        50,
        |n| {
            module(&format!(
                "export const El = () => <div class={{{} + \" btn \" + (read() ? \"on\" : \"\")}} />;",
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
        |source| assert_eq!(reports(source), 1),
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
        |source| assert_eq!(reports(source), 1),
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
        |source| assert_eq!(reports(source), reports_expected(source)),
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
export const C{i} = () => <p class={{"c{i} " + (o{i}.on ? "on" : "") + (read() ? " x" : "")}} />;"#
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
