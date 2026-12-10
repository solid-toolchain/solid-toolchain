//! `solid/no-innerhtml` against Solid 2.0.4: every shape the rule reports and the important ones
//! it leaves alone, rendered by this compiler in the fresh client (DOM), the server (SSR,
//! hydratable SSR) and the client hydrating the server's HTML. For each probe the test runs the
//! rule on the same source (a `.jsx` no TypeScript program checks, or a `.tsx` under
//! `// @ts-nocheck`; no type layer) and holds its verdict to what the runs leave:
//!
//! - **dangerous**: a payload (`<img id="pwn">`) is routed through every source the module does
//!   not write (the props, a `let` and a closed-looking object another function writes, both set
//!   at load): a reported value lets it into the fresh DOM, the server's markup and the hydrated
//!   DOM (a `prop:` only into the DOMs), a silent one (constants, `&&` of a constant, closed
//!   data, an array of literals, #65's per-key reads) renders only what the module writes;
//!   the module's own data exported is reported as on main (another module may write it);
//!   passed on, it is reported (the code it is passed to may write the payload); a
//!   write of the module from a prop is reported whatever else the data does (exported,
//!   passed on, `Object.assign`, an alias behind a numeric key); sol-pr20-r2 1: every way
//!   to give that payload a literal type (an assertion, an annotation over `any`, a function
//!   typed to return a literal, a generic, an overload, an enum, `as const`, `satisfies`, a
//!   JSDoc cast) is reported and delivers it, in every run;
//! - **children conflict**: a reported element's content differs between the DOM and the
//!   server's markup (what a hydrating client keeps); the silent probes that agree do (a
//!   comment or white space across lines is no child to the server; a `children` attribute
//!   before `innerHTML`; `innerHTML={false}`; sol-pr20-r2 7: the same markup as the children
//!   write, `""` or `null` beside children that print nothing; #73: `""` beside `{null}`,
//!   booleans, `{undefined}`, nested, attributed or respelled markup, a component), and `""` or
//!   `null` beside children that print is a conflict (the browser clears them). #73: a
//!   conflict is reported only where the facts prove the contents differ, so the silent probes
//!   that differ at runtime (a dynamic value or child, `{undefined}`, a choice with one
//!   agreeing outcome) are recorded misses, never reports. #236: a formatting element raw
//!   markup earlier left open is rebuilt around a `<div>`'s children, which then agree with a
//!   value of that one element around their text (silent; the same element with nothing
//!   earlier is a recorded miss); a phrasing element and any other value stay conflicts;
//! - **not HTML**: each fix (`textContent`), run as a pair with the source as written, differs
//!   nowhere (DOM, SSR, hydratable SSR, hydration); each fix the rule refuses, applied by hand,
//!   differs (a reference the parser decodes, a carriage return, a falsy value a hydratable
//!   server writes as a space, `<table>`'s foster parenting; `<template>`'s inert content is
//!   refused too, but the harness does not serialize it). sol-pr20-r2 4: a `ref` that sees
//!   which property is set (on the element with a value written in an effect, on an ancestor,
//!   on a sibling) makes the hand-applied fix differ, and the rule offers none wherever the
//!   module has a `ref`, a spread or a custom element;
//! - **`dangerouslySetInnerHTML`**: written as the attribute `[object Object]` everywhere, and
//!   never fixed. sol-pr20-r2 2: the migration by hand (`innerHTML={value}`) leaves different
//!   content in the DOM and the server's markup in a `<table>` (foster parenting) and a void
//!   element.
//!
//! - **module-closed literals (ruling P)**: a signal whose every write is a literal, a store with
//!   no setter, a local function returning literals and a forwarded prop every tag gives one
//!   hold only the module's literals in every snapshot of every run (mount, after the clicks
//!   and ticks, the server's markup, hydration and after its clicks), and each escape twin a
//!   single module can run (the setter passed on, aliased, `.call`ed, the tuple held whole, a
//!   write from a `let`, an updater over it, a derived signal, a bound store setter,
//!   `snapshot(store)` mutated, `createStore(store)` re-wrapped, a getter, a value, a prototype
//!   or a spread in the store's literal, a function returning its argument or reassigned, a
//!   forwarded component given as a value, spread over or called) lets the payload in. The
//!   twins the ruling reports with no input (an updater returning a literal, `ref={set}`, an
//!   `async` function) leave the literal or no markup; an export's twin needs another module.
//!
//! - **an opaque module (#316)**: a global read in an exported component is reported when
//!   every eval uses a literal that cannot declare bindings in sloppy code. All the native
//!   ES module probes (`runner/esm.cjs`) deliver the payload, including the cases the rule
//!   withholds for sloppy output. The sloppy control shows a `var` shadowing the global.
//!
//! sol-pr20's and sol-pr20-r2's reproducers are among the probes. What no runtime decides is not
//! probed here: TypeScript's answers (`solid_check/tests/no_innerhtml.rs` and the type layer's
//! own tests), a universal renderer.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::types::TypeScope;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, CaseResult, Config, Mode, run, runner_dir};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// What the runs must show for a probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    /// The payload reaches the fresh DOM, the server's markup (plain and hydratable) and the
    /// hydrated DOM (`true`), or none of them.
    Payload(bool),
    /// The payload reaches the fresh and the hydrated DOM only (a client property).
    ClientPayload,
    /// The client's DOM and the server's markup differ (`true`) or agree.
    Differ(bool),
    /// The rule's fix (its first suggestion), as a pair: no difference anywhere.
    FixHolds,
    /// No fix, and the source with `from` replaced by `to` by hand, as a pair: a difference.
    RefusedFixDiffers(&'static str, &'static str),
    /// No fix: the `[object Object]` attribute in every run.
    Attribute,
    /// No fix: the fix-offer gate withholds it (#232 part A: F4 does not follow a binding in
    /// `innerHTML`, so the module may run code from a string). The fix written by hand (`from`
    /// replaced by `to`), as a pair: no difference (the gate costs a fix, never behaviour).
    GateWithholds(&'static str, &'static str),
}

/// A probe: the JSX of `Inner` (`props.html` is the payload, `props.kid` other markup,
/// `props.show` truthy, `props.key` `"home"`), the kinds the rule reports, what the runs show.
/// `ts`: a `.tsx` under `// @ts-nocheck`, with the typed prelude.
struct Probe {
    jsx: &'static str,
    kinds: &'static [&'static str],
    expect: Expect,
    ts: bool,
}

const fn probe(jsx: &'static str, kinds: &'static [&'static str], expect: Expect) -> Probe {
    Probe {
        jsx,
        kinds,
        expect,
        ts: false,
    }
}

const fn typed(jsx: &'static str, kinds: &'static [&'static str], expect: Expect) -> Probe {
    Probe {
        jsx,
        kinds,
        expect,
        ts: true,
    }
}

use Expect::{
    Attribute, ClientPayload, Differ, FixHolds, GateWithholds, Payload, RefusedFixDiffers,
};

const PROBES: &[Probe] = &[
    // ---- Dangerous: a source the module does not write --------------------------------------
    probe(
        "<div innerHTML={props.html} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={sanitize(props.html)} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={`<p>${props.html}</p>`} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={\"<p>\" + props.html} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={c() ? H : props.html} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={props.html || H} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={props.html ?? H} />",
        &["dangerous"],
        Payload(true),
    ),
    probe("<div innerHTML={mutable} />", &["dangerous"], Payload(true)),
    probe(
        "<div innerHTML={ICONS_W.home} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<i prop:innerHTML={props.html} />",
        &["dangerous"],
        ClientPayload,
    ),
    probe(
        "<svg innerHTML={props.html} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={[H, props.html][1]} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={[[props.html]][0][0]} />",
        &["dangerous"],
        Payload(true),
    ),
    // sol-pr20-r2's follow-up: a text too long for the constants (8 KiB) hides no operand.
    probe(
        "<div innerHTML={LONG + sanitize(props.html)} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={`${LONG}${props.html}`} />",
        &["dangerous"],
        Payload(true),
    ),
    // #361: a quoted attribute decodes JSX entities. A brace expression decodes JavaScript
    // escapes. A backslash in a quoted attribute survives code generation as literal text.
    probe(
        r#"<div innerHTML="&lt;img id=&quot;pwn&quot;&gt;" />"#,
        &[],
        Payload(true),
    ),
    probe(
        r#"<div innerHTML={'\x3cimg id="pwn"\x3e'} />"#,
        &[],
        Payload(true),
    ),
    // Under this compiler: text, no `<img>`. `@solidjs/babel-plugin`'s DOM output decodes the
    // escapes and writes the `<img>` (`quoted_text_under_both_compilers`): silent.
    probe(
        r#"<div innerHTML='\x3cimg id="pwn"\x3e' />"#,
        &[],
        Payload(false),
    ),
    // ---- sol-pr20-r2 1: a literal type on outside text ---------------------------------------
    typed(
        "<div innerHTML={props.html as \"<i>trusted</i>\"} />",
        &["dangerous"],
        Payload(true),
    ),
    typed("<div innerHTML={trusted} />", &["dangerous"], Payload(true)),
    typed("<div innerHTML={read()} />", &["dangerous"], Payload(true)),
    typed(
        "<div innerHTML={props.html as unknown as \"<i>x</i>\"} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={props.html as any} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={(props.html as any) satisfies \"<i>x</i>\"} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={props.html!} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={([props.html] as const)[0]} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={({ html: props.html } as const).html} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={cast<\"<i>x</i>\">(props.html)} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={pick(\"a\")} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={narrowed} />",
        &["dangerous"],
        Payload(true),
    ),
    typed(
        "<div innerHTML={shaped.html} />",
        &["dangerous"],
        Payload(true),
    ),
    typed("<div innerHTML={member} />", &["dangerous"], Payload(true)),
    typed(
        "<div innerHTML={(props as { html: \"<i>a</i>\" | \"<b>b</b>\" }).html} />",
        &["dangerous"],
        Payload(true),
    ),
    // A JSDoc cast, in JavaScript.
    probe(
        "<div innerHTML={/** @type {\"<i>x</i>\"} */ (props.html)} />",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={documented} />",
        &["dangerous"],
        Payload(true),
    ),
    // What the constants prove needs no type.
    typed(
        "<div innerHTML={([\"<b>x</b>\", \"<i>x</i>\"] as const)[0]} />",
        &[],
        Payload(false),
    ),
    typed("<div innerHTML={H as string} />", &[], Payload(false)),
    typed(
        "<div innerHTML={(ICONS as { home: string }).home} />",
        &[],
        Payload(false),
    ),
    // ---- Static: only what the module writes ------------------------------------------------
    probe("<div innerHTML=\"<b>a</b>\" />", &[], Payload(false)),
    probe("<div innerHTML={H} />", &[], Payload(false)),
    probe("<div innerHTML={`<b>${H}</b>`} />", &[], Payload(false)),
    probe(
        "<div innerHTML={c() ? \"<b>a</b>\" : \"<i>b</i>\"} />",
        &[],
        Payload(false),
    ),
    probe(
        "<div innerHTML={c() && \"<b>a</b>\"} />",
        &[],
        Payload(false),
    ),
    probe("<div innerHTML={props.show && H} />", &[], Payload(false)),
    probe("<div innerHTML={ICONS.home} />", &[], Payload(false)),
    probe("<div innerHTML={ICONS[props.key]} />", &[], Payload(false)),
    probe("<div innerHTML={DEEP.nested.away} />", &[], Payload(false)),
    // #65 item 1: closed per key. A nested object or a function beside the key read does not
    // decline it: the read hands out a primitive.
    probe("<div innerHTML={NESTED.home} />", &[], Payload(false)),
    probe("<div innerHTML={NESTED[\"home\"]} />", &[], Payload(false)),
    probe("<div innerHTML={NESTED.list[0]} />", &[], Payload(false)),
    probe("<div innerHTML={WITH_FN.label} />", &[], Payload(false)),
    // The module's own literal, exported, that the module neither passes on nor writes: another
    // module may write it, so it is reported as on main (review round 2 of #73/#65). Passed
    // on, it is reported too: the code it is passed to may write outside text into it
    // (`taint`), which the facts do not follow.
    probe(
        "<div innerHTML={SHARED.home} />",
        &["dangerous"],
        Payload(false),
    ),
    probe(
        "<div innerHTML={KEPT.home} />",
        &["dangerous"],
        Payload(false),
    ),
    probe(
        "<div innerHTML={TAINTED.home} />",
        &["dangerous"],
        Payload(true),
    ),
    // Review of #73/#65, blocker 3: an export or an escape never masks a write of the module
    // from a prop (each silent on 7b34d563).
    probe(
        "(EXPORTED_W.body = props.html, <div innerHTML={EXPORTED_W.body} />)",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "(LATE_EXPORT.body = props.html, <div innerHTML={LATE_EXPORT.body} />)",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "(Object.assign(ASSIGNED, { body: props.html }), <div innerHTML={ASSIGNED.body} />)",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "(Object.assign(EXPORTED_A, { body: props.html }), <div innerHTML={EXPORTED_A.body} />)",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "(sharedMember.html = props.html, <div innerHTML={SHARED_INNER.inner.html} />)",
        &["dangerous"],
        Payload(true),
    ),
    // Blocker 1: a numeric key JavaScript spells `1000000000000000.2` (Rust's shortest digits
    // break the tie to `...0.3`), written through an alias under either spelling.
    probe(
        "(numericMember.html = props.html, <div innerHTML={NUMERIC[\"1000000000000000.2\"].html} />)",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "(numericStringMember.html = props.html, <div innerHTML={NUMERIC_S[\"1000000000000000.2\"].html} />)",
        &["dangerous"],
        Payload(true),
    ),
    probe(
        "<div innerHTML={[\"<b>x</b>\", \"<i>x</i>\"][props.index]} />",
        &[],
        Payload(false),
    ),
    probe("<div innerHTML={LONG} />", &[], Payload(false)),
    probe("<div innerHTML={LONG + H} />", &[], Payload(false)),
    probe("<div innerHTML />", &[], Payload(false)),
    probe("<div innerHTML={null} />", &[], Payload(false)),
    // ---- Children conflicts -----------------------------------------------------------------
    // Not reported where what either side prints is not proven: a dynamic value (the server's
    // children may print it), an expression child (the browser inserts it after `innerHTML`;
    // the two differ here only by escaping, and agree for text with no markup).
    probe(
        "<div innerHTML={props.html}><b>kid</b></div>",
        &["dangerous"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\">{props.kid}</div>",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\">{TEXT}</div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\">{null}</div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\">{\"\"}</div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML={undefined}><b>kid</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\" children={props.kid} />",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\" children=\"plain\" />",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\" children={null} />",
        &["conflict"],
        Differ(true),
    ),
    // #374: an `option` or `optgroup` where no `select` may be open around it keeps its
    // elements; inside a `select` the parsers disagree (parse5 drops the `<div>`: here both
    // sides agree on nothing), not judged.
    probe(
        "<option><div innerHTML=\"<b>x</b>\">c</div></option>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div><optgroup><p innerHTML=\"<b>x</b>\">c</p></optgroup></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<select><option><div innerHTML=\"<b>x</b>\">c</div></option></select>",
        &[],
        Differ(false),
    ),
    // A `ref` on the element may write the content itself (review of #73, blocker 2): not
    // proven to differ, a recorded miss where it writes nothing.
    probe(
        "<div ref={grab} innerHTML=\"<b>x</b>\"><b>kid</b></div>",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\" textContent=\"t\"><b>kid</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div textContent=\"t\" innerHTML=\"<b>x</b>\"><b>kid</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\" innerHTML=\"<i>y</i>\"><b>kid</b></div>",
        &["conflict"],
        Differ(true),
    ),
    // sol-pr20-r2 7: `""` and `null` clear the children in the browser; the server keeps them.
    probe(
        "<div innerHTML=\"\"><b>kid</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML={null}><b>kid</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe("<div innerHTML=\"\">kid</div>", &["conflict"], Differ(true)),
    // #236: raw markup before the element leaves a formatting element the parser rebuilds
    // around the server's children, which then build the value's tree: silent, and the runs
    // agree. Without one the same element differs: a recorded miss (another module rendered
    // earlier may leave one). Kept: a value no rebuilt copy can build, and a phrasing element,
    // whose own start tag takes the copy.
    probe(
        "<section><i innerHTML={\"<b>\"} /><div innerHTML=\"<b>x</b>\">x</div></section>",
        &[],
        Differ(false),
    ),
    probe(
        "<section><i innerHTML={\"<u>\"} /><p innerHTML={\"<u>y</u>\"}>y</p></section>",
        &[],
        Differ(false),
    ),
    probe(
        "<section><i innerHTML={\"<b>\"} /><h2 innerHTML=\"<b>t</b>\">{\"t\"}</h2></section>",
        &[],
        Differ(false),
    ),
    probe("<div innerHTML=\"<b>x</b>\">x</div>", &[], Differ(true)),
    probe(
        "<section><i innerHTML={\"<b>\"} /><div innerHTML=\"<b>y</b>\">x</div></section>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<section><i innerHTML={\"<b>\"} /><div innerHTML=\"<span>x</span>\">x</div></section>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<section><i innerHTML={\"<b>\"} /><span innerHTML=\"<b>x</b>\">x</span></section>",
        &["conflict"],
        Differ(true),
    ),
    probe("<div innerHTML={null}>{props.kid}</div>", &[], Differ(true)),
    // A folded number's text is JavaScript's, not computed here: a recorded miss.
    probe("<div innerHTML=\"\">{0}</div>", &[], Differ(true)),
    probe(
        "<div innerHTML=\"\" children={props.kid} />",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"\"><b>kid</b>{props.kid}</div>",
        &[],
        Differ(true),
    ),
    // #73: proven different contents, recovered: a value of text or plain markup, children
    // that print text, plain elements and nothing (`null`, booleans: `insert` leaves the
    // content alone), each outcome of a choice.
    probe(
        "<div innerHTML=\"x\">y</div>",
        &["conflict", "not-html"],
        Differ(true),
    ),
    probe(
        "<p innerHTML=\"x\">y</p>",
        &["conflict", "not-html"],
        Differ(true),
    ),
    probe(
        "<section innerHTML=\"x\"><b>y</b></section>",
        &["conflict", "not-html"],
        Differ(true),
    ),
    // Review of #73, blocker 2: not a `<pre>` (its leading newline), nor a number (its text):
    // recorded misses where they differ.
    probe("<pre innerHTML=\"x\">y</pre>", &["not-html"], Differ(true)),
    probe("<div innerHTML={7}>8</div>", &["not-html"], Differ(true)),
    probe(
        "<div innerHTML=\"<i>x</i>\"><b>x</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe("<div innerHTML={0}>{null}</div>", &[], Differ(true)),
    probe(
        "<div innerHTML={undefined}>{null}</div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\">{false}</div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\">{true}</div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML={c() ? \"<b>x</b>\" : null}><b>y</b></div>",
        &["conflict"],
        Differ(true),
    ),
    // The browser throws here (`insert`'s marker is gone with the template's children).
    probe(
        "<div innerHTML=\"<b>x</b>\">{null}<b>y</b></div>",
        &["conflict"],
        Differ(true),
    ),
    // Not proven: one outcome prints the children's markup; `undefined` is a binding; the
    // markup the browser throws on is the same.
    probe(
        "<div innerHTML={c() ? \"<b>y</b>\" : null}><b>y</b></div>",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\">{undefined}</div>",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>y</b>\">{null}<b>y</b></div>",
        &[],
        Differ(true),
    ),
    // Markup that is not exactly what the children write.
    probe(
        "<div innerHTML=\"<b>x</b>\"><b>y</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\"><b>x</b> </div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\" children={<b>x</b>} />",
        &[],
        Differ(true),
    ),
    // Review of #73, blocker 2: reported on 7b34d563, though all three trees agree. The parser
    // drops a `<pre>`'s leading newline; a `<select>` drops the tags its option holds; the
    // number's text is JavaScript's (`1000000000000000.2`); the ref writes the children's
    // markup.
    probe(
        "<pre innerHTML=\"<b>same</b>\">{\"\\n\"}<b>same</b></pre>",
        &[],
        Differ(false),
    ),
    probe(
        "<select><option innerHTML=\"same\"><span>same</span></option></select>",
        &["not-html"],
        Differ(false),
    ),
    probe(
        "<div innerHTML={1000000000000000.25}>1000000000000000.2</div>",
        &["not-html"],
        Differ(false),
    ),
    probe(
        "<div innerHTML={`${1000000000000000.25}`}>1000000000000000.2</div>",
        &["not-html"],
        Differ(false),
    ),
    probe(
        "<div innerHTML={`${1000000000000000.25}`}>1000000000000000.3</div>",
        &["conflict", "not-html"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<i>html</i>\" ref={(el) => { el.innerHTML = \"<b>kid</b>\"; }}><b>kid</b></div>",
        &[],
        Differ(false),
    ),
    // Genuine conflicts the narrower grammar drops (lost recall, by design).
    probe(
        "<div innerHTML=\"\"><b><i>child</i></b></div>",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<p>html</p>\"><b>child</b></div>",
        &[],
        Differ(true),
    ),
    // Agreeing contents (sol-pr20: no self-closing fix, the whitespace is no child here).
    probe("<div innerHTML=\"<b>x</b>\">\n</div>", &[], Differ(false)),
    probe(
        "<div innerHTML=\"<b>x</b>\">{/* c */}</div>",
        &[],
        Differ(false),
    ),
    probe("<div innerHTML=\"\">\n</div>", &[], Differ(false)),
    probe(
        "<div children={null} innerHTML=\"<b>kept</b>\" />",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML={false}><b>kid</b></div>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\" textContent=\"t\" />",
        &[],
        Differ(false),
    ),
    // sol-pr20-r2 7: the same markup as the children write.
    probe(
        "<div innerHTML=\"<b>x</b>\"><b>x</b></div>",
        &[],
        Differ(false),
    ),
    probe("<div innerHTML={H}><b>x</b></div>", &[], Differ(false)),
    probe(
        "<div innerHTML=\"hello\">hello</div>",
        &["not-html"],
        Differ(false),
    ),
    probe(
        "<p innerHTML=\"a <b>x</b> and <i>y</i> z\">a <b>x</b> and <i>y</i> z</p>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\">\n  <b>x</b>\n</div>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"<span></span>\"><span /></div>",
        &[],
        Differ(false),
    ),
    probe(
        "<ul innerHTML=\"<code>a</code><kbd>b</kbd>\"><code>a</code><kbd>b</kbd></ul>",
        &[],
        Differ(false),
    ),
    // `""` and `null` beside children that print nothing.
    probe("<div innerHTML=\"\">{\"\"}</div>", &[], Differ(false)),
    probe("<div innerHTML={null}>{\"\"}</div>", &[], Differ(false)),
    // #73: no longer reported where the contents agree but the facts did not prove it, and
    // wherever they are not proven to differ.
    probe("<div innerHTML=\"\">{null}</div>", &[], Differ(false)),
    probe("<div innerHTML=\"\">{undefined}</div>", &[], Differ(false)),
    probe("<div innerHTML=\"\">{false}</div>", &[], Differ(false)),
    probe("<div innerHTML=\"\">{true}</div>", &[], Differ(false)),
    probe("<div innerHTML=\"\">{[]}</div>", &[], Differ(false)),
    probe(
        "<div innerHTML=\"\">{c() && \"x\"}</div>",
        &[],
        Differ(false),
    ),
    probe("<div innerHTML=\"\" children={null} />", &[], Differ(false)),
    probe(
        "<div innerHTML=\"\" children={false} />",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML={c() ? \"\" : null}>{null}</div>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\"><b>x</b>{null}</div>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\"><b>{null}x</b></div>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"plain\">plain{null}</div>",
        &["not-html"],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"x\">{\"x\"}</div>",
        &["not-html"],
        Differ(false),
    ),
    probe("<div innerHTML={7}>7</div>", &["not-html"], Differ(false)),
    probe(
        "<div innerHTML={undefined}>undefined</div>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"<b><i>x</i></b>\"><b><i>x</i></b></div>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML='<b class=\"a\">x</b>'><b class=\"a\">x</b></div>",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"<b >x</b>\"><b>x</b></div>",
        &[],
        Differ(false),
    ),
    probe("<div innerHTML={H}>{H}</div>", &[], Differ(false)),
    probe(
        "<div innerHTML=\"<b>x</b>\" children=\"<b>x</b>\" />",
        &[],
        Differ(false),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\"><Box>k</Box></div>",
        &[],
        Differ(false),
    ),
    // Not the rule's: a client property is the client's alone, by design.
    probe(
        "<div innerHTML=\"<b>x</b>\" prop:innerHTML=\"<i>y</i>\" />",
        &[],
        Differ(true),
    ),
    // Not the rule's: the context decides where the parser puts the markup (why React's form
    // has no fix, sol-pr20-r2 2).
    probe("<table innerHTML={\"<p>moved</p>\"} />", &[], Differ(true)),
    probe("<img innerHTML={\"<b>x</b>\"} />", &[], Differ(true)),
    // ---- Not HTML ---------------------------------------------------------------------------
    probe("<p innerHTML=\"Hello\" />", &["not-html"], FixHolds),
    probe("<p innerHTML={5} />", &["not-html"], FixHolds),
    probe("<p innerHTML={-1.5} />", &["not-html"], FixHolds),
    probe(
        "<p class=\"c\" innerHTML={`plain text`} />",
        &["not-html"],
        FixHolds,
    ),
    probe("<span innerHTML=\"a > b\" />", &["not-html"], FixHolds),
    probe("<svg innerHTML=\"text\" />", &["not-html"], FixHolds),
    probe("<td innerHTML=\"cell\" />", &["not-html"], FixHolds),
    probe(
        "<p innerHTML={TEXT} />",
        &["not-html"],
        GateWithholds("innerHTML", "textContent"),
    ),
    probe(
        "<section><i /><p innerHTML=\"Hello\" /><Box><b /></Box></section>",
        &["not-html"],
        FixHolds,
    ),
    probe(
        "<p innerHTML=\"a &amp; b\" />",
        &[],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    probe(
        "<p innerHTML=\"\" />",
        &[],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    probe(
        "<p innerHTML={0} />",
        &[],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    probe(
        "<p innerHTML={\"a\\r\\nb\"} />",
        &[],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    probe(
        "<table innerHTML=\"x\" />",
        &[],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    // Reported, no fix: another content writer (its rename would change what renders).
    probe(
        "<p innerHTML=\"Hello\" children={props.kid} />",
        &["not-html"],
        RefusedFixDiffers("innerHTML=\"Hello\"", "textContent=\"Hello\""),
    ),
    // sol-pr20-r2 4: a ref that sees which property is set. On the element, its value written
    // in an effect (after the ref ran); on an ancestor and on a sibling, whose refs run before
    // even a constant is written.
    probe(
        "<div innerHTML={c() ? \"x\" : \"x\"} ref={spy} />",
        &["not-html"],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    probe(
        "<section ref={spyChild}><div innerHTML=\"x\" /></section>",
        &["not-html"],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    probe(
        "<section ref={spyChild}><div innerHTML={c() ? \"x\" : \"x\"} /></section>",
        &["not-html"],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    probe(
        "<section><i ref={spyNext} /><div innerHTML=\"x\" /></section>",
        &["not-html"],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    probe(
        "<section {...{ ref: spyChild }}><div innerHTML=\"x\" /></section>",
        &["not-html"],
        RefusedFixDiffers("innerHTML", "textContent"),
    ),
    // ---- React's form: the attribute, never fixed ---------------------------------------------
    probe(
        "<div dangerouslySetInnerHTML={{ __html: \"<b>x</b>\" }} />",
        &["react"],
        Attribute,
    ),
    probe(
        "<div dangerouslySetInnerHTML={{ __html: H }} />",
        &["react"],
        Attribute,
    ),
    probe(
        "<table dangerouslySetInnerHTML={{ __html: \"<p>moved</p>\" }} />",
        &["react"],
        Attribute,
    ),
    probe(
        "<img dangerouslySetInnerHTML={{ __html: \"<b>x</b>\" }} />",
        &["react"],
        Attribute,
    ),
    probe(
        "<div dangerouslySetInnerHTML={{ __html: props.html }} />",
        &["react"],
        Payload(false),
    ),
];

const PRELUDE: &str = r#"import { createSignal } from "solid-js";
// A `let`: input from outside. A `const` literal passed to `Inner` (unexported, rendered
// only by its tag) is the module's own text (ruling P's forwarded prop), never input.
let PWN = '<img id="pwn">';
const [c] = createSignal(false);
const H = "<b>x</b>";
const TEXT = "plain";
const ICONS = { home: "<svg></svg>", away: "<i></i>" };
const DEEP = { nested: { away: "<i>away</i>" } };
const ICONS_W = { home: "<svg></svg>" };
const NESTED = { home: "<svg></svg>", inner: { on: true }, list: ["<i>0</i>", { x: 1 }] };
const WITH_FN = { label: "<i>label</i>", f() { return 1; } };
const keep = (o) => o;
const KEPT = { home: "<svg></svg>" };
keep(KEPT);
export const SHARED = { home: "<svg></svg>" };
const taint = (o, html) => { o.home = html; };
export const EXPORTED_W = { body: "<b>initial</b>" };
const LATE_EXPORT = { body: "<b>initial</b>" };
export { LATE_EXPORT };
const ASSIGNED = { body: "<b>initial</b>" };
export const EXPORTED_A = { body: "<b>initial</b>" };
export const SHARED_INNER = { inner: { html: "<b>initial</b>" } };
const sharedMember = SHARED_INNER.inner;
const NUMERIC = { 1000000000000000.25: { html: "<b>initial</b>" } };
const numericMember = NUMERIC["1000000000000000.2"];
const NUMERIC_S = { "1000000000000000.2": { html: "<b>initial</b>" } };
const numericStringMember = NUMERIC_S[1000000000000000.25];
const TAINTED = { home: "<svg></svg>" };
taint(TAINTED, PWN);
const write = (html) => { ICONS_W.home = "" + html; };
write(PWN);
let mutable = "<b>m</b>";
const setMutable = (html) => { mutable = html; };
setMutable(PWN);
const sanitize = (html) => html;
const grab = () => {};
const Box = (props) => props.children;
/** @type {"<i>x</i>"} */
const documented = mutable;
"#;

/// A ref that sees which property writes the content: on the element, its first child, its
/// next sibling. Only in the probes that use one: it redefines `innerHTML` (fact F4), so the
/// fix-offer gate withholds every fix in its module (#232 part A).
const SPIES: &str = r#"const observe = (el) => Object.defineProperty(el, "innerHTML", { set() { el.append("ref-observed"); } });
const spy = (el) => observe(el);
const spyChild = (el) => observe(el.firstChild);
const spyNext = (el) => observe(el.nextSibling);
"#;

/// The typed probes' own prelude: outside text under a literal type, every way.
const TYPED_PRELUDE: &str = r#"const input: any = mutable;
const trusted: "<i>trusted</i>" = input;
function read(): "<i>trusted</i>" { return mutable as any; }
const cast = <T,>(value: unknown) => value as T;
function pick(key: "a"): "<i>a</i>";
function pick(key: string): string;
function pick(key: string): string { return mutable; }
let narrowed: "<i>x</i>" = input;
const shaped: { html: "<i>x</i>" } = { html: input };
enum Markup { A = "<i>x</i>" }
const member: Markup = input;
"#;

/// A string one byte past what the constants hold (`solid_semantic::values::MAX_TEXT`).
fn long() -> String {
    format!(
        "const LONG = \"{}\";\n",
        "<u>a</u>".repeat(solid_semantic::values::MAX_TEXT / 8 + 1)
    )
}

fn source(probe: &Probe) -> String {
    let (pragma, prelude) = if probe.ts {
        ("// @ts-nocheck\n", TYPED_PRELUDE)
    } else {
        ("", "")
    };
    let spies = if probe.jsx.contains("spy") { SPIES } else { "" };
    format!(
        "{pragma}{PRELUDE}{spies}{}{prelude}const Inner = (props) => {};\nexport const App = () => <Inner html={{PWN}} kid=\"<i>k</i>\" show={{PWN}} key=\"home\" index={{0}} />;\n",
        long(),
        probe.jsx
    )
}

/// The rule on `source`, as a `.jsx` no TypeScript program checks (or a `.tsx` whose pragma
/// says so), compiled for the DOM.
fn rule(source: &str, ts: bool) -> Vec<Diagnostic> {
    rule_in(source, ts, false)
}

/// [`rule`], in a client-only build when `client_only` (no hydration, no server render).
fn rule_in(source: &str, ts: bool, client_only: bool) -> Vec<Diagnostic> {
    rule_with(source, ts, client_only, false)
}

/// [`rule_in`], the host attesting the native `@solidjs/compiler` 2.0.3 when `native`
/// (`RenderConfig::native_compiler`).
fn rule_with(source: &str, ts: bool, client_only: bool, native: bool) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let dialect = if ts {
        SourceType::tsx()
    } else {
        SourceType::jsx()
    };
    let module = solid_syntax::parse_source(&allocator, source, dialect).unwrap();
    // A compile's own options: the marker and built-ins the analysis reads are attested (M4).
    let defaults = AnalysisOptions::default();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        static_marker: Known::Known(defaults.static_marker.to_owned()),
        built_ins: Known::Known(defaults.built_ins.to_vec()),
        hydratable: if client_only {
            Known::Known(false)
        } else {
            Known::Unknown
        },
        server_render: if client_only {
            Known::Known(false)
        } else {
            Known::Unknown
        },
        native_compiler: if native {
            Known::Known(true)
        } else {
            Known::Unknown
        },
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            programs: if ts {
                TypeScope::Unknown
            } else {
                TypeScope::Unchecked
            },
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/no-innerhtml").unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    )
}

fn kind(message: &str) -> &'static str {
    if message.starts_with("The innerHTML attribute is dangerous") {
        "dangerous"
    } else if message.starts_with("The innerHTML attribute should not be used")
        && message.ends_with("which never show.")
    {
        "overwritten"
    } else if message.starts_with("The innerHTML attribute should not be used") {
        "conflict"
    } else if message.starts_with("The string passed to innerHTML") {
        "not-html"
    } else {
        "react"
    }
}

/// The lines of the run whose name starts with `run` (and ends with `suffix`).
fn line<'l>(logs: &'l serde_json::Value, run: &str, suffix: &str, prefix: &str) -> Option<&'l str> {
    let (_, lines) = logs
        .as_object()?
        .iter()
        .find(|(name, _)| name.starts_with(run) && name.ends_with(suffix))?;
    lines
        .as_array()?
        .iter()
        .filter_map(|line| line.as_str())
        .find_map(|line| line.strip_prefix(prefix))
}

/// What the runs leave: the client's DOM at mount, the server's markup (plain and hydratable,
/// its hydration keys dropped), and the hydrated DOM.
#[derive(Debug)]
struct Seen {
    dom: String,
    ssr: String,
    ssr_hydratable: String,
    hydrated: String,
}

fn without_keys(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(" _hk=\"") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 6..];
        rest = &after[after.find('"').map_or(after.len(), |end| end + 1)..];
    }
    out.push_str(rest);
    out
}

fn seen(result: &CaseResult) -> Seen {
    assert!(!result.crashed(), "{:?}", result.crash);
    let logs = result.logs.as_ref().expect("the logs");
    let get = |run: &str, suffix: &str, prefix: &str| {
        without_keys(
            line(logs, run, suffix, prefix)
                .unwrap_or_else(|| panic!("no {run} {prefix}: {logs:#}")),
        )
    };
    Seen {
        dom: get("client a:dom", "", "dom mount: "),
        ssr: get("server a:ssr #", "", "html "),
        ssr_hydratable: get("server a:ssrH", "", "html "),
        hydrated: get("hydrate a:domH", "#7", "dom hydrated: "),
    }
}

fn input(name: &str, source: &str, ts: bool) -> Input {
    let extension = if ts { "tsx" } else { "jsx" };
    Input {
        path: format!("no-innerhtml/{name}.{extension}").into(),
        filename: format!("{name}.{extension}"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    }
}

/// `source` (side A) against `other` (side B), as one case.
fn pair(name: &str, source: &str, other: &str, ts: bool) -> CaseInput {
    let mut case = CaseInput::single(input(name, source, ts));
    case.variants = Some([[None, None], [Some(input(name, other, ts)), None]]);
    case
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_rule_agrees_with_the_runtime() {
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let mut failures = Vec::new();
    // The probes as written.
    let mut singles: Vec<(usize, String)> = Vec::new();
    // The pairs: (probe, as written, other, whether they must differ).
    let mut pairs: Vec<(usize, String, String, bool)> = Vec::new();
    for (index, probe) in PROBES.iter().enumerate() {
        let source = source(probe);
        let found = rule(&source, probe.ts);
        let mut kinds: Vec<&str> = found.iter().map(|d| kind(&d.message)).collect();
        let mut expected = probe.kinds.to_vec();
        kinds.sort_unstable();
        expected.sort_unstable();
        if kinds != expected {
            failures.push(format!(
                "{}: the rule reports {kinds:?}, the probe says {:?}",
                probe.jsx, probe.kinds
            ));
        }
        let fix = found
            .iter()
            .find_map(|diagnostic| diagnostic.suggestions.first())
            .map(|fix| fix.apply(&source));
        match probe.expect {
            FixHolds => match fix {
                Some(fixed) => pairs.push((index, source.clone(), fixed, false)),
                None => failures.push(format!("{}: no fix", probe.jsx)),
            },
            RefusedFixDiffers(from, to) => {
                if fix.is_some() {
                    failures.push(format!("{}: a fix the probe says is refused", probe.jsx));
                }
                // In `Inner`'s JSX, not the prelude.
                let at = source.rfind(probe.jsx).expect("the probe's JSX");
                let by_hand = format!("{}{}", &source[..at], source[at..].replacen(from, to, 1));
                assert_ne!(by_hand, source);
                pairs.push((index, source.clone(), by_hand, true));
            }
            GateWithholds(from, to) => {
                if fix.is_some() {
                    failures.push(format!("{}: a fix the gate withholds", probe.jsx));
                }
                let at = source.rfind(probe.jsx).expect("the probe's JSX");
                let by_hand = format!("{}{}", &source[..at], source[at..].replacen(from, to, 1));
                assert_ne!(by_hand, source);
                pairs.push((index, source.clone(), by_hand, false));
            }
            Payload(_) | ClientPayload | Differ(_) | Attribute => {
                if fix.is_some() {
                    failures.push(format!("{}: an unexpected fix", probe.jsx));
                }
            }
        }
        singles.push((index, source));
    }
    let cases: Vec<CaseInput> = singles
        .iter()
        .enumerate()
        .map(|(at, (index, source))| {
            CaseInput::single(input(&format!("probe-{at}"), source, PROBES[*index].ts))
        })
        .collect();
    let mut checked = 0usize;
    for ((index, _), result) in singles.iter().zip(run(&cases, &config)) {
        let probe = &PROBES[*index];
        if result
            .logs
            .as_ref()
            .and_then(|logs| logs.as_object())
            .is_none_or(|logs| logs.is_empty())
        {
            failures.push(format!("{}: no run: {result:?}", probe.jsx));
            continue;
        }
        let seen = seen(&result);
        let runs = [&seen.dom, &seen.ssr, &seen.ssr_hydratable, &seen.hydrated];
        let reaches = runs.map(|run| run.contains("id=\"pwn\""));
        match probe.expect {
            Payload(reached) => {
                if reaches == [reached; 4] {
                    checked += 1;
                } else {
                    failures.push(format!(
                        "{}: the payload reaches the DOM, SSR, hydratable SSR, hydration: {reaches:?}, the probe says {reached} everywhere: {seen:?}",
                        probe.jsx
                    ));
                }
            }
            ClientPayload => {
                if reaches == [true, false, false, true] {
                    checked += 1;
                } else {
                    failures.push(format!(
                        "{}: the payload reaches {reaches:?}, the probe says the DOMs only: {seen:?}",
                        probe.jsx
                    ));
                }
            }
            Differ(differ) => {
                // The server's markup and what a hydrating client keeps, against the DOM.
                if (seen.dom != seen.ssr || seen.dom != seen.hydrated) == differ {
                    checked += 1;
                } else {
                    failures.push(format!("{}: the DOM and the server's markup differ: {}, the probe says {differ}: {seen:?}", probe.jsx, !differ));
                }
            }
            Attribute => {
                if runs
                    .iter()
                    .all(|run| run.contains("dangerouslysetinnerhtml=\"[object Object]\""))
                {
                    checked += 1;
                } else {
                    failures.push(format!(
                        "{}: not the attribute everywhere: {seen:?}",
                        probe.jsx
                    ));
                }
            }
            FixHolds | RefusedFixDiffers(..) | GateWithholds(..) => {}
        }
    }
    let cases: Vec<CaseInput> = pairs
        .iter()
        .enumerate()
        .map(|(at, (index, source, other, _))| {
            pair(&format!("pair-{at}"), source, other, PROBES[*index].ts)
        })
        .collect();
    for ((index, _, other, differ), result) in pairs.iter().zip(run(&cases, &config)) {
        let probe = &PROBES[*index];
        assert!(!result.crashed(), "{}: {:?}", probe.jsx, result.crash);
        if result.differences.is_empty() != *differ {
            checked += 1;
        } else {
            failures.push(format!(
                "{} against {:?}: differences {:#?}, the probe says they {}",
                probe.jsx,
                &other[other.rfind("const Inner").unwrap_or(0)..],
                result.differences,
                if *differ { "differ" } else { "agree" }
            ));
        }
    }
    eprintln!(
        "no-innerhtml: {checked} observations held, {} probes, {} pairs",
        PROBES.len(),
        pairs.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #263, ruling M: each dead form of the rule's checklist (`CheckCx::dead`) holding each of the
/// sinks, beside a twin a token apart. The sink is `id="sink"`; for each probe, the kinds the
/// rule reports (`[dangerous, prop: dangerous, conflict, not-html, react]`) and whether the
/// sink is built in the fresh DOM and in the server's markup (plain and hydratable): never
/// where the facts say that build never builds it, always where its twin runs.
const DEAD_SINKS: [(&str, &str); 5] = [
    ("dangerous", "<div id=\"sink\" innerHTML={props.html} />"),
    (
        "dangerous",
        "<div id=\"sink\" prop:innerHTML={props.html} />",
    ),
    (
        "conflict",
        "<div id=\"sink\" innerHTML=\"<b>x</b>\"><i>kid</i></div>",
    ),
    ("not-html", "<div id=\"sink\" innerHTML=\"plain\" />"),
    (
        "react",
        "<div id=\"sink\" dangerouslySetInnerHTML={{ __html: H }} />",
    ),
];

/// (`Inner`'s body with `SINK`, the kinds reported, built in the DOM, built on the server).
const DEAD_FORMS: &[(&str, [bool; 5], bool, bool)] = &[
    // #355, a native element's `children` attribute it does not render: dropped unevaluated.
    (
        "<main children={SINK}>real</main>",
        [false; 5],
        false,
        false,
    ),
    ("<main children={SINK} />", [true; 5], true, true),
    (
        "<main children={SINK} children={null} />",
        [false; 5],
        false,
        false,
    ),
    (
        "<main children={null} children={SINK} />",
        [true; 5],
        true,
        true,
    ),
    (
        "<main children={(void 0, SINK)}>real</main>",
        [false; 5],
        false,
        false,
    ),
    // A component's `ref` that is no ref target: dropped unevaluated by every build.
    (
        "{ const W = () => <i />; return <W ref={SINK} />; }",
        [false; 5],
        false,
        false,
    ),
    (
        "{ const W = () => <i />; return <W ref={(0, SINK)} />; }",
        [false; 5],
        false,
        false,
    ),
    // S1, a dead path.
    (
        "{ let v = \"none\"; if (false) v = SINK; return <main>{v}</main>; }",
        [false; 5],
        false,
        false,
    ),
    (
        "{ let v = \"none\"; if (true) v = SINK; return <main>{v}</main>; }",
        [true; 5],
        true,
        true,
    ),
    // D1, Solid's control flow with a literal condition.
    (
        "<main><Show when={false}>SINK</Show></main>",
        [false; 5],
        false,
        false,
    ),
    (
        "<main><Show when={true}>SINK</Show></main>",
        [true; 5],
        true,
        true,
    ),
    // D2, after a certain throw.
    (
        "{ let v = \"none\"; const f = () => { null.x; v = SINK; }; try { f(); } catch {} return <main>{v}</main>; }",
        [false; 5],
        false,
        false,
    ),
    (
        "{ let v = \"none\"; const f = () => { void null; v = SINK; }; try { f(); } catch {} return <main>{v}</main>; }",
        [true; 5],
        true,
        true,
    ),
    // S3 and D0, a function never called.
    (
        "{ function unused() { return SINK; } return <main />; }",
        [false; 5],
        false,
        false,
    ),
    (
        "{ function used() { return SINK; } return <main>{used()}</main>; }",
        [true; 5],
        true,
        true,
    ),
    // D3, a slot a local component never reads.
    (
        "{ const W = (p) => <p />; return <main><W>SINK</W></main>; }",
        [false; 5],
        false,
        false,
    ),
    (
        "{ const W = (p) => <p>{p.children}</p>; return <main><W>SINK</W></main>; }",
        [true; 5],
        true,
        true,
    ),
    // Never built by the client: only the conflict and `prop:innerHTML` (the browser's
    // writes) are silent.
    (
        "{ let v = \"none\"; if (isServer) v = SINK; return <main>{v}</main>; }",
        [true, false, false, true, true],
        false,
        true,
    ),
    (
        "{ let v = \"none\"; if (!isServer) v = SINK; return <main>{v}</main>; }",
        [true; 5],
        true,
        false,
    ),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dead_forms_never_build_the_sink() {
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let mut failures = Vec::new();
    let mut probes = Vec::new();
    for (form, kinds, dom, server) in DEAD_FORMS {
        for ((kind_name, sink), reported) in DEAD_SINKS.iter().zip(kinds) {
            let body = form.replace("SINK", sink);
            let source = format!(
                "import {{ Show }} from \"solid-js\";\nimport {{ isServer }} from \"@solidjs/web\";\nlet PWN = '<img id=\"pwn\">';\nconst H = \"<b>x</b>\";\nconst Inner = (props) => {body};\nexport const App = () => <Inner html={{PWN}} />;\n"
            );
            let found: Vec<&str> = rule(&source, false)
                .iter()
                .map(|diagnostic| kind(&diagnostic.message))
                .collect();
            let expected: &[&str] = if *reported { &[*kind_name] } else { &[] };
            if found != expected {
                failures.push(format!(
                    "{body}: the rule reports {found:?}, the probe says {expected:?}"
                ));
            }
            probes.push((body, source, *dom, *server));
        }
    }
    let cases: Vec<CaseInput> = probes
        .iter()
        .enumerate()
        .map(|(at, (_, source, ..))| CaseInput::single(input(&format!("dead-{at}"), source, false)))
        .collect();
    for ((body, _, dom, server), result) in probes.iter().zip(run(&cases, &config)) {
        let seen = seen(&result);
        let built = |run: &str| run.contains("id=\"sink\"");
        let runs = [
            built(&seen.dom),
            built(&seen.ssr),
            built(&seen.ssr_hydratable),
        ];
        if runs != [*dom, *server, *server] {
            failures.push(format!(
                "{body}: the sink is built in the DOM, SSR, hydratable SSR: {runs:?}, the probe says {:?}: {seen:?}",
                [*dom, *server, *server]
            ));
        }
    }
    eprintln!("no-innerhtml dead forms: {} probes", probes.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Ruling P: what the runtime leaves at a module-closed sink, and at each escape twin.
#[derive(Clone, Copy, Debug)]
enum Closed {
    /// In every snapshot of every run (the client's mount, after its clicks and ticks, the
    /// server's markup plain and hydratable, the hydrated DOM and after its clicks), the sink
    /// holds one of these markups: the module's own literals.
    Literal(&'static [&'static str]),
    /// The payload reaches the sink in some snapshot.
    Payload,
    /// The sink holds something else than the module's literals in some snapshot (not markup
    /// an attacker chose: the value of an escape twin the ruling reports though it is no input).
    Other(&'static [&'static str]),
}

/// (the module after the prelude, the rule reports `dangerous`, what the runs leave at
/// `id="sink"`). Every write runs in a click handler (the harness clicks every element) or at
/// load; `PWN`, a `let` holding the payload, stands for input from outside (the rule calls a
/// `let` dynamic).
const CLOSED_PROBES: &[(&str, bool, Closed)] = &[
    // A signal: seed and every write a literal, the setter only ever called.
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div id=\"sink\" onClick={() => setHtml(\"<i>b</i>\")} innerHTML={html()} />;",
        false,
        Closed::Literal(&["<b>\"a\"</b>", "<i>\"b\"</i>"]),
    ),
    (
        "const [html] = createSignal(\"<b>a</b>\");\nexport const App = () => <div id=\"sink\" innerHTML={html()} />;",
        false,
        Closed::Literal(&["<b>\"a\"</b>"]),
    ),
    (
        "const [count, setCount] = createSignal(0);\nexport const App = () => <div id=\"sink\" onClick={() => setCount(1)} innerHTML={`<b>${count()}</b>`} />;",
        false,
        Closed::Literal(&["<b>\"0\"</b>", "<b>\"1\"</b>"]),
    ),
    // M9: a signal seeded and written with primitives the constants know (`const`s, a
    // template and a conditional of them); the twins a token away: a `const` bound to an
    // updater, a `let`, a template with the payload in it.
    (
        "const A = \"<b>a</b>\";\nconst B = `<i>${A}</i>`;\nconst [html, setHtml] = createSignal(A);\nexport const App = () => <div id=\"sink\" onClick={() => setHtml(html() === A ? B : A)} innerHTML={html()} />;",
        false,
        Closed::Literal(&["<b>\"a\"</b>", "<i><b>\"a\"</b></i>"]),
    ),
    (
        "const A = \"<b>a</b>\";\nconst UPDATE = () => PWN;\nconst [html, setHtml] = createSignal(A);\nexport const App = () => <div id=\"sink\" onClick={() => setHtml(UPDATE)} innerHTML={html()} />;",
        true,
        Closed::Payload,
    ),
    (
        "const A = \"<b>a</b>\";\nconst [html, setHtml] = createSignal(A);\nexport const App = () => <div id=\"sink\" onClick={() => setHtml(`${A}${PWN}`)} innerHTML={html()} />;",
        true,
        Closed::Payload,
    ),
    (
        "const [html] = createSignal(PWN);\nexport const App = () => <div id=\"sink\" innerHTML={html()} />;",
        true,
        Closed::Payload,
    ),
    // A store with no setter, read at a key of its literal.
    (
        "const [store] = createStore({ html: \"<b>s</b>\", n: 1 });\nexport const App = () => <div id=\"sink\" innerHTML={store.html} />;",
        false,
        Closed::Literal(&["<b>\"s\"</b>"]),
    ),
    // M9: a setterless store whose literal holds a `const` (in shorthand); the twin a token
    // away holds the `let`.
    (
        "const A = \"<b>s</b>\";\nconst [store] = createStore({ A, n: 1 });\nexport const App = () => <div id=\"sink\" innerHTML={store.A} />;",
        false,
        Closed::Literal(&["<b>\"s\"</b>"]),
    ),
    (
        "const A = \"<b>s</b>\";\nconst [store] = createStore({ A: PWN, n: 1 });\nexport const App = () => <div id=\"sink\" innerHTML={store.A} />;",
        true,
        Closed::Payload,
    ),
    // A local function whose every return is a literal.
    (
        "const pick = (key) => { if (key === \"a\") return \"<b>a</b>\"; return `<i>b</i>`; };\nexport const App = () => <div id=\"sink\" innerHTML={pick(PWN)} />;",
        false,
        Closed::Literal(&["<i>\"b\"</i>"]),
    ),
    // M9: a closed function returning a closed signal's read or the constants' text; the twin
    // a token away returns its parameter.
    (
        "const A = \"<b>a</b>\";\nconst [html, setHtml] = createSignal(A);\nconst pick = (key) => key === PWN ? html() : `<i>${A}</i>`;\nexport const App = () => <div id=\"sink\" onClick={() => setHtml(\"<u>c</u>\")} innerHTML={pick(PWN)} />;",
        false,
        Closed::Literal(&["<b>\"a\"</b>", "<u>\"c\"</u>"]),
    ),
    (
        "const A = \"<b>a</b>\";\nconst [html, setHtml] = createSignal(A);\nconst pick = (key) => key === PWN ? key : `<i>${A}</i>`;\nexport const App = () => <div id=\"sink\" onClick={() => setHtml(\"<u>c</u>\")} innerHTML={pick(PWN)} />;",
        true,
        Closed::Payload,
    ),
    // A forwarded prop every tag gives a literal or a closed signal.
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nfunction Html(props) { return <div id=\"sink\" innerHTML={props.content} />; }\nexport const App = () => <main onClick={() => setHtml(\"<i>b</i>\")}><Html content={html()} /></main>;",
        false,
        Closed::Literal(&["<b>\"a\"</b>", "<i>\"b\"</i>"]),
    ),
    (
        "function Html(props) { return <div id=\"sink\" innerHTML={props.content} />; }\nexport const App = () => <Html content=\"<b>x</b>\" />;",
        false,
        Closed::Literal(&["<b>\"x\"</b>"]),
    ),
    // M9: a prop forwarded through two components; the twin a token away gives the payload.
    (
        "function Html(props) { return <div id=\"sink\" innerHTML={props.content} />; }\nfunction Card(props) { return <section><Html content={props.body} /></section>; }\nexport const App = () => <Card body=\"<b>x</b>\" />;",
        false,
        Closed::Literal(&["<b>\"x\"</b>"]),
    ),
    (
        "function Html(props) { return <div id=\"sink\" innerHTML={props.content} />; }\nfunction Card(props) { return <section><Html content={props.body} /></section>; }\nexport const App = () => <Card body={PWN} />;",
        true,
        Closed::Payload,
    ),
    // The escape twins: the setter escapes (a prop, an alias, `.call`, the tuple held whole).
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nconst Editor = (p) => <button onClick={() => p.onChange(PWN)} />;\nexport const App = () => <main><Editor onChange={setHtml} /><div id=\"sink\" innerHTML={html()} /></main>;",
        true,
        Closed::Payload,
    ),
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nconst set = setHtml;\nexport const App = () => <div id=\"sink\" onClick={() => set(PWN)} innerHTML={html()} />;",
        true,
        Closed::Payload,
    ),
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div id=\"sink\" onClick={() => setHtml.call(null, PWN)} innerHTML={html()} />;",
        true,
        Closed::Payload,
    ),
    (
        "const pair = createSignal(\"<b>a</b>\");\npair[1](PWN);\nexport const App = () => <div id=\"sink\" innerHTML={pair[0]()} />;",
        true,
        Closed::Payload,
    ),
    // A write of anything but a literal; an updater.
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div id=\"sink\" onClick={() => setHtml(PWN)} innerHTML={html()} />;",
        true,
        Closed::Payload,
    ),
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div id=\"sink\" onClick={() => setHtml((p) => p + PWN)} innerHTML={html()} />;",
        true,
        Closed::Payload,
    ),
    // The ruling reports every updater, even one returning a literal: the runtime stays
    // literal (a kept report, not an input).
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div id=\"sink\" onClick={() => setHtml(() => \"<i>b</i>\")} innerHTML={html()} />;",
        true,
        Closed::Literal(&["<b>\"a\"</b>", "<i>\"b\"</i>"]),
    ),
    // `ref={setHtml}`: the element itself is written.
    (
        "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <main><i ref={setHtml} /><div id=\"sink\" innerHTML={html()} /></main>;",
        true,
        Closed::Other(&["<b>\"a\"</b>"]),
    ),
    // The function form (derived from a prop).
    (
        "const Inner = (props) => { const [html] = createSignal(() => props.html); return <div id=\"sink\" innerHTML={html()} />; };\nexport const App = () => <Inner html={PWN} />;",
        true,
        Closed::Payload,
    ),
    // A store whose setter is bound, whose raw object is shared, or which is re-wrapped
    // (Solid 2.0.4 exports no `unwrap`: `snapshot` is its raw read).
    (
        "const [store, setStore] = createStore({ html: \"<b>s</b>\" });\nexport const App = () => <div id=\"sink\" onClick={() => setStore((s) => { s.html = PWN; })} innerHTML={store.html} />;",
        true,
        Closed::Payload,
    ),
    (
        "const [store] = createStore({ html: \"<b>s</b>\" });\nsnapshot(store).html = PWN;\nexport const App = () => <div id=\"sink\" innerHTML={store.html} />;",
        true,
        Closed::Payload,
    ),
    (
        "const [store] = createStore({ html: \"<b>s</b>\" });\nconst [again, setAgain] = createStore(store);\nsetAgain((s) => { s.html = PWN; });\nexport const App = () => <div id=\"sink\" innerHTML={store.html} />;",
        true,
        Closed::Payload,
    ),
    // A literal with a getter, a value from a prop, a prototype, a spread. (A key the literal
    // does not hold reads `Object.prototype`, which the harness's shared realm cannot pollute:
    // the rule's own test holds that twin.)
    (
        "const Inner = (props) => { const [store] = createStore({ get html() { return props.html; } }); return <div id=\"sink\" innerHTML={store.html} />; };\nexport const App = () => <Inner html={PWN} />;",
        true,
        Closed::Payload,
    ),
    (
        "const Inner = (props) => { const [store] = createStore({ html: props.html }); return <div id=\"sink\" innerHTML={store.html} />; };\nexport const App = () => <Inner html={PWN} />;",
        true,
        Closed::Payload,
    ),
    (
        "const Inner = (props) => { const [store] = createStore({ __proto__: { html: props.html } }); return <div id=\"sink\" innerHTML={store.html} />; };\nexport const App = () => <Inner html={PWN} />;",
        true,
        Closed::Payload,
    ),
    (
        "const Inner = (props) => { const [store] = createStore({ ...props.extra }); return <div id=\"sink\" innerHTML={store.html} />; };\nexport const App = () => <Inner extra={{ html: PWN }} />;",
        true,
        Closed::Payload,
    ),
    // A function returning anything but a literal, or written.
    (
        "const pick = (value) => { if (value === \"a\") return \"<b>a</b>\"; return value; };\nexport const App = () => <div id=\"sink\" innerHTML={pick(PWN)} />;",
        true,
        Closed::Payload,
    ),
    (
        "function pick() { return \"<b>a</b>\"; }\npick = () => PWN;\nexport const App = () => <div id=\"sink\" innerHTML={pick()} />;",
        true,
        Closed::Payload,
    ),
    // `async`: not markup, but not the literal (a kept report).
    (
        "const pick = async () => \"<b>a</b>\";\nexport const App = () => <div id=\"sink\" innerHTML={pick()} />;",
        true,
        Closed::Other(&["<b>\"a\"</b>"]),
    ),
    // A forwarded prop given as a value, a site with a spread or another value, a direct call.
    (
        "function Html(props) { return <div id=\"sink\" innerHTML={props.content} />; }\nexport const App = () => <main><Html content=\"<b>x</b>\" /><Dynamic component={Html} content={PWN} /></main>;",
        true,
        Closed::Payload,
    ),
    (
        "function Html(props) { return <div id=\"sink\" innerHTML={props.content} />; }\nconst Outer = (props) => <Html content=\"<b>x</b>\" {...props} />;\nexport const App = () => <Outer content={PWN} />;",
        true,
        Closed::Payload,
    ),
    (
        "function Html(props) { return <div id=\"sink\" innerHTML={props.content} />; }\nexport const App = () => <main><Html content=\"<b>x</b>\" /><Html content={PWN} /></main>;",
        true,
        Closed::Payload,
    ),
    (
        "function Html(props) { return <div id=\"sink\" innerHTML={props.content} />; }\nexport const App = () => <main><Html content=\"<b>x</b>\" />{Html({ content: PWN })}</main>;",
        true,
        Closed::Payload,
    ),
];

/// The sink's content in each `dom …` snapshot and server markup of a run's logs: the text
/// between `id="sink">` and the next `</div>` (no probe's literal holds a `div`).
fn sinks(logs: &serde_json::Value) -> Vec<String> {
    let mut found = Vec::new();
    let Some(runs) = logs.as_object() else {
        return found;
    };
    for (name, lines) in runs {
        for line in lines
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l.as_str())
        {
            let observed = (line.starts_with("dom ") && !line.starts_with("dom disposed"))
                || (name.starts_with("server") && line.starts_with("html "));
            if !observed {
                continue;
            }
            let line = without_keys(line);
            let mut rest = line.as_str();
            while let Some(at) = rest.find("id=\"sink\">") {
                let after = &rest[at + "id=\"sink\">".len()..];
                let end = after.find("</div>").unwrap_or(after.len());
                found.push(format!("{name}: {}", &after[..end]));
                rest = &after[end..];
            }
        }
    }
    found
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn module_closed_literals() {
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let mut failures = Vec::new();
    let sources: Vec<String> = CLOSED_PROBES
        .iter()
        .map(|(body, ..)| {
            format!(
                "import {{ createSignal, createStore, snapshot }} from \"solid-js\";\nimport {{ Dynamic }} from \"@solidjs/web\";\nlet PWN = '<img id=\"pwn\">';\n{body}\n"
            )
        })
        .collect();
    for ((body, reported, _), source) in CLOSED_PROBES.iter().zip(&sources) {
        let found: Vec<&str> = rule(source, false)
            .iter()
            .map(|diagnostic| kind(&diagnostic.message))
            .collect();
        let expected: &[&str] = if *reported { &["dangerous"] } else { &[] };
        if found != expected {
            failures.push(format!(
                "{body}: the rule reports {found:?}, the probe says {expected:?}"
            ));
        }
    }
    let cases: Vec<CaseInput> = sources
        .iter()
        .enumerate()
        .map(|(at, source)| CaseInput::single(input(&format!("closed-{at}"), source, false)))
        .collect();
    for ((body, _, expect), result) in CLOSED_PROBES.iter().zip(run(&cases, &config)) {
        if result.crashed() {
            failures.push(format!("{body}: crashed: {:?}", result.crash));
            continue;
        }
        let logs = result.logs.as_ref().expect("the logs");
        let seen = sinks(logs);
        // Each snapshot's content, without its run's name.
        let contents: Vec<&str> = seen
            .iter()
            .map(|one| {
                one.split_once(": ")
                    .map_or(one.as_str(), |(_, content)| content)
            })
            .collect();
        let payload = contents
            .iter()
            .any(|content| content.contains("id=\"pwn\""));
        let held = match expect {
            Closed::Literal(allowed) => {
                // Every run seen: the client, the server (plain and hydratable), hydration.
                let runs = ["client", "server a:ssr #", "server a:ssrH", "hydrate"]
                    .iter()
                    .all(|run| seen.iter().any(|one| one.starts_with(run)));
                runs && !payload && contents.iter().all(|content| allowed.contains(content))
            }
            Closed::Payload => payload,
            Closed::Other(allowed) => {
                !payload && contents.iter().any(|content| !allowed.contains(content))
            }
        };
        if !held {
            failures.push(format!(
                "{body}: the probe says {expect:?}, the runs leave {seen:#?}"
            ));
        }
    }
    eprintln!("no-innerhtml module-closed: {} probes", CLOSED_PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// #316: the declaration check accounts for sloppy bundles even though the payload lands
/// in each of these native ES modules. The second field records the expected diagnostic.
const OPAQUE_PROBES: &[(&str, bool)] = &[
    (
        r#"eval("1");
export const App = () => <div innerHTML={payload} />;"#,
        true,
    ),
    (
        // The global lands, but a declaration is not admitted as inert (it may throw).
        r#"eval("let payload = '<b>safe</b>'");
export const App = () => <div innerHTML={payload} />;"#,
        false,
    ),
    (
        r#"eval("var payload = '<b>safe</b>'");
export const App = () => <div innerHTML={payload} />;"#,
        false,
    ),
    (
        r#"eval("let payload = '<b>safe</b>'; function shadow() {}");
export const App = () => <div innerHTML={payload} />;"#,
        false,
    ),
    (
        r#"const code = "var payload = '<b>safe</b>'"; eval(code);
export const App = () => <div innerHTML={payload} />;"#,
        false,
    ),
    (
        r#"export const App = () => { eval("var payload = '<b>safe</b>'"); return <div innerHTML={payload} />; };"#,
        false,
    ),
    (
        r#"export function App() { (0, eval)("var other = 1"); return <main><div innerHTML={globalThis.payload} /></main>; }"#,
        false,
    ),
    (
        r#"eval("1");
export const App = () => <div innerHTML={`<p>${payload}</p>`} />;"#,
        true,
    ),
    (
        r#"eval("1");
export const App = () => <div innerHTML={"<p>" + globalThis["payload"]} />;"#,
        true,
    ),
];

/// The eval and the closure share a sloppy function scope, as in a sloppy bundle.
const SLOPPY_CONTROL: &str = r#"const read = Function("eval(\"var payload = '<b>safe</b>'\"); return () => payload;")();
export const App = () => <div innerHTML={read()} />;"#;

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn an_opaque_module_keeps_a_value_read_from_a_global() {
    let module = |body: &str| {
        format!(
            "import {{ render }} from \"@solidjs/web\";\nglobalThis.payload = '<img id=\"pwn\">';\n{body}\nrender(() => <App />, document.body);\nm(document.body.innerHTML);\n"
        )
    };
    let mut failures = Vec::new();
    let sources: Vec<String> = OPAQUE_PROBES
        .iter()
        .map(|&(body, _)| body)
        .chain([SLOPPY_CONTROL])
        .map(module)
        .collect();
    for (&(body, report), source) in OPAQUE_PROBES.iter().zip(&sources) {
        let found: Vec<&str> = rule(source, false)
            .iter()
            .map(|diagnostic| kind(&diagnostic.message))
            .collect();
        let expected: &[&str] = if report { &["dangerous"] } else { &[] };
        if found != expected {
            failures.push(format!(
                "{body}: the rule reports {found:?}, expected {expected:?}"
            ));
        }
    }
    let ours = Backend::parse("ours").unwrap();
    let input: Vec<serde_json::Value> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let key = format!("opaque/{index}");
            let client = ours
                .compile(&key, "probe.jsx", source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{source}: {error}"));
            serde_json::json!({ "key": key, "client": client })
        })
        .collect();
    let stdout = node("esm.cjs", &serde_json::to_string(&input).unwrap());
    let results: Vec<serde_json::Value> = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(results.len(), sources.len());
    let bodies = OPAQUE_PROBES
        .iter()
        .map(|&(body, _)| body)
        .chain([SLOPPY_CONTROL]);
    for (index, (body, result)) in bodies.zip(&results).enumerate() {
        let control = index == OPAQUE_PROBES.len();
        let marks = &result["marks"];
        let dom = marks[0].as_str().unwrap_or_default();
        let lands = dom.contains("id=\"pwn\"") && !dom.contains("safe");
        let shadowed = dom.contains("<b>safe</b>") && !dom.contains("pwn");
        let held = if control { shadowed } else { lands };
        let errors = &result["errors"];
        if !held
            || marks.as_array().is_none_or(|marks| marks.len() != 1)
            || errors.as_array().is_none_or(|errors| !errors.is_empty())
        {
            failures.push(format!(
                "{body}: the DOM {marks}, errors {}, expected {}",
                result["errors"],
                if control {
                    "the string's markup"
                } else {
                    "the global's payload"
                }
            ));
        }
    }
    eprintln!(
        "no-innerhtml opaque: {} probes and the control",
        OPAQUE_PROBES.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Runs `script` (a runner file) under Node with `input` on stdin.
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

/// #361: a quoted `innerHTML`/`textContent` text under both client compilers. This compiler
/// (as `@solidjs/compiler`) keeps a backslash and decodes a reference; `@solidjs/babel-plugin`
/// 2.0.3's DOM output (`runner/babel.cjs`, what `@solidjs/vite-plugin` compiles with) prints the
/// source text as the property's JavaScript string: the escapes decoded, the references left
/// for `innerHTML` to read. Each probe's element is rendered in the client build, plain and
/// hydratable (run fresh), and marks its element children and its text. Where they differ the
/// rule (no host attesting the compiler) reports nothing: "not HTML" would be false under Babel
/// (`<b>x` is markup), and its `textContent` fix would change what the element shows.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn quoted_text_under_both_compilers() {
    // (the element, the rule's kinds, (children, text) under this compiler, under Babel)
    type Quoted = (
        &'static str,
        &'static [&'static str],
        (&'static str, &'static str),
        (&'static str, &'static str),
    );
    const PROBES: &[Quoted] = &[
        (
            r#"<p id="t" innerHTML="\x3cb\x3ex" />"#,
            &[],
            ("0", r"\x3cb\x3ex"),
            ("1", "x"),
        ),
        (
            r#"<p id="t" innerHTML="\u003cb\u003ex" />"#,
            &[],
            ("0", r"\u003cb\u003ex"),
            ("1", "x"),
        ),
        (
            r#"<p id="t" innerHTML="&#72;ello" />"#,
            &[],
            ("0", "Hello"),
            ("0", "Hello"),
        ),
        // The fix the rule would offer on the probe above: Babel shows the reference.
        (
            r#"<p id="t" textContent="&#72;ello" />"#,
            &[],
            ("0", "Hello"),
            ("0", "&#72;ello"),
        ),
        // Both compilers agree: reported, and the fix holds.
        (
            r#"<p id="t" innerHTML="Hello" />"#,
            &["not-html"],
            ("0", "Hello"),
            ("0", "Hello"),
        ),
        (
            r#"<p id="t" textContent="Hello" />"#,
            &[],
            ("0", "Hello"),
            ("0", "Hello"),
        ),
        (
            r#"<p id="t" innerHTML={"\x3cb\x3ex"} />"#,
            &[],
            ("1", "x"),
            ("1", "x"),
        ),
    ];
    let module = |jsx: &str| {
        format!(
            "import {{ render, isServer }} from \"@solidjs/web\";\nexport const App = () => {jsx};\nif (!isServer) {{\n  render(() => <App />, document.body);\n  const t = document.getElementById(\"t\");\n  m(String(t.children.length));\n  m(t.textContent);\n}}\n"
        )
    };
    let sources: Vec<String> = PROBES.iter().map(|(jsx, ..)| module(jsx)).collect();
    let requests: Vec<_> = sources
        .iter()
        .flat_map(|source| {
            [false, true].map(|hydratable| {
                serde_json::json!({ "source": source, "hydratable": hydratable, "dev": false })
            })
        })
        .collect();
    let babel: Vec<String> = serde_json::from_slice(&node(
        "babel.cjs",
        &serde_json::to_string(&requests).unwrap(),
    ))
    .unwrap();
    let ours = Backend::parse("ours").unwrap();
    let mut input = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let key = format!("quoted/{index}");
        let compile = |mode: Mode| match ours.compile(&key, "probe.jsx", source, mode) {
            Ok(code) => code,
            Err(error) => format!("throw new Error({:?});", format!("compile: {error}")),
        };
        input.push(serde_json::json!({
            "key": key,
            "env": "production",
            "client": compile(Mode::Dom),
            "hydrate": compile(Mode::DomHydratable),
            "server": "",
        }));
        input.push(serde_json::json!({
            "key": format!("{key}/babel"),
            "env": "production",
            "client": babel[index * 2],
            "hydrate": babel[index * 2 + 1],
            "server": "",
        }));
    }
    let stdout = node("modes.cjs", &serde_json::to_string(&input).unwrap());
    let results: Vec<serde_json::Value> = serde_json::from_slice(&stdout).unwrap();
    let mut failures = Vec::new();
    for (index, (jsx, kinds, ours, babel)) in PROBES.iter().enumerate() {
        let reported: Vec<&str> = rule(&sources[index], false)
            .iter()
            .map(|diagnostic| kind(&diagnostic.message))
            .collect();
        if reported != *kinds {
            failures.push(format!("{jsx}: reported {reported:?}, expected {kinds:?}"));
        }
        for (result, (compiler, (children, text))) in results[index * 2..index * 2 + 2]
            .iter()
            .zip([("ours", ours), ("babel", babel)])
        {
            for build in ["client", "hydrate"] {
                let marks = &result[build];
                if *marks != serde_json::json!([children, text]) {
                    failures.push(format!(
                        "{jsx} {compiler} {build}: {marks}, expected [{children:?}, {text:?}], errors {}",
                        result["errors"]
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// "Children overwritten": in a client-only build the rule reports `innerHTML` beside static
/// JSX children exactly where the fresh client's DOM holds the value's markup and none of the
/// children (the compiler clones them with the template, then writes the property); a value
/// that builds the children's own tree is silent, and the DOM then shows the same markup.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn children_overwritten_in_the_fresh_dom() {
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    // (JSX, reported, what the fresh DOM holds, as the harness serializes it.)
    let probes: [(&str, bool, &str); 8] = [
        (
            r#"<div prop1 prop2={2} innerHTML="<p>Hello</p><p>world!</p>"><p>Child element content</p></div>"#,
            true,
            r#"<p>"Hello"</p><p>"world!"</p>"#,
        ),
        (
            "<div prop1 prop2={2} innerHTML=\"<p>Hello</p><p>world!</p>\">\n  <p>Child element content 1</p>\n  <p>Child element context 2</p>\n</div>",
            true,
            r#"<p>"Hello"</p><p>"world!"</p>"#,
        ),
        (
            r#"<div prop1 prop2={2} innerHTML="<p>Hello</p><p>world!</p>">{"Child text content"}</div>"#,
            true,
            r#"<p>"Hello"</p><p>"world!"</p>"#,
        ),
        (
            r#"<section innerHTML="<b>x</b>">a <span>b<br /></span><div><p>c<img /></p></div></section>"#,
            true,
            r#"<b>"x"</b>"#,
        ),
        (
            r#"<div innerHTML="<p>kid</p>"><p>kid</p></div>"#,
            false,
            r#"<p>"kid"</p>"#,
        ),
        // A `<textarea>`'s RCDATA text: the template's parser drops one leading newline, the
        // property's fragment parse keeps the value's (second re-review of B).
        (
            r#"<textarea innerHTML="x">y</textarea>"#,
            true,
            r#"<textarea .value="x">"x"</textarea>"#,
        ),
        (
            r#"<textarea innerHTML={"\nx"}>{"\nx"}</textarea>"#,
            true,
            r#"<textarea .value="\nx">"\nx"</textarea>"#,
        ),
        (
            r#"<textarea innerHTML="x">{"\nx"}</textarea>"#,
            false,
            r#"<textarea .value="x">"x"</textarea>"#,
        ),
    ];
    let mut failures = Vec::new();
    let mut cases = Vec::new();
    for (index, (jsx, reported, _)) in probes.iter().enumerate() {
        let source = format!("export const App = () => {jsx};\n");
        // Review 10 of lane B, B8: the overwrite is reported under an attested compiler (the
        // native one here), none where a Babel transform may rewrite the element.
        let kinds: Vec<&str> = rule_with(&source, false, true, true)
            .iter()
            .map(|diagnostic| kind(&diagnostic.message))
            .collect();
        let expected: &[&str] = if *reported { &["overwritten"] } else { &[] };
        if !rule_in(&source, false, true).is_empty() {
            failures.push(format!("{jsx}: reported with no compiler attested"));
        }
        if kinds != expected {
            failures.push(format!("{jsx}: the rule reports {kinds:?}"));
        }
        cases.push(CaseInput::single(input(
            &format!("overwritten-{index}"),
            &source,
            false,
        )));
    }
    let results = run(&cases, &config);
    for ((jsx, _, holds), result) in probes.iter().zip(&results) {
        assert!(!result.crashed(), "{jsx}: {:?}", result.crash);
        let logs = result.logs.as_ref().expect("the logs");
        let dom = line(logs, "client a:dom", "", "dom mount: ")
            .unwrap_or_else(|| panic!("{jsx}: no fresh DOM: {logs:#}"));
        if !dom.contains(holds) || dom.contains("Child") || dom.contains("\"a ") {
            failures.push(format!("{jsx}: the fresh DOM holds {dom}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Review 4 of lane B, R4-B1 and R4-F1: a folded `<textarea>` default value and a quoted
/// `innerHTML` text under the three client compilers: this one, the native `@solidjs/compiler`
/// 2.0.3 (`@solidjs/vite-plugin` 3.0.x's default, the only one a project host attests:
/// `RenderConfig::native_compiler`) and `@solidjs/babel-plugin` 2.0.3 (`compiler: "babel"`,
/// which the host refuses to attest). Each probe renders the element with its `innerHTML`
/// (`#t`) and without (`#u`) in the fresh client, and marks both live values. Ours and the
/// native compiler agree on every probe (the value kept raw, the reference decoded); Babel
/// collapses the value's whitespace and keeps the reference raw. The rule, with no compiler
/// attested, is silent on each probe whose texts Babel changes; with the native compiler
/// attested, it reports what ours shows (`children overwritten` in a client-only build: `#t`
/// differs from `#u`).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn compiler_dependent_texts_review4() {
    // (the element with `innerHTML`, without it, (t, u) under ours and native, under Babel,
    // whether a client-only build's rule reports under the native compiler)
    type Probe = (
        &'static str,
        &'static str,
        (&'static str, &'static str),
        (&'static str, &'static str),
        bool,
    );
    const PROBES: &[Probe] = &[
        (
            r#"<textarea id="t" innerHTML="x" defaultValue={"\n\nx"} />"#,
            r#"<textarea id="u" defaultValue={"\n\nx"} />"#,
            ("x", "\nx"),
            ("x", "x"),
            true,
        ),
        (
            r#"<textarea id="t" innerHTML={" x "} defaultValue={"  x  "} />"#,
            r#"<textarea id="u" defaultValue={"  x  "} />"#,
            (" x ", "  x  "),
            (" x ", " x "),
            true,
        ),
        (
            r#"<textarea id="t" innerHTML={"a b"} defaultValue={"a\n   b"} />"#,
            r#"<textarea id="u" defaultValue={"a\n   b"} />"#,
            ("a b", "a\n   b"),
            ("a b", "a b"),
            true,
        ),
        (
            r#"<textarea id="t" innerHTML="&amp;lt;">&lt;</textarea>"#,
            r#"<textarea id="u">&lt;</textarea>"#,
            ("<", "<"),
            ("&lt;", "<"),
            false,
        ),
        (
            r#"<textarea id="t" innerHTML="&amp;lt;">x</textarea>"#,
            r#"<textarea id="u">x</textarea>"#,
            ("<", "x"),
            ("&lt;", "x"),
            true,
        ),
    ];
    let installed = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules/.pnpm/@solidjs+compiler@2.0.3/node_modules");
    let official = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("official-2.0.3");
    let link = official.join("node_modules");
    if !link.exists() {
        std::fs::create_dir_all(&official).unwrap();
        std::os::unix::fs::symlink(installed.canonicalize().unwrap(), &link).unwrap();
    }
    let ours = Backend::parse("ours").unwrap();
    let native = Backend::parse(&format!("official:{}", official.display())).unwrap();
    let module = |with: &str, without: &str| {
        format!(
            "import {{ render, isServer }} from \"@solidjs/web\";\nexport const App = () => <div>{with}{without}</div>;\nif (!isServer) {{\n  render(() => <App />, document.body);\n  m(document.getElementById(\"t\").value);\n  m(document.getElementById(\"u\").value);\n}}\n"
        )
    };
    let sources: Vec<String> = PROBES
        .iter()
        .map(|(with, without, ..)| module(with, without))
        .collect();
    let requests: Vec<_> = sources
        .iter()
        .flat_map(|source| {
            [false, true].map(|hydratable| {
                serde_json::json!({ "source": source, "hydratable": hydratable, "dev": false })
            })
        })
        .collect();
    let babel: Vec<String> = serde_json::from_slice(&node(
        "babel.cjs",
        &serde_json::to_string(&requests).unwrap(),
    ))
    .unwrap();
    let mut input = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        for (name, backend) in [("ours", &ours), ("native", &native)] {
            let key = format!("review4/{index}/{name}");
            let compile = |mode: Mode| match backend.compile(&key, "probe.jsx", source, mode) {
                Ok(code) => code,
                Err(error) => format!("throw new Error({:?});", format!("compile: {error}")),
            };
            input.push(serde_json::json!({
                "key": key,
                "env": "production",
                "client": compile(Mode::Dom),
                "hydrate": compile(Mode::DomHydratable),
                "server": "",
            }));
        }
        input.push(serde_json::json!({
            "key": format!("review4/{index}/babel"),
            "env": "production",
            "client": babel[index * 2],
            "hydrate": babel[index * 2 + 1],
            "server": "",
        }));
    }
    let stdout = node("modes.cjs", &serde_json::to_string(&input).unwrap());
    let results: Vec<serde_json::Value> = serde_json::from_slice(&stdout).unwrap();
    let mut failures = Vec::new();
    for (index, (with, _, ours_values, babel_values, native_reports)) in PROBES.iter().enumerate() {
        for (result, (compiler, (t, u))) in results[index * 3..index * 3 + 3].iter().zip([
            ("ours", ours_values),
            ("native", ours_values),
            ("babel", babel_values),
        ]) {
            let marks = &result["client"];
            if *marks != serde_json::json!([t, u]) {
                failures.push(format!(
                    "{with} {compiler}: {marks}, expected [{t:?}, {u:?}], errors {}",
                    result["errors"]
                ));
            }
        }
        let kinds = |client_only: bool, native: bool| -> Vec<&'static str> {
            rule_with(&sources[index], false, client_only, native)
                .iter()
                .map(|diagnostic| kind(&diagnostic.message))
                .collect()
        };
        // No compiler attested: where Babel's texts differ from ours, silent.
        if ours_values != babel_values && !kinds(true, false).is_empty() {
            failures.push(format!("{with}: reported with no compiler attested"));
        }
        let native_kinds = kinds(true, true);
        if native_kinds.contains(&"overwritten") != *native_reports {
            failures.push(format!(
                "{with}: under the native compiler {native_kinds:?}, expected overwritten {native_reports}"
            ));
        }
        // A report is a value that shows instead of the children's.
        if *native_reports && ours_values.0 == ours_values.1 {
            failures.push(format!("{with}: reported, and the values agree"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
