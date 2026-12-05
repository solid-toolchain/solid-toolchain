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
//!   agreeing outcome) are recorded misses, never reports;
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
//! sol-pr20's and sol-pr20-r2's reproducers are among the probes. What no runtime decides is not
//! probed here: TypeScript's answers (`solid_check/tests/no_innerhtml.rs` and the type layer's
//! own tests), a universal renderer.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::types::TypeScope;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, CaseResult, Config, run};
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

use Expect::{Attribute, ClientPayload, Differ, FixHolds, Payload, RefusedFixDiffers};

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
    // Genuine conflicts the children's grammar drops (lost recall, by design).
    probe(
        "<div innerHTML=\"\"><b><i>child</i></b></div>",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"x\"><p>y</p></div>",
        &["not-html"],
        Differ(true),
    ),
    // C8: the value as the content oracle parses it, against children in their grammar. Its
    // `Differs` is reported (a block, an attribute, a tag's case, an unclosed tag, a decoded
    // reference, nesting)...
    probe(
        "<div innerHTML=\"<p>html</p>\"><b>child</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML='<b class=\"a\">x</b>'><b>x</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<B>x</B>\"><b>y</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x\"><b>x</b> y</div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"a &amp; b\">a b</div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<p innerHTML=\"<b><i>x</i></b>\"><b>x</b></p>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<span innerHTML=\"<div>x</div>\">x</span>",
        &["conflict"],
        Differ(true),
    ),
    // White space is text of the tree (a `white-space: pre` shows it, `textContent` reads it):
    // two spaces against one differ; JSX text across lines is one space, the same.
    probe(
        "<div innerHTML=\"a  b\">a b</div>",
        &["conflict", "not-html"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"a b\">a\n  b</div>",
        &["not-html"],
        Differ(false),
    ),
    // Foreign content in the value: another tree.
    probe(
        "<div innerHTML=\"<svg><title>x</title></svg>\">x</div>",
        &["conflict"],
        Differ(true),
    ),
    // `innerText` beside `innerHTML`: the last child property the browser keeps decides (after
    // it, `innerText` is the browser's last: not the rule's, a recorded miss).
    probe(
        "<div innerText=\"t\" innerHTML=\"<b>x</b>\"><b>kid</b></div>",
        &["conflict"],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<b>x</b>\" innerText=\"t\"><b>kid</b></div>",
        &[],
        Differ(true),
    ),
    // ...its `Same` is silent (another spelling of the children's tree)...
    probe(
        "<div innerHTML=\"<B>x</B>\"><b>x</b></div>",
        &[],
        Differ(false),
    ),
    probe("<div innerHTML=\"<b>x\"><b>x</b></div>", &[], Differ(false)),
    probe("<div innerHTML={\"&#120;\"}>x</div>", &[], Differ(false)),
    // A value that may hold a comment is not answered: a comment may be all that differs, which
    // shows nothing (this harness, as hydration's markers, counts no comment).
    probe(
        "<div innerHTML=\"<b>x</b><!---->\"><b>x</b></div>",
        &[],
        Differ(false),
    ),
    probe("<div innerHTML=\"<!-- c -->y\">x</div>", &[], Differ(true)),
    // ...and so is its `Unknown` (an element the parsers do not build alike, foster parenting,
    // `<noscript>`), whatever the runtime shows.
    probe(
        "<div innerHTML=\"<select><option>x</option></select>\">x</div>",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<table>x</table>\">x</div>",
        &[],
        Differ(true),
    ),
    probe(
        "<div innerHTML=\"<noscript>x</noscript>\">y</div>",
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
    probe("<p innerHTML={TEXT} />", &["not-html"], FixHolds),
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
const PWN = '<img id="pwn">';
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
// A ref that sees which property writes the content: on the element, its first child, its
// next sibling.
const observe = (el) => Object.defineProperty(el, "innerHTML", { set() { el.append("ref-observed"); } });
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
    format!(
        "{pragma}{PRELUDE}{}{prelude}const Inner = (props) => {};\nexport const App = () => <Inner html={{PWN}} kid=\"<i>k</i>\" show={{PWN}} key=\"home\" index={{0}} />;\n",
        long(),
        probe.jsx
    )
}

/// The rule on `source`, as a `.jsx` no TypeScript program checks (or a `.tsx` whose pragma
/// says so), compiled for the DOM.
fn rule(source: &str, ts: bool) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let dialect = if ts {
        SourceType::tsx()
    } else {
        SourceType::jsx()
    };
    let module = solid_syntax::parse_source(&allocator, source, dialect).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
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
        threads: 8,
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
            FixHolds | RefusedFixDiffers(..) => {}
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
