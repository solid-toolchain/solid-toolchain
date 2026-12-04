# `no-innerhtml`

A security rule (`crates/solid_check/src/rules/no_innerhtml.rs`), eslint-plugin-solid's id,
`error` in every preset, with the plugin's default `allowStatic: true` (the option is not read).
Rebuilt on the facts of #50 and #68: it decides from the text fact (`CheckCx::written`), the
constants' attribute values, the printed text (`print::markup_text`, `print::children_markup`),
the render facts' content writers and fates (`Writers::of(Sink::Content)`, `kept`,
`Fate::Final`) and TypeScript's verdict on the attribute, and reads no syntax a fact answers.

```jsx
<div innerHTML={props.html} />                    // dangerous (a prop)
<div innerHTML={marked(body())} />                // dangerous (a call; a sanitizer's result too)
<div innerHTML={`<p>${props.name}</p>`} />        // dangerous
<div innerHTML={html as "<i>trusted</i>"} />      // dangerous: a type proves nothing
import { ICON } from "./icons"; <i innerHTML={ICON} />  // dangerous: another module's value
<div innerHTML={props.html}><b>kid</b></div>      // dangerous + conflict: SSR drops innerHTML
<div innerHTML="<b>x</b>" children={props.kid} /> // conflict: SSR writes only the `children`
<div innerHTML=""><b>kid</b></div>                // conflict: the browser clears the children
<p innerHTML="Hello" />                           // not HTML; fix: textContent="Hello"
<div dangerouslySetInnerHTML={{ __html: H }} />   // React's form (where TypeScript accepts it)

// Not reported:
const H = "<b>x</b>"; <div innerHTML={H} />       // a constant
<div innerHTML={c() ? "<b>a</b>" : "<i>b</i>"} /> // every value a constant
<div innerHTML={c() && "<b>a</b>"} />             // `&&` gives its left side only when falsy
<div innerHTML={ICONS.home} />                    // closed data no code writes (Calls::data)
<div innerHTML={(["<b>x</b>", "<i>x</i>"] as const)[0]} />  // an array of literals, read once
<div innerHTML="<b>x</b>">{/* c */}</div>         // no conflict: a comment is no child to SSR
<div innerHTML="<b>x</b>">
</div>                                            // no conflict: nor is white space across lines
<div innerHTML="<b>x</b>"><b>x</b></div>          // no conflict: both print the same markup
<div children={null} innerHTML="<b>kept</b>" />   // no conflict: both modes keep innerHTML
<div innerHTML={html} />  // html: () => string   // TypeScript's TS2322
<Box innerHTML={props.html} />                    // a component's prop
```

## The premise of "dangerous"

Security parity with the plugin: markup that may come from outside the program is the sink, and
no rule can tell a safe dynamic value (a sanitizer's result, a prop the app always fills itself)
from an unsafe one. A value is **static**, and not reported, only when the constants prove
every string it can produce is one the program writes (`CheckCx::written` is `Constant`):

- every result leaf (`&&`, `||`, `??`, `?:`) is known to the constants (literals, templates and
  operators of them, never-written `const`s), or is the result only as no string but `""` (the
  left of `&&`: `false`, `0`, `""`...), or reads closed data no code writes (`Calls::data`: a
  `const` data literal never written, passed on or converted; FACTS2 D), or reads once an array
  of literals written in place;
- a literal the constants do not hold is still text the program writes: a string past 8 KiB (in
  place, or a `const` bound to one), and a `+` or template of such. Its operands are read too,
  so a long text hides no dynamic operand beside it (`LONG + read()` is reported).

Everything else is reported: what the constants call dynamic (a prop, a call, an import, a
`let`, a member of data another function writes, JSX) and what they do not answer
(`Written::Unknown`, with its reason: an opaque module, a leaf they do not fold). This is a
security rule: a missed report is worse than a noisy one.

### A type proves nothing

TypeScript's type of a value says what the program claims of it, not where it comes from. Each
of these gives outside text a literal type, is accepted by `tsc`, and delivers a payload to the
DOM, the server's markup and the hydrated DOM under Solid 2.0.4 (rows of
`solid_equiv/tests/no_innerhtml.rs` and of the type layer's test):

- an assertion (`html as "<i>x</i>"`, `as unknown as`, `as any`, `!`, `satisfies` over one);
- an annotation over `any` (`const t: "<i>x</i>" = input`, a `let`, an object type, an enum type);
- `as const` on a non-literal (`[html] as const`, `{ html } as const`);
- a function typed to return a literal whose body returns anything: an annotation, an overload,
  a generic (`cast<"<i>x</i>">(html)`), a `declare`d function, a `.d.ts` beside a `.js`;
- a `declare const`, a module augmentation, a JSDoc `@type` or `@returns`.

So the rule asks no type of the value. The constants read through every such wrapper to the
value itself: `(["<b>x</b>"] as const)[0]` and `H as string` are static with no type layer, and
an imported `const`, a literal-typed prop or a call typed to return a literal is reported, as
the plugin reports it. An imported constant is the module summaries' to prove (D8's `const`
lines, through the constants' `Outside` seam, #73): in a project host (the CLI, the language
server), an exported `const` of the declaring module folded to a string is static, as a local
one is, whether imported by a relative path, a `package.json` `imports` key (`#contract`) or a
tsconfig `paths` alias every host maps to the same file; any other import is reported.

## Which fact answers what

| Question | Fact |
| --- | --- |
| Is every string the value can produce written by the program? | `CheckCx::written` (`solid_semantic::written`: `Values::each_leaf`, `Calls::data`, `Values::long_text`), `Unknown` with its reason |
| Does TypeScript reject the attribute? | `Ask::Rejected` (TS2322 anywhere in the attribute: at the name, or at the value for `() => string`), as a gate (`report_where_accepted`) or, for a string written in place, not (`report_unless_rejected`) |
| Which content writers does each mode keep, and drop? | `Writers::of(Sink::Content)`: `planned`, `kept`, `children`, `reasons` |
| What do the JSX children print? | `Writers::children_markup` (`print::children_markup`: text and bare plain phrasing elements, or the reason nothing is known) |
| Does a constant written as HTML leave what `textContent` leaves? | `print::markup_text`; `print::ordinary_content` for the element |
| Is the DOM's write final, whatever the module does first? | `Effective::content`, `EffectiveAttr::is_final` (`Fate::Final`: a compile-time value, no `ref`, spread or custom element anywhere in the module) |
| What does the attribute hold? | `CheckCx::attribute_value` (the constants; a string's references decoded) |

## TypeScript (D12)

Solid's JSX types declare `innerHTML?: string` and no `prop:innerHTML` nor
`dangerouslySetInnerHTML`. Every report, the conflict too, goes through one gate: where
TypeScript may check the file, only where it is known to report no TS2322 starting in the
attribute (nothing with no type layer); in a file it does not check (`// @ts-nocheck`,
JavaScript without `checkJs`) the report is made at once. A string written in place is a value
TypeScript accepts by construction: its reports (not HTML, a conflict) are made unless
TypeScript is known to reject the attribute. What TypeScript says of the element is another
finding at another place (TS2339 at the tag of an element `JSX.IntrinsicElements` does not
declare, whose attributes it then does not check): the report on the attribute stands beside it.

`tools/types/solid_types_tsrs/tests/no_innerhtml.rs` holds 30 rows and the 5 pragma rows to the
real checker, TypeScript 7 (tsrs), with Solid 2.0.4's types, each row's `tsc` verdict recorded:
a prop, `() => string` alone and beside a child (TS2322 at the value: nothing, the conflict
neither), a conflict with a dynamic value and with a string in place, `string | null`, the
`as const` tuple (silent by the constants), the cast, the annotation over `any`, the
declaration-backed call, a `declare const`, a module augmentation, a double cast, `as const` on
a non-literal, `satisfies`, a generic, an overload, a JSDoc type, the call returning a literal
type, an imported `const`, a literal union, an enum member, an exported `let`, `any`, a mix, a
template, a number, a string, an unknown tag (TS2339: reported), `prop:innerHTML`, React's form,
and the pragma reproducers of sol-pr20. No answer is unknown.

## Children conflict

From the render facts: the browser writes every child property in order and the JSX children
around them; the server writes only the last child property and none beside JSX children or a
later `children` attribute (it writes those, unescaped). Reported on the `innerHTML` that is
the last child property the DOM keeps (a property write, not a bare attribute, not a value that
folds to `false`, which writes nothing) and that the server plans and drops, with none of the
writers' reasons that the plan does not decide the content (a spread, a refused form, a custom
element, a universal renderer, an unplanned element, the platform's own content, an alias). The
two modes then leave what two different writers print: `null` and `""` clear the children in
the browser while the server keeps them, `undefined` prints `undefined` there, any other value
its text. No fix: only the author knows which content is meant.

Not reported where both are proven to print the same (`Writers::children_markup`): `null` or
`""` beside children that print nothing, or a constant string that is exactly the markup the
JSX children write (text with no `<` or `&`, and bare `span`, `b`, `i`, `em`, `strong`, `code`
and the like holding only text), in an element of ordinary content. One question per element:
with n `innerHTML` attributes on it, the last the browser keeps is the one reported.

This compiler's server writes `innerHTML` beside a comment or white space across lines (they are
no JSX children to it), so sol-pr20's whitespace case is no conflict here.

## The fix and the fix check

**`textContent`** for a constant with no markup (no `<` or `&`, no carriage return or NUL,
truthy) in an element whose content is ordinary content, only where that provably writes the
same in every mode:

- in the DOM the write is final (`Fate::Final`): a value known at compile time, written when the
  element is built, in a module with no `ref`, directive, spread or custom element anywhere. Any
  of them may run code with the element before the write and see which property is set: a `ref`
  on the element when the value is written in an effect (`c() ? "x" : "x"`), and a `ref` on an
  ancestor or an earlier sibling even for a constant (they run first). Probed under Solid 2.0.4:
  each such fix applied by hand changes the fresh DOM;
- the attribute is the content sink's only writer in the DOM and on the server (no JSX
  children, no other child property or `children`, no reason at all).

Contract `SAME_BEHAVIOUR`. `solid-fuzz --fixes --rule solid/no-innerhtml`: the rule's tests,
the in-repo inputs and 10,000 fuzzed modules, 16 offers, 16 rendered, 0 failing.

**React's form has no fix.** `innerHTML={value}` turns an inert attribute into parsed content,
and the element's context decides where the parser puts it: in a `<table>` the browser's
`innerHTML` keeps `<p>moved</p>` inside while the server's markup, parsed, puts it before the
table; a void element's content is dropped by the server. The migration is the author's.

## Runtime agreement

`crates/solid_equiv/tests/no_innerhtml.rs`: 113 probes under Solid 2.0.4 (DOM, SSR, hydratable
SSR, hydration), 93 observations and 20 pairs, all held. A payload routed through every source
the module does not write (the props, a `let` and data another function writes, both set at
load) reaches the fresh DOM, the server's markup and the hydrated DOM exactly where "dangerous"
is reported, under every literal type above (`.tsx` probes) and beside a text too long for the
constants; every reported conflict's DOM and server markup differ (`""` and `null` beside
children that print among them), and the silent shapes' agree (the same markup as the children
write, in five shapes); each `textContent` fix runs as a pair with no difference, and each
refused one, applied by hand, differs (`&amp;`, `""`, `0`, `\r\n`, `<table>`, another content
writer, and the five `ref` and spread observers); React's form is the `[object Object]`
attribute in every run.

## Results

| Input | solid-check |
| --- | ---: |
| in-repo inputs (`checks.golden`, compile checks, no type layer) | 23 (21 dangerous in unchecked `.js`/`.jsx` fixtures, 1 conflict, 1 not HTML beside a spread) |
| corpus (8 repositories, 5,384 files), typed and untyped | 0: no `node_modules`, so TypeScript has no Solid JSX types and every gate is unknown |
| the corpus's 11 files with `innerHTML`, typed, Solid 2.0.4's types linked | 11 dangerous |

The 11 corpus reports by hand: 10 are props, remote data or a `children` prop (`props.item.content`,
`props.comment.content`, `user()!.about`, `marked(body())`, `props.note.body || ...`,
`note.body`, `scriptSrc()` built from options, tanstack's `children` twice and `children + ";..."`);
1 is a call's result typed `string` (`serializedPatch` in solid-start's
`PatchVirtualDevStyles.tsx`, the function's own source text: static in fact, but no fact proves
a call's result). The twelfth site, a markup string literal, is silent.

Of the in-repo reports, 14 are new with this revision: the Babel plugin's
`conditionalExpressions` fixture in its seven copies, a classic script (opaque to the
constants) whose `innerHTML={state.dynamic ? <Comp /> : <Comp />}` and
`innerHTML={state.dynamic ?? <Comp />}` are not proven to be text the program writes. Two
conflicts in a `.tsx` probe are gone: with no type layer nothing is reported in a file
TypeScript may check.

## Not reported (false negatives by design)

Follow-ups: #73 (and #66 item 1, #65 item 1, #53).

- `innerHTML` set through a spread (`{...{ innerHTML: x }}`), a `ref`, or a component's prop.
- `allowStatic: false` (report every `innerHTML`).
- In a file TypeScript may check, anything with no type layer but a string written in place
  (the compile's own checks, the Vite plugin), or where TypeScript reports TS2322 in the
  attribute, even inside its value.
- A `prop:innerHTML` beside children or another `innerHTML`: a client property is the client's
  alone by design (the server never writes it).
- Markup the parser moves or drops by the element's context (`<table innerHTML="<p>x</p>" />`,
  a void element): no children are involved, and no fact models the parser's tree.
- "Not HTML" for a string with `<` or `&` that parses as text anyway (`a < b`), a falsy value,
  booleans and `null`, a `<table>`, `<select>`, `<template>`, raw text, void or custom element.

## Reported though harmless (false positives by design)

- An imported `const`, a literal-typed prop, a call that always returns the same text: not
  proven by the constants (above).
- A value in an opaque module (a classic script, `eval`) or past the depth gate that is no
  literal, and a `const` the constants do not fold that is no text written in place.
- A conflict whose two contents agree in a way the facts do not prove: `innerHTML=""` beside
  `{null}` (an expression: the facts do not say what it prints), the same markup written with
  nested or attributed elements.

## Cost

One pass over the element's attributes. The text fact per `innerHTML` value (the constants'
leaves, kept by node; a member chain walked once; each operand of an unfolded `+` or template
once). The render facts are asked only for a `textContent` fix candidate (O(1) per attribute)
and, once per element, a conflict candidate (JSX children or a `children` attribute beside
`innerHTML`): a hash lookup per mode and one pass over the content writers; what the children
print is built with the writers, two levels of an element with a content property. The rule's
tests count the work at n, 2n and 4n for 22 shapes (repeated attributes of each kind with and
without a child, nested conflicts, unfolded chains): each exactly 2.00.

The scaling catalog holds `siblings/innerhtml-elements`, `innerhtml-children`,
`innerhtml-spreads`, `innerhtml-repeated`, `size/long-innerhtml-text` and
`long-innerhtml-markup`: 224 cases, all linear by counters and allocations (recorded on arm64
Linux); the whole catalog 5,208 cases, none new super-linear, none past its baseline; the
corpus gate +0.215%. The two `size` shapes are now n characters (past the constants' 8 KiB at
every size), as `long-text`: at a quarter of that the compile's growth was a sixth of its count,
where the instruction judge's ratio is noise (2.325 for `dom`, 1.894 for the same emitter
under `dom-hydratable`, with Q = 9 exact counter units).
