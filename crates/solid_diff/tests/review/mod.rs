//! The inputs the second and third reviews of the render facts (PR #37) ran against the
//! emitters and the runtime, with near variants: shared by `solid_diff`'s output agreement test
//! and `solid_equiv`'s runtime agreement test.

/// The helpers every case's module declares: `get` returns its argument, `mark` too and logs
/// `mark <argument>` (the harness's `log`), `setup` returns a ref that does nothing, `live` is
/// a signal, `Pass` renders its children and `Ignore` nothing.
pub const PRELUDE: &str = r#"import { Show, createSignal } from "solid-js";
import { log } from "solid-equiv";
const get = (x) => x;
const mark = (x) => (log("mark " + x), x);
const setup = (x) => (el) => x;
const click = () => {};
const [live] = createSignal("<i>initial</i>");
const Pass = (props) => props.children;
const Ignore = () => null;
"#;

/// Each case: its name and the JSX `App` returns.
pub const CASES: &[(&str, &str)] = &[
    (
        "spread-before",
        r#"<div {...{title:"S",id:"S"}} title="E" />"#,
    ),
    ("spread-after", r#"<div title="E" {...{title:"S"}} />"#),
    (
        "spread-eager-duplicate",
        r#"<div {...{}} title={mark("first")} title={mark("last")} />"#,
    ),
    (
        "spread-dynamic-duplicate",
        r#"<div {...{}} title={get("first")} title={get("last")} />"#,
    ),
    (
        "spread-inner-duplicate",
        r#"<div {...{}} title={mark("first")} title={mark("last")} {...{}} />"#,
    ),
    (
        "spread-tail-boolean",
        r#"<div {...{hidden:true}} hidden={false} />"#,
    ),
    (
        "spread-select-value",
        r#"<select {...{}} value={get("b")}><option value="b">b</option></select>"#,
    ),
    (
        "spread-case",
        r#"<div {...{}} title="first" TITLE="last" />"#,
    ),
    ("case-static", r#"<div title="first" TITLE="last" />"#),
    (
        "case-effect",
        r#"<div title={get("effect")} TITLE="static" />"#,
    ),
    ("href-property", r#"<a href="/attr" prop:href="/prop" />"#),
    (
        "href-property-reversed",
        r#"<a prop:href="/prop" href="/attr" />"#,
    ),
    (
        "class-prop-alias",
        r#"<div class="base" prop:className={get("prop")} />"#,
    ),
    (
        "style-prop-alias",
        r#"<div style={{color:"red"}} prop:style={get("color:blue")} />"#,
    ),
    (
        "custom-element",
        r#"<x-widget fooBar="camel" FOOBAR="caps" prop:fooBar={get(3)} />"#,
    ),
    (
        "svg-case",
        r##"<svg viewBox="0 0 5 5" VIEWBOX="wrong"><use href="#id" /></svg>"##,
    ),
    (
        "content-order",
        r#"<div textContent={get("text")} innerHTML="<i>raw</i>" />"#,
    ),
    (
        "content-order-reverse",
        r#"<div innerHTML={get("<i>raw</i>")} textContent="text" />"#,
    ),
    (
        "inner-html-child",
        r#"<div innerHTML="<i>raw</i>"><b>jsx</b></div>"#,
    ),
    (
        "inner-html-insert",
        r#"<div innerHTML="<i>raw</i>">{get("jsx")}</div>"#,
    ),
    (
        "inner-html-reactive",
        r#"<div innerHTML={live()}><b>jsx</b></div>"#,
    ),
    (
        "prop-content",
        r#"<div prop:textContent="prop"><b>jsx</b></div>"#,
    ),
    ("inner-html-alone", r#"<div innerHTML="<i>raw</i>" />"#),
    (
        "default-checked",
        r#"<input type="checkbox" checked={get(false)} defaultChecked={true} />"#,
    ),
    (
        "textarea-default-value",
        r#"<textarea defaultValue="initial" value={get("current")} />"#,
    ),
    (
        "svg-xmlns",
        r#"<svg><g xmlns="http://www.w3.org/2000/svg"><path /></g></svg>"#,
    ),
    (
        "xml-root",
        r#"<circle xmlns="http://www.w3.org/2000/svg" cx="1" />"#,
    ),
    (
        "serveronly-static-attr",
        r#"<section $ServerOnly title="server"><b title="child">server</b></section>"#,
    ),
    (
        "serveronly-nested",
        r#"<div><section $ServerOnly><b>server</b></section><i>both</i></div>"#,
    ),
    (
        "option-jsx-unbound",
        r#"<select><option value={<b>v</b>}>label</option></select>"#,
    ),
    (
        "option-jsx-bound",
        r#"<select value="v"><option value={<b>v</b>}>label</option></select>"#,
    ),
    (
        "option-jsx-alone",
        r#"<option value={<b>v</b>}>label</option>"#,
    ),
    (
        "option-jsx-spread-select",
        r#"<select {...{}}><option value={<b>v</b>}>label</option></select>"#,
    ),
    (
        "ssr-dropped-option",
        r#"<div onClick={() => <option value={<b>v</b>} />} />"#,
    ),
    (
        "ssr-dropped-removed",
        r#"<div prop:title={<span attr:id="old" />} />"#,
    ),
    (
        "children-spread-void",
        r#"<input {...{}} children={<b>attr</b>} />"#,
    ),
    ("spread-key", r#"<div {...{}} $key={get("k")} />"#),
    (
        "component-unused",
        r#"<Ignore payload={<b>discarded</b>}><i>also discarded</i></Ignore>"#,
    ),
    ("component-forwarded", r#"<Pass><i>kept</i></Pass>"#),
    (
        "show-lowered",
        r#"<Show when={get(false)} fallback={<i>fallback</i>}><b>then</b></Show>"#,
    ),
    ("ssr-ref-function", r#"<div ref={() => <b>never</b>} />"#),
    (
        "ssr-ref-setup-with-jsx",
        r#"<div ref={mark(<b>setup</b>)} />"#,
    ),
    // Round 3.
    ("head-root", r#"<head><title>T</title></head>"#),
    ("body-root", r#"<body class="x"><b>y</b></body>"#),
    (
        "html-root",
        r#"<html lang="en"><head><title>T</title></head><body class="page"><b>body</b></body></html>"#,
    ),
    (
        "children-beside-inner-html",
        r#"<div innerHTML={get("<i>h</i>")} children="c" />"#,
    ),
    (
        "children-jsx-beside-live-inner-html",
        r#"<div innerHTML={live()} children={<b>c</b>} />"#,
    ),
    (
        "children-beside-prop-inner-html",
        r#"<div prop:innerHTML={get("<i>h</i>")} children="c" />"#,
    ),
    (
        "children-beside-inner-text",
        r#"<div innerText={get("t")} children="c" />"#,
    ),
    ("children-alone", r#"<div title="t" children="c" />"#),
    (
        "spread-source-href-overridden",
        r#"<a {...{href: "javascript:void 0"}} href="/safe">x</a>"#,
    ),
    (
        "spread-source-class-overridden",
        r#"<div {...{class: "a"}} class="b" />"#,
    ),
    (
        "spread-source-title-undefined",
        r#"<div {...{title: "s"}} title={undefined} />"#,
    ),
    ("spread-source-last", r#"<div id="e" {...{title: "s"}} />"#),
    ("noscript-root", r#"<noscript><b>n</b></noscript>"#),
    (
        "noscript-nested",
        r#"<div><noscript><b>n</b></noscript><i>i</i></div>"#,
    ),
    (
        "noscript-attr",
        r#"<div><noscript title="t">text</noscript>{get("x")}</div>"#,
    ),
    (
        "math-xmlns-root",
        r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mi>x</mi></math>"#,
    ),
    (
        "circle-xmlns-dynamic",
        r#"<circle xmlns="http://www.w3.org/2000/svg" cx={get(1)} />"#,
    ),
    ("key-plain", r#"<div $key={get("k")} title="t" />"#),
    (
        "plain",
        r#"<div title="t" id={get("i")}><b class="c">text</b>{get("x")}</div>"#,
    ),
];

/// The module of case `jsx`.
pub fn module(jsx: &str) -> String {
    format!("{PRELUDE}export const App = () => ({jsx});\n")
}
