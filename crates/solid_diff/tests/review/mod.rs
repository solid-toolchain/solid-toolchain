//! The inputs the second to ninth reviews of the render facts (PR #37) ran against the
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
    // The first and third reviews' remaining inputs (round 4).
    (
        "r1-01",
        r#"<div innerHTML="a" innerHTML={get("b")}><b>children</b></div>"#,
    ),
    (
        "r1-02",
        r#"<Show when={get(false)} fallback="F"><b>then</b></Show>"#,
    ),
    (
        "r1-03",
        r#"<Show when={get(false)} fallback={<i>first</i>} fallback={<i>second</i>}><b>then</b></Show>"#,
    ),
    (
        "r1-04",
        r#"<Show when={get(false)} when={get(true)}><b>then</b></Show>"#,
    ),
    ("r1-05", r#"<div title="E" {...{}} />"#),
    (
        "r1-06",
        r#"<div attr:title="X" bool:hidden={true} on:click={click} />"#,
    ),
    (
        "r1-07",
        r#"<div class="a" className="b" classList={{c:true}} />"#,
    ),
    (
        "r1-08",
        r#"<div {...{}} class="a" className="b" CLASS="c" />"#,
    ),
    (
        "r1-09",
        r#"<div class={["base", {same:true}]} class={{same:get(false), other:get(true)}} />"#,
    ),
    (
        "r1-10",
        r#"<div style="color:red" style={{color:get("blue"),margin:"1px"}} />"#,
    ),
    (
        "r1-11",
        r#"<div style={{background:"red"}} style={{color:get("blue")}} />"#,
    ),
    (
        "r1-12",
        r#"<div style={{backgroundColor:get("red"),"font-size":"12px"}} />"#,
    ),
    ("r1-13", r#"<div style={{color:"red",margin:"1px"}} />"#),
    ("r1-14", r#"<div children={<b>attr</b>}>{}</div>"#),
    ("r1-15", r#"<div children={<b>attr</b>}> </div>"#),
    (
        "r1-16",
        r#"<div children={<b>attr</b>}>
  {/*comment*/}
</div>"#,
    ),
    (
        "r1-17",
        r#"<div children={<b>one</b>} children={<i>two</i>} />"#,
    ),
    (
        "r1-18",
        r#"<div {...{}} children={mark("attr")}>{get("jsx")}</div>"#,
    ),
    (
        "r1-19",
        r#"<div {...{textContent:"spread text"}}><b>jsx</b></div>"#,
    ),
    (
        "r1-20",
        r#"<div innerHTML={get("<i>raw</i>")}><b>jsx</b></div>"#,
    ),
    ("r1-21", r#"<div innerText={get("text")}><b>jsx</b></div>"#),
    ("r1-22", r#"<div ref={setup("one")} ref={setup("two")} />"#),
    (
        "r1-23",
        r#"<div ref={setup("one")} {...{ref: setup("spread")}} ref={setup("two")} />"#,
    ),
    (
        "r1-24",
        r#"<button onClick={() => <b>event</b>} onFocus={click}>x</button>"#,
    ),
    (
        "r1-25",
        r#"<option value={<b>v</b>} value="safe">label</option>"#,
    ),
    (
        "r1-26",
        r#"<option {...{}} value={<b>v</b>}>label</option>"#,
    ),
    (
        "r1-27",
        r#"<select value={get("b")}><option value="a">a</option><option value="b">b</option></select>"#,
    ),
    (
        "r1-28",
        r#"<textarea value="initial" children={get("prop-child")}>{get("jsx")}</textarea>"#,
    ),
    (
        "r1-29",
        r#"<textarea defaultValue="initial" value={get("current")}>{get("jsx")}</textarea>"#,
    ),
    (
        "r1-30",
        r#"<textarea {...{}} value="initial">{get("jsx")}</textarea>"#,
    ),
    ("r1-31", r#"<noscript><b>hidden</b>{get("x")}</noscript>"#),
    (
        "r1-32",
        r#"<Show when={get(false)} keyed><b>then</b></Show>"#,
    ),
    ("r1-33", r#"<Show when={get(false)}><b>then</b></Show>"#),
    (
        "r1-34",
        r#"<Show when={get(true)} {...{}}><b>then</b></Show>"#,
    ),
    ("r1-35", r#"<Show when={get(true)}><b>then</b></Show>"#),
    (
        "r1-36",
        r#"<Show when={get(false)} fallback={<i>second</i>}><b>then</b></Show>"#,
    ),
    (
        "r1-37",
        r#"<Show fallback={<i>fallback</i>}><b>then</b></Show>"#,
    ),
    (
        "r1-38",
        r#"<div>{<Show when={get(false)} keyed><b>then</b></Show>}</div>"#,
    ),
    (
        "r1-39",
        r#"<div>{<Show when={get(false)}><b>then</b></Show>}</div>"#,
    ),
    (
        "r1-40",
        r#"<Show when={true}>{u => <div title={u()}>{u()}</div>}</Show>"#,
    ),
    ("r1-41", r#"<div ref={setup("ref")} REF={setup("REF")} />"#),
    ("r1-42", r#"<a prop:href={live()} HREF="/ssr" />"#),
    (
        "r1-43",
        r#"<div {...{}} title={() => <b>first</b>} title={() => null} />"#,
    ),
    (
        "r1-44",
        r#"<div {...{}} children={<b>attr</b>}>{get("jsx")}</div>"#,
    ),
    ("r1-45", r#"<div {...{}} ref={el => <b>discarded</b>} />"#),
    (
        "r1-46",
        r#"<select {...{}} value="v"><option value={<b>v</b>}>label</option></select>"#,
    ),
    (
        "r1-47",
        r#"<select {...get({value:"v"})}><option value={<b>v</b>}>label</option></select>"#,
    ),
    (
        "r1-48",
        r#"<div><section $ServerOnly title={mark("title")}><b>{mark("child")}</b></section></div>"#,
    ),
    (
        "r1-49",
        r#"<Show when={get(false)} keyed fallback="F"><b>then</b></Show>"#,
    ),
    (
        "r1-50",
        r#"<Show when={get(true)} keyed x="X"><b>then</b></Show>"#,
    ),
    (
        "r1-51",
        r#"<Show when={get(true)} x="X"><b>then</b></Show>"#,
    ),
    (
        "r3-01",
        r#"<div {...{}} title={/* @static */ mark("old")} title={mark("new")} {...{}} />"#,
    ),
    (
        "r3-02",
        r#"<div {...{}} children={/* @static */ mark("eager")}><b>kept</b></div>"#,
    ),
    (
        "r3-03",
        r#"<div {...{}} children={mark("attr")}>{get("jsx")}</div>"#,
    ),
    (
        "r3-04",
        r#"<div {...{innerHTML:"<i>spread</i>"}} textContent={mark("tail")}><b>JSX</b></div>"#,
    ),
    (
        "r3-05",
        r#"<textarea {...get({value:"spread-v"})} children={mark("tail-child")} />"#,
    ),
    (
        "r3-06",
        r#"<button onClick={()=>mark("first-handler")} onCLick={()=>mark("second-handler")}>go</button>"#,
    ),
    ("r3-07", r#"<div prop:textContent={mark("text")} />"#),
    ("r3-08", r#"<input textContent={mark("text")} />"#),
    (
        "r3-09",
        r#"<section $ServerOnly data-exact="root"><b data-exact="inside">kept</b></section>"#,
    ),
    (
        "r3-10",
        r#"<template><b title={mark("inner-title")}>{mark("template-txt")}</b></template>"#,
    ),
    (
        "r3-11",
        r#"<div style={{color:mark("red"),color:mark("green")}} />"#,
    ),
    (
        "r3-12",
        r#"<select value="y"><option value="x" selected={mark(true)}>x</option><option value="y">y</option></select>"#,
    ),
    ("r3-13", r#"<div {...{title:"first", TITLE:"second"}} />"#),
    (
        "r3-14",
        r#"<div {...{children:"from spread"}}><b>explicit</b></div>"#,
    ),
    (
        "r3-15",
        r#"<div {...{get title(){return mark("L")}}} title={mark("E")} />"#,
    ),
    (
        "r3-16",
        r#"<div title={mark("a")} {...get({get title(){return mark("M")}})} title={mark("b")} {...{id:"R"}} />"#,
    ),
    (
        "r3-17",
        r#"<div title={mark("explicit")} {...get({TITLE:"upper"})} />"#,
    ),
    (
        "r3-18",
        r#"<button {...{onClick:"irrelevant","prop:title":"assigned",id:"kept"}} />"#,
    ),
    ("r3-19", r#"<div {...{title:"first",title:"second"}} />"#),
    ("r3-20", r#"<div {...{title:null,id:"z"}} />"#),
    ("r3-21", r#"<div {...{title:"first",TITLE:"second"}} />"#),
    ("r3-22", r#"<div {...get({$key:"k",children:"c"})} />"#),
    (
        "r3-23",
        r#"<div class={{"a b":true}} class={{b:get(false),c:get(true)}} />"#,
    ),
    ("r3-24", r#"<div class={{"a b":get(true)}} />"#),
    ("r3-25", r#"<div class={{"":get(true)}} />"#),
    (
        "r3-26",
        r#"<div class={{active:get(true)}} prop:className="overwritten" />"#,
    ),
    (
        "r3-27",
        r#"<div {...{classList:{active:true}}} class={{base:true}} />"#,
    ),
    (
        "r3-28",
        r#"<div style={{"margin-left":get("7px"), margin:get("1px")}} />"#,
    ),
    (
        "r3-29",
        r#"<div style={{color:get("red !important"),display:"block"}} />"#,
    ),
    (
        "r3-30",
        r#"<div style={{"--Tone":get("red"),"--tone":get("blue")}} />"#,
    ),
    (
        "r3-31",
        r#"<div style={{display:get(false),opacity:get(0)}} />"#,
    ),
    ("r3-32", r#"<div style={{}} STYLE="display:none" />"#),
    ("r3-33", r#"<div tabIndex="04" prop:tabIndex={get(9)} />"#),
    (
        "r3-34",
        r#"<button disabled={false} prop:disabled={get(true)}>b</button>"#,
    ),
    (
        "r3-35",
        r#"<div title="initial" ref={el=>{el.title="changed"; mark("ref")}} />"#,
    ),
    (
        "r3-36",
        r#"<div ref={el=>{el.replaceChildren(); mark("clear-ref")}}><b>removed</b></div>"#,
    ),
    (
        "r3-37",
        r#"<div {...{ref:el=>mark("spread-ref")}} ref={el=>mark("explicit-ref")} />"#,
    ),
    (
        "r3-38",
        r#"<button onClick={()=>mark("click")} onclick={()=>mark("lowerclick")}>hit</button>"#,
    ),
    (
        "r3-39",
        r#"<button onClick={()=>mark("delegated")} on:click={()=>mark("direct")}>hit</button>"#,
    ),
    (
        "r3-40",
        r#"<button on:Click={()=>mark("capital")} on:click={()=>mark("lower")}>hit</button>"#,
    ),
    (
        "r3-41",
        r#"<x-probe data-x="base" fooBar={mark("camel")} children="cc" />"#,
    ),
    ("r3-42", r#"<button is="x-probe" foo-bar={mark("dash")} />"#),
    ("r3-43", r#"<input prop:textContent={mark("void-text")} />"#),
    (
        "r3-44",
        r#"<div children="children" ref={el=>el.textContent="ref"} />"#,
    ),
    (
        "r3-45",
        r#"<div innerHTML="<i>raw</i>"> {""} {/* c */} </div>"#,
    ),
    ("r3-46", r#"<div children="promoted">{}{/* c */}{}</div>"#),
    (
        "r3-47",
        r#"<div textContent="text"> 
    {}  
 </div>"#,
    ),
    (
        "r3-48",
        r##"<svg><use xlink:href={mark("#ns")} href="#plain" /></svg>"##,
    ),
    (
        "r3-49",
        r#"<svg><g class="static" prop:className={get("prop")} /></svg>"#,
    ),
    (
        "r3-50",
        r#"<svg><foreignObject><div style={{color:get("red")}}><span title="inner">html</span></div></foreignObject></svg>"#,
    ),
    (
        "r3-51",
        r#"<svg preserveAspectRatio="xMidYMid meet" preserveaspectratio={get("none")} />"#,
    ),
    (
        "r3-52",
        r#"<svg><g>{get(true) && <circle xmlns="http://www.w3.org/2000/svg" r="5" />}</g></svg>"#,
    ),
    (
        "r3-53",
        r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mi xml:lang={get("fr")} mathvariant="bold">x</mi></math>"#,
    ),
    (
        "r3-54",
        r#"<select value={mark("target")}><optgroup><option>{get("target")}</option></optgroup></select>"#,
    ),
    (
        "r3-55",
        r#"<select>{<><option value={<span>value</span>}>label</option></>}</select>"#,
    ),
    ("r3-56", r#"<textarea children={"\nchild"} />"#),
    (
        "r3-57",
        r#"<textarea value={get("later")} defaultValue={mark("default")}>jsx</textarea>"#,
    ),
    (
        "r3-58",
        r#"<div><noscript title={mark("n-title")}>{mark("n-body")}<b>bold</b></noscript><i>visible</i></div>"#,
    ),
    ("r3-59", r#"<noscript textContent={get("raw-text")} />"#),
    (
        "r3-60",
        r#"<html lang={get("en")}><head><meta name="x" content="head" /></head><body data-x="body"><main>page</main></body></html>"#,
    ),
    (
        "r3-61",
        r#"<head>{/* marker */}<title>{get("review")}</title></head>"#,
    ),
    ("r3-62", r#"<body textContent={get("shell")} />"#),
    (
        "r3-63",
        r#"<Pass {...{children:<i>discarded</i>}}><b>child</b></Pass>"#,
    ),
    (
        "r3-64",
        r#"<><Show when={get(1)} fallback={<i>F</i>}><b>T</b></Show><span>after</span></>"#,
    ),
    (
        "r3-65",
        r#"<Show when={get(0)} when={get(1)} fallback={<i>F</i>}><b>T</b></Show>"#,
    ),
    (
        "r3-66",
        r#"<Show when={get(0)} {...{fallback:<i>through spread</i>}}><b>T</b></Show>"#,
    ),
    (
        "r3-67",
        r#"<Show keyed={false} when={get(3)} fallback={<i>F</i>}>{n=><b>{n()}</b>}</Show>"#,
    ),
    ("r3-68", r#"<Show when={get(0)} fallback><b>T</b></Show>"#),
    (
        "r3-69",
        r#"<main><Show when={get(0)} fallback={<br />}><span>then</span></Show></main>"#,
    ),
    ("r3-70", r#"<Show when={<i>when</i>}><b>then</b></Show>"#),
    (
        "r3-71",
        r#"<svg onClick={()=> <option value={<i>drop</i>} />}><foreignObject><div bool:hidden /></foreignObject></svg>"#,
    ),
    (
        "r3-72",
        r#"<input type="image" src="/img.png" prop:src={get("/second.png")} />"#,
    ),
    (
        "r3-73",
        r#"<input type="text" defaultValue="default" prop:value={mark("live")} />"#,
    ),
    ("r3-74", r#"<div {...{hidden:true}} HIDDEN={false} />"#),
    (
        "r3-75",
        r#"<div title={mark("before-empty")} {...{title:undefined}} />"#,
    ),
    ("r3-76", r#"<div innerHTML={get("&lt;b&gt;")} />"#),
    ("r3-77", r#"<textarea value={true}>{get("old")}</textarea>"#),
    ("r3-78", r#"<script textContent={get("a < b && c")} />"#),
    ("r3-79", r#"<template children={<b>inserted</b>} />"#),
    (
        "r3-80",
        r#"<input {...{}} defaultValue={mark("default")} value={mark("live")} />"#,
    ),
    (
        "r3-81",
        r#"<input {...{defaultValue:"seed"}} value={mark("tail-value")} />"#,
    ),
    (
        "r3-82",
        r#"<input {...get({value:"v"})} defaultValue={mark("default")} />"#,
    ),
    (
        "r3-83",
        r#"<input defaultChecked={mark("default")} {...{checked:true}} />"#,
    ),
    (
        "r3-84",
        r#"<div {...{}} textContent={/* @static */ mark("eager")}><b>kept</b></div>"#,
    ),
    (
        "r3-85",
        r#"<div {...{}} title={/* @static */ mark("first")} title={/* @static */ mark("second")} {...{}} />"#,
    ),
    (
        "r3-86",
        r#"<div title={/* @static */ mark("head")} {...{title:"end"}} />"#,
    ),
    (
        "r3-87",
        r#"<select value={get("y")}><option value="x" prop:selected={get(true)}>x</option><option value="y">y</option></select>"#,
    ),
    ("r3-88", r#"<div textContent={null} />"#),
    (
        "r3-89",
        r#"<svg><foreignObject><noscript>{mark("n")}</noscript></foreignObject></svg>"#,
    ),
    (
        "r3-90",
        r#"<div style={{"border-left-color": "red",border: "1px solid blue"}} />"#,
    ),
    (
        "r3-91",
        r#"<html><head><title id="title">{mark("title")}</title></head><body><div>{mark("body")}</div></body></html>"#,
    ),
    (
        "r3-92",
        r#"<section><Show when={get(0)} fallback={<span>retain</span>}><b>never</b></Show></section>"#,
    ),
    (
        "r3-93",
        r#"<noscript><option value={<b/>}>x</option></noscript>"#,
    ),
    ("r3-94", r#"<option {...{}} value={<b>v</b>}>x</option>"#),
    (
        "r3-95",
        r#"<button onDblClick={()=>mark("first-handler")} onDblclick={()=>mark("second-handler")}>go</button>"#,
    ),
    (
        "r3-96",
        r#"<div innerHTML={mark("<i>stale</i>")} textContent={mark("<b>escaped?</b>")} />"#,
    ),
    (
        "r3-97",
        r#"<select value="y"><option {...{selected:true}} value="x">x</option><option value="y">y</option></select>"#,
    ),
    (
        "r3-98",
        r#"<select value="x"><option value="x" selected={<b>jsx</b>}>x</option></select>"#,
    ),
    (
        "r3-99",
        r#"<select value="x"><option>{<b>jsx</b>}</option></select>"#,
    ),
    (
        "r4-01",
        r#"<select value="x"><option value="x" selected={false}>x</option><option value="y">y</option></select>"#,
    ),
    (
        "r4-02",
        r#"<select value="y"><option value="x" selected={true}>x</option><option value="y">y</option></select>"#,
    ),
    (
        "r4-03",
        r#"<select><option selected={false}>first implicit</option><option>second</option></select>"#,
    ),
    (
        "r4-04",
        r#"<div><p prop:outerHTML="<b>new</b>"><i>old</i></p></div>"#,
    ),
    (
        "r4-05",
        r#"<div><p outerHTML="<b>new</b>"><i>old</i></p></div>"#,
    ),
    (
        "r4-06",
        r#"<input type="range" min="10" max="20" prop:value="99" />"#,
    ),
    ("r4-07", r#"<input type="file" prop:value="foo.txt" />"#),
    (
        "r4-08",
        r#"<select><option prop:selected={true}>a</option><option prop:selected={true}>b</option></select>"#,
    ),
    ("r4-09", r#"<input type="checkbox" prop:checked="false" />"#),
    ("r4-10", r#"<div textContent={true} />"#),
    ("r4-11", r#"<div textContent={false} />"#),
    ("r4-12", r#"<section innerHTML={null} />"#),
    ("r4-13", r#"<svg><g innerText="tag" /></svg>"#),
    ("r4-14", r#"<div innerText="a&b" />"#),
    ("r4-15", r#"<div title={"a\0b"} />"#),
    ("r4-16", r#"<div title={"a\rb"} />"#),
    ("r4-17", r#"<div class={{"x\ty":true}} />"#),
    ("r4-18", r#"<div style={{"--t":"a","--t":"b"}} />"#),
    (
        "r4-19",
        r#"<x-rev-changing title="first"><strong>gone</strong></x-rev-changing>"#,
    ),
    (
        "r4-20",
        r#"<article><x-rev-changing title="first"><strong>gone</strong></x-rev-changing></article>"#,
    ),
    ("r4-21", r#"<style><b>text in CSS</b></style>"#),
    (
        "r4-22",
        r#"<select><option>plain <b>repaired</b></option></select>"#,
    ),
    (
        "r4-23",
        r#"<select><div><option value="a">x</option></div></select>"#,
    ),
    (
        "r4-24",
        r#"get(false) ? <article>no</article> : <aside>yes</aside>"#,
    ),
    (
        "r4-25",
        r#"(() => { const unused = <div><b>discarded</b></div>; return <main>yes</main>; })()"#,
    ),
    (
        "r4-26",
        r#"Ignore({ children: <section><small>gone</small></section> })"#,
    ),
    (
        "r4-27",
        r#"<div onClick={() => <option value={<b>v</b>} />} />"#,
    ),
    (
        "r4-28",
        r#"<template><strong title="fixed">{mark("boom")}</strong></template>"#,
    ),
    (
        "r4-29",
        r#"<div><img textContent="void" /><b>after</b></div>"#,
    ),
    ("r4-30", r#"<div><title><b>t</b></title></div>"#), // The fifth review: user code at mount, client properties, server raw HTML, foreign
    // content breakout, raw-text escaping, class/style normalization, an empty hydratable
    // `textContent`, dead branches.
    (
        "r5-n01-ref-child-removes-self",
        r#"<article><strong ref={el => el.remove()}>old</strong><i>sib</i></article>"#,
    ),
    (
        "r5-n02-ref-child-clears-parent",
        r#"<article><strong ref={el => { queueMicrotask(() => {}); el.parentNode.textContent = "cleared"; }}>old</strong><i>sib</i></article>"#,
    ),
    (
        "r5-n03-ref-child-sets-parent-title",
        r#"<div title="first"><b ref={el => { el.parentNode.setAttribute("title", "second"); }} /></div>"#,
    ),
    (
        "r5-n04-ref-sibling-title",
        r#"<div><b title="first" /><i ref={el => { el.previousSibling.setAttribute("title", "second"); }} /></div>"#,
    ),
    (
        "r5-n07-anchor-text-prop",
        r##"<a href="#x" prop:text="new"><b>old</b></a>"##,
    ),
    (
        "r5-n08-anchor-text-prop-textchild",
        r##"<div><a href="#x" prop:text="new">old</a></div>"##,
    ),
    (
        "r5-n09-table-thead-null",
        r#"<table prop:tHead={null}><thead><tr><td>h</td></tr></thead><tbody><tr><td>b</td></tr></tbody></table>"#,
    ),
    (
        "r5-n10-table-caption-null",
        r#"<table prop:caption={null}><caption>c</caption><tbody><tr><td>b</td></tr></tbody></table>"#,
    ),
    (
        "r5-n11-select-length-zero",
        r#"<select prop:length={0}><option>a</option><option>b</option></select>"#,
    ),
    (
        "r5-n12-option-text-prop",
        r#"<select><option prop:text="new">old</option></select>"#,
    ),
    (
        "r5-n13-title-text-prop",
        r#"<div><title prop:text="new">old</title></div>"#,
    ),
    (
        "r5-n15-ssr-innerhtml-escape-dynamic",
        r#"<section><div innerHTML={get("</div></section><i>esc</i>")} /><b>kept</b></section>"#,
    ),
    (
        "r5-n16-ssr-innerhtml-escape-static",
        r#"<section><div innerHTML="</div></section><i>esc</i>" /><b>kept</b></section>"#,
    ),
    (
        "r5-n17-ssr-style-children-escape",
        r#"<div><style>{get("</style><b>esc</b>")}</style><i>sib</i></div>"#,
    ),
    (
        "r5-n18-ssr-p-span-innerhtml-block",
        r#"<p><span innerHTML={get("<div>block</div>")} /><b>after</b></p>"#,
    ),
    (
        "r5-n19-ssr-p-span-innerhtml-static",
        r#"<p><span innerHTML="<div>block</div>" /><b>after</b></p>"#,
    ),
    (
        "r5-n20-ssr-li-innerhtml-li",
        r#"<ul><li innerHTML={get("<li>nested</li>")} /><li>second</li></ul>"#,
    ),
    (
        "r5-n21-svg-g-innerhtml-div",
        r#"<svg><g innerHTML={get("<div>x</div>")} /><circle r="1" /></svg>"#,
    ),
    (
        "r5-n22-svg-font-color-breakout",
        r#"<svg><font color="red">x</font><g /></svg>"#,
    ),
    (
        "r5-n31-xmp-textcontent-lt",
        r#"<div><xmp textContent="a<b" /></div>"#,
    ),
    (
        "r5-n32-iframe-textcontent",
        r#"<div><iframe textContent="a<b" /></div>"#,
    ),
    ("r5-n35-class-spaces", r#"<div class="  a   b  " />"#),
    ("r5-n71-textcontent-empty", r#"<div textContent={""} />"#),
    (
        "r5-n91-show-false-eval",
        r#"<section><Show when={false}><b title={mark("dead")} /></Show></section>"#,
    ),
    (
        "r5-n92-and-false",
        r#"<div>{false && <b title={mark("and")} />}</div>"#,
    ),
    (
        "r5-n93-ternary-const",
        r#"<div>{true ? <i /> : <b title={mark("tern")} />}</div>"#,
    ),
    (
        "r5-s01-ssr-script-escape",
        r#"<div><script>{get("</script><b>esc</b>")}</script><i>sib</i></div>"#,
    ),
    (
        "r5-s05-ssr-style-nested-escape",
        r#"<div><section><style>{get("</style></section></div><b>esc</b>")}</style></section><i>sib</i></div>"#,
    ),
    (
        "r5-s06-ssr-noembed-textcontent",
        r#"<div><noembed textContent="a<b" /></div>"#,
    ),
    (
        "r5-s07-ssr-noframes-textcontent",
        r#"<div><noframes textContent="a<b" /></div>"#,
    ),
    (
        "r5-s08-ssr-script-textcontent-close",
        r#"<div><script textContent={get("</script><b>esc</b>")} /><i>sib</i></div>"#,
    ),
    (
        "r5-s09-ssr-style-textcontent-close",
        r#"<div><style textContent={get("</style><b>esc</b>")} /><i>sib</i></div>"#,
    ),
    (
        "r5-s11-ssr-innerhtml-table-escape",
        r#"<div><table><tbody innerHTML={get("</tbody></table><b>esc</b>")} /></table><i>sib</i></div>"#,
    ),
    (
        "r5-s12-ssr-innerhtml-a-in-a",
        r##"<div><a href="#1"><span innerHTML={get("<a href='#2'>in</a>")} /><b>after</b></a></div>"##,
    ),
    (
        "r5-p01-prop-text-script",
        r#"<div><script prop:text="1" /><b>x</b></div>"#,
    ),
    (
        "r5-p02-prop-tfoot-null",
        r#"<table prop:tFoot={null}><tbody><tr><td>b</td></tr></tbody><tfoot><tr><td>f</td></tr></tfoot></table>"#,
    ),
    ("r5-w01-class-nbsp-literal", "<div class=\"a\u{a0}b\" />"),
    ("r5-w02-class-nbsp-entity", r#"<div class="a&nbsp;b" />"#),
    (
        "r5-w03-style-string-spaces",
        r#"<div style="--x:'a   b'" />"#,
    ),
    ("r5-w04-class-emspace", "<div class=\"a\u{2003}b\" />"),
    (
        "r5-w06-style-content-spaces",
        r#"<div style={{ "--y": "'a   b'" }} />"#,
    ),
    // Round 6: markup a server inserts into an HTML element, which the parser may rearrange
    // (a block closes a `p`, an `li` an `li`, an `a` an `a`, a `tr` a `td`).
    (
        "r6-q110-root-p-span-insert-div",
        r#"<p><span>{<div>blk</div>}</span><b>after</b></p>"#,
    ),
    (
        "r6-q115-a-span-insert-a",
        r##"<a href="#1"><span>{<a href="#2">in</a>}</span><b>x</b></a>"##,
    ),
    (
        "r6-q91-p-span-insert-div",
        r#"<section><p><span>{<div>blk</div>}</span><b>after</b></p></section>"#,
    ),
    (
        "r6-q92-p-span-compchild-div",
        r#"<section><p><span><Pass><div>blk</div></Pass></span><b>after</b></p></section>"#,
    ),
    (
        "r6-q93-p-span-samemodule-comp",
        r#"export function App() { const C = () => <div>blk</div>; return <section><p><span><C /></span><b>after</b></p></section>; }"#,
    ),
    (
        "r6-q105-p-span-insert-block-dynamic",
        r#"<section><p><span>{live() ? <div>blk</div> : null}</span><b>after</b></p></section>"#,
    ),
    (
        "r6-q116-p-span-compchild-p",
        r#"<section><p><span><Pass><p>inner</p></Pass></span><b>after</b></p></section>"#,
    ),
    (
        "r6-q106-li-span-insert-li",
        r#"<ul><li><span>{<li>n</li>}</span><b>x</b></li></ul>"#,
    ),
    (
        "r6-q95-td-insert-tr",
        r#"<section><table><tbody><tr><td>{<tr><td>n</td></tr>}</td><td>2</td></tr></tbody></table></section>"#,
    ),
    (
        "r6-q05-insert-block-in-p-outer",
        r#"<section><p>{<div>blk</div>}</p><b>after</b></section>"#,
    ),
    (
        "r6-q06-insert-li-in-li",
        r#"<ul><li>{<li>n</li>}<b>x</b></li><li>z</li></ul>"#,
    ),
    (
        "r6-q07-insert-a-in-a",
        r##"<div><a href="#1">{<a href="#2">in</a>}<b>x</b></a><i>y</i></div>"##,
    ),
    (
        "r6-children-attribute-block-in-p",
        r#"<section><p><span children={<div>blk</div>} /><b>after</b></p></section>"#,
    ),
    // Round 6: a hydratable server writes a space for falsy `textContent`.
    ("r6-q66-textcontent-zero", r#"<div textContent={0} />"#),
    ("r6-q98-textcontent-negzero", r#"<div textContent={-0} />"#),
    (
        "r6-q128-textcontent-float-zero",
        r#"<div textContent={0.0} />"#,
    ),
    ("r6-q97-textcontent-nan", r#"<div textContent={NaN} />"#),
    // Round 6: user code at mount in another root of the module (a same-module component, a
    // top-level root, a custom element's callbacks).
    (
        "r6-q111-comp-ref-removes-member",
        r#"export function App() { const C = () => <i ref={el => { const b = el.parentNode && el.parentNode.parentNode && el.parentNode.parentNode.querySelector("b"); if (b) b.remove(); }} />; return <article><div><C /></div><b>kept</b></article>; }"#,
    ),
    (
        "r6-q112-toplevel-ref-removes-member",
        "const X = () => <i ref={el => { const b = el.parentNode && el.parentNode.parentNode && el.parentNode.parentNode.querySelector(\"b\"); if (b) b.remove(); }} />;\nexport const App = () => <article><div>{X()}</div><b>kept</b></article>;",
    ),
    (
        "r6-q113-comp-ref-clears-grandparent",
        r#"export function App() { const C = () => <i ref={el => { const a = el.parentNode && el.parentNode.parentNode; if (a) a.textContent = "cleared"; }} />; return <article><div><C /></div><b>kept</b></article>; }"#,
    ),
    (
        "r6-q117-custom-element-in-samemodule-comp",
        r#"export function App() { if (typeof customElements !== "undefined" && !customElements.get("x-rev6-rm")) customElements.define("x-rev6-rm", class extends HTMLElement { connectedCallback() { const a = this.parentNode && this.parentNode.parentNode; const b = a && a.querySelector("b"); if (b) b.remove(); if (a) a.setAttribute("title", "second"); } }); const C = () => <x-rev6-rm />; return <article title="first"><div><C /></div><b>kept</b></article>; }"#,
    ),
    // Round 7: an inserted root's own tree, reparsed in the context the server writes it into.
    (
        "r7-p01-comp-span-div-in-p",
        "export function App() { const C = () => <span><div>x</div><b>y</b></span>; return <section><p><C /></p></section>; }",
    ),
    (
        "r7-p02-toplevel-span-div-in-p",
        "const X = () => <span><div>x</div><b>y</b></span>;\nexport function App() { return <section><p>{X()}</p></section>; }",
    ),
    (
        "r7-p03-comp-b-li-in-li",
        "export function App() { const C = () => <b><li>n</li></b>; return <ul><li><C /></li></ul>; }",
    ),
    (
        "r7-p04-comp-span-a-in-a",
        r##"export function App() { const C = () => <span><a href="#2">in</a></span>; return <div><a href="#1"><C /></a></div>; }"##,
    ),
    (
        "r7-p05-comp-b-p-in-p",
        "export function App() { const C = () => <b><p>x</p></b>; return <section><p><C /></p></section>; }",
    ),
    (
        "r7-p06-comp-div-p-in-p-control",
        "export function App() { const C = () => <div><p>x</p></div>; return <section><p><span><C /></span></p></section>; }",
    ),
    (
        "r7-p07-comp-div-li-in-li",
        "export function App() { const C = () => <div><li>x</li></div>; return <ul><li><C /></li></ul>; }",
    ),
    (
        "r7-p08-comp-div-form-in-form",
        "export function App() { const C = () => <div><form><b>x</b></form></div>; return <form><C /></form>; }",
    ),
    (
        "r7-p09-comp-span-button-in-button",
        "export function App() { const C = () => <span><button>x</button></span>; return <div><button><C /></button></div>; }",
    ),
    (
        "r7-p10-comp-span-dd-in-dt",
        "export function App() { const C = () => <span><dd>x</dd></span>; return <dl><dt><C /></dt></dl>; }",
    ),
    (
        "r7-p11-comp-span-table-in-p",
        "export function App() { const C = () => <span><table><tbody><tr><td>x</td></tr></tbody></table></span>; return <section><p><C /></p></section>; }",
    ),
    (
        "r7-p12-toplevel-const-el-in-p",
        "const el = <span><div>x</div></span>;\nexport function App() { return <section><p>{el}</p></section>; }",
    ),
    (
        "r7-d04-passchild-span-div-in-p",
        "<section><p><Pass><span><div>x</div></span></Pass></p></section>",
    ),
    (
        "r7-d05-export-const-alone",
        "export const C = () => <span><div>x</div><b>y</b></span>;\nexport const App = () => <main><C /></main>;",
    ),
    // Round 7: raw server HTML or a `<script>` in one family changes another.
    (
        "r7-p13-raw-a-across-families",
        "const H = () => <div innerHTML=\"<a href='#'>\" />;\nconst A = () => <article><b>kept</b></article>;\nexport function App() { return <main>{H()}{A()}</main>; }",
    ),
    (
        "r7-p14-raw-comment-across-families",
        "const H = () => <div innerHTML=\"<b>\" />;\nconst A = () => <article><i>kept</i></article>;\nexport function App() { return <main>{H()}{A()}</main>; }",
    ),
    (
        "r7-p15-script-across-families",
        "const H = () => <script>{\"document.querySelectorAll('i').forEach(e => e.remove())\"}</script>;\nconst A = () => <article><i>kept</i></article>;\nexport function App() { return <main>{A()}{H()}</main>; }",
    ),
    // Round 7: a server writes `textContent`/`innerText` of JSX or a runtime value as markup.
    (
        "r7-d01-tc-jsx-in-p",
        "<section><p><span textContent={<div>x</div>} /><b>after</b></p></section>",
    ),
    (
        "r7-d02-tc-get-jsx-in-p",
        "<section><p><span textContent={get(<div>x</div>)} /><b>after</b></p></section>",
    ),
    (
        "r7-d03-tc-array-jsx",
        "<section><p><span textContent={[<div>x</div>]} /><b>after</b></p></section>",
    ),
    ("r7-e04-tc-jsx-plain", "<div textContent={get(<b>x</b>)} />"),
    (
        "r7-e06-tc-jsx-in-li",
        "<ul><li textContent={<li>n</li>} /><li>z</li></ul>",
    ),
    (
        "r7-e07-children-attr-get-jsx",
        "<section><p><span children={get(<div>x</div>)} /><b>after</b></p></section>",
    ),
    (
        "r7-e08-tc-live-string",
        "<section><p><span textContent={live()} /><b>after</b></p></section>",
    ),
    (
        "r7-e09-innertext-jsx",
        "<section><p><span innerText={<div>x</div>} /><b>after</b></p></section>",
    ),
    // Round 7: SSR writes JSX in an attribute value raw inside the quotes.
    (
        "r7-e01-title-jsx-quote",
        r#"<div title={<b class="c">x</b>} data-k="v"><i>y</i></div>"#,
    ),
    (
        "r7-e02-title-get-jsx-quote",
        r#"<div title={get(<b class="c">x</b>)} data-k="v"><i>y</i></div>"#,
    ),
    (
        "r7-e03-title-string-quote-control",
        r#"<div title={get('"><u>')} data-k="v"><i>y</i></div>"#,
    ),
    (
        "r7-e05-class-jsx",
        r#"<div class={<b class="c">x</b>} data-k="v"><i>y</i></div>"#,
    ),
    (
        "r7-e10-value-jsx-input",
        r#"<div><input value={<b class="c">x</b>} data-k="v" /><i>y</i></div>"#,
    ),
    // Round 8: the server's own attributes (`_hk`, `$key`'s `_key`) in other spellings.
    (
        "r8-i04-key-false-and-dollar",
        r#"<div _key={false} $key="k" />"#,
    ),
    ("r8-i06-hk-upper", r#"<div _HK="mine" />"#),
    ("r8-i11-key-upper-false", r#"<div $key="k" _KEY={false} />"#),
    (
        "r8-i13-key-dyn-false",
        r#"<div $key={get("k")} _key={false} />"#,
    ),
    // Round 9: a spread's (or `Dynamic`'s) keys the server writes raw, swallowing a sibling.
    (
        "r9-s20-spread-literal-innerhtml",
        r#"<main><div {...{ innerHTML: "<section title='" }} /><section title="t" data-q="'">x</section></main>"#,
    ),
    (
        "r9-s03-spread-get-innerhtml",
        r#"<main><div {...get({ innerHTML: "<section title='" })} /><section title="t">x</section></main>"#,
    ),
    (
        "r9-s24-component-forwards-innerhtml",
        r#"export function App() { const Html = (props) => <div {...props} />; return <main><Html innerHTML={get("<section title='")} /><section title="t" data-q="'">x</section></main>; }"#,
    ),
    (
        "r9-s12-spread-style-children",
        r#"<main><style {...{ children: "</style><section title='" }} /><section title="t">x</section></main>"#,
    ),
    (
        "r9-e06-dynamic-innerhtml",
        r#"export { App }; import { Dynamic } from "@solidjs/web"; function App() { return <main><Dynamic component="div" innerHTML={"<section title='"} /><section title="t" data-q="'">x</section></main>; }"#,
    ),
];

/// The module of case `jsx`: the expression `App` returns, or (a case starting with `export` or
/// `const`) the module's own declarations of `App`.
pub fn module(jsx: &str) -> String {
    if jsx.starts_with("export ") || jsx.starts_with("const ") {
        return format!("{PRELUDE}{jsx}\n");
    }
    format!("{PRELUDE}export const App = () => ({jsx});\n")
}
