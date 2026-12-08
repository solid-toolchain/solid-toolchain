# `jsx-no-script-url`

A security rule (`crates/solid_check/src/rules/jsx_no_script_url.rs`), eslint-plugin-solid's id,
`error` in every preset, no options, no fix. Rebuilt on the facts of #50, #68 and #76: mode
reachability (`CheckCx::reach`), the render facts' writers, writes, emission and namespaces
(`Render::writers`, `Render::effective`, `Render::emitted`, `Render::namespace`), the printed
text (`print`), the constants' result leaves and known starts (`Values::each_leaf`,
`Values::prefix`), the call graph's JSX identity (`Calls::solid_jsx`), the coverage fact and
TypeScript's verdict on the attribute (`Ask::Rejected`). It reads no syntax a fact answers.

```tsx
<a href="javascript:void(0)">                     // reported
<a href="jav&#x09;ascript:go()">                  // reported: the compiler decodes the tab
<a href={" \u0001\tjava\tscr\nipt:go()"}>         // reported: the URL parser strips and removes them
const U = "javascript:x"; <a href={U}>            // reported where the type layer says TypeScript reports nothing from `U` to the attribute (#244)
const S = "java"; <a href={`${S}script:x`}>       // reported where TypeScript does not check the file: the constants fold it
<a href={`javascript:${code}`}>                   // reported: its known start decides the scheme
<a href={"javascript:" + code}>                   // reported
<a href={c ? "javascript:a()" : "/"}>             // reported: a result leaf is one
<a prop:href={"\0javascript:x"}>                  // reported: a property keeps U+0000, the URL parser strips it
<form action=…> <button formaction=…> <iframe src=…> <q cite=…> <svg><use href=…/></svg>
let s = "javascript:x"; <a href={s}>              // reported where TypeScript does not check the file: the compiler folds a `let` nothing writes
<a href={`javascript:${code}` || "/"}>            // reported: a known start is truthy, `||` keeps it
<div><a href="javascript:x" prop:href="/"></div>  // reported where the host says a server renders: its markup omits `prop:` and keeps `href`
<svg><a xlink:href="javascript:x"/></svg>         // reported where TypeScript does not check the file (TS2322 otherwise)
function Link(props) { return <a href={props.to} />; }
<Link to="javascript:x" />                        // reported at `to`: the component writes the prop unchanged (below)

// Not reported:
<a href={`javascript:${code}` && "/"}>            // a known start is truthy: `&&` gives `/`
<a href={"\0javascript:x"}>                       // markup turns U+0000 into U+FFFD
<a href="java&Tab;script:x">                      // the compiler does not decode `&Tab;`
<a href=" java\tscript:x">                        // a JSX string holds no escapes: a backslash
<a HREF="javascript:x">                           // TypeScript's TS2322 (reported where it does not check the file)
<a href="/" href="javascript:x">                  // TypeScript's TS17001 (same)
<svg><iframe src="javascript:x"/></svg>           // an SVG `iframe`: no URL
<div><use href="javascript:x"/></div>             // an HTML `use`: no URL
<a href="javascript:x" {...rest}>                 // a spread may replace it
<a href="javascript:x" prop:href="/">             // the DOM keeps the property; the server's markup of a root is not judged
if (isServer) return <div/>; return isServer ? <a href="javascript:x"/> : <div/>;  // neither build renders it
<Show when={false}><a href="javascript:x"/></Show> // never built (below: code that never runs)
<Wrapper><a href="javascript:x"/></Wrapper>       // a component's children: it may drop them (#230)
{ok(u) ? <a href={u}/> : null}                    // a condition the build leaves undecided (#230)
items.map(() => <a href="javascript:x"/>)         // a callback: whether it runs is not decided (#230)
const never = () => { v = <a href="javascript:x"/>; };  // a function never called
<a href={String("javascript:x")}>                 // a replaceable built-in proves nothing
export function Link(props) { … }; <Link to="javascript:x" />  // other modules may render it
<a href={props.to + ""} />, <a href={sanitize(props.to)} />     // the value is not forwarded unchanged
if (/^javascript:/i.test(props.to)) return null; return <a href={props.to} />  // the component checks the prop first
import { U } from "./urls"; <a href={U} />        // an import, unless a project host's summaries prove it in a file TypeScript does not check (below)
const U: SafeUrl = "javascript:x"; <a href={U}>   // TypeScript's TS2322 at `U` (#244)
const U = "javascript:x" satisfies SafeUrl;       // TypeScript's TS1360 at the type, and the same at `<a href={U}>`
```

## What is reported, fact by fact

The premise is security parity: the program writes a `javascript:` URL into an attribute the
browser treats as a URL, in a build that may render it. Each step is a fact:

| Step | Fact | What it decides |
| --- | --- | --- |
| Identity | `Calls::solid_jsx` | Solid's transform compiles the JSX (no `@jsx…` pragma, no redirected `@solidjs/web`) |
| Value gate | the transform's entity decoder; `Values::each_leaf`, `Values::prefix` | a string written in place that is no `javascript:` URL, or a value whose every leaf the constants know is none (a member read, a call, a prop), is dropped before anything is planned |
| Build | `CheckCx::lands` (#230: `CheckCx::reach`, `CheckCx::dead`, the call graph) | the client's (DOM; a hydrating client when the host says so, judged both as it adopts the markup and as it renders fresh) and the server's (unless the host says none renders), each where the element lands: it is in its function's result (returned, through `?:`, `||`, `??`, the right of `&&`, an array literal, a sequence's last, a native element's or a fragment's children, or a `const` of that function read there; not built and dropped, stored or at the module's top level) and runs whenever an entry runs (an exported function), with `Run::Runs` in its own function and at each render site or direct call up to that entry, each in its own function's result (no data, environment or component condition; no callback, no function passed or stored), and the dead-code fact does not prove the build never builds it (ruling M, below) |
| Emitted | `Render::emitted` | the mode emits the element |
| Placed | `CheckCx::inserted_into_text`, `CheckCx::rendered_into_text` | not a template inserted below an element a raw text element's content turns into text (`<title><b>{<a …/>}</b></title>`, also in an array, a logical or a conditional; or a component's result there): the client never places it, the server's markup holds it as text; nor an element after a `<plaintext>` in its template |
| Sink | `Render::namespace`, `solid_html::url` | the namespace the parser creates the element in, in that mode, makes the attribute a URL sink |
| Final writer | `Render::writers` | the attribute is the sink's winner; nothing else on the element may write it (a `ref` aside: it runs after the attributes are written) |
| Text | the render facts' write, `print`, `Values::prefix` | a folded value parsed as markup; a known run-time value printed by Solid 2.0.4's table; a known start that decides the scheme |
| Scheme | `solid_html::url::{is_javascript_url, scheme_prefix}` | the WHATWG URL parser's scheme: leading C0 controls and spaces stripped, tabs and newlines removed, ASCII case-insensitive |

The namespace fact (`RenderFacts::namespace`) is new with this rule: a DOM template is parsed
in its root's wrapper (`xml_wrapper`, an `xmlns`), then each parent decides its children
(foreign content, breakout tags, integration points; no element inside an HTML `textarea`,
`select`, `script`..., nor a `form` in a `form`). The server's markup is parsed where a caller
writes it, which the module does not see: only a root whose own tag decides it (a breakout tag,
HTML wherever it is) and what is below it has a namespace there. So `<a href>` returned by a
component is judged in the DOM's template, which is what a fresh client builds; the server's
markup of the same root is not judged.

A template inserted into text (`CheckCx::inserted_into_text`, opus-355 review): where an
expression container's whole expression is a native element written below an element `E` in
the content of an HTML raw text or escapable raw text element `P` (`script`, `style`, `xmp`,
`iframe`, `noembed`, `noframes`, `plaintext`, `title`, `textarea`; `E` never `P` itself), the
template's parse makes `P`'s content one text node: the client's walk to `E` reaches it or
`null`, and Solid's `insert` throws there, so the client never places the inserted template
(one of native elements and text only, none of which hands its nodes to code: no `ref`,
spread, handler, `use:`, custom element, `innerHTML` or `children` attribute). The server's markup holds it inside
`P`'s text where nothing written before it in `P` may end that text (no element of `P`'s tag,
container, component, expression attribute, `<` or entity before it). Inserted into `P` itself
(`<title>{<a …/>}</title>`), the client appends a real element: reported. `noscript` (parsed
per the scripting flag) and a `select` (a browser whose parser keeps `<b>` there places the
element) are not claimed. Missed: a component or insert that ends `P`'s text in the server's
markup before a root the markup does not decide (`<a>`), which then holds an HTML `<a>`.

Also silent since #367, each held to the runtime in `solid_equiv` (fresh DOM, server markup,
hydrated DOM; ours in production and development, the official compiler):

- the template's value wrapped where it reaches only the insert: an array literal's element
  (not a spread's), a logical expression's operand, a conditional's branch
  (`<title><b>{[<a …/>]}</b></title>`, `{c && <a …/>}`);
- inserted into `P` itself after two native elements and before one
  (`<script><b /><i />{<a …/>}<u /></script>`): the compiled walk to the insert's marker reads
  `nextSibling` of `null` and throws before the value is built (one element before: the
  marker is `null` and the insert appends; none after: no marker; both reported);
- a component element where such a template would be (`<script><b><Link to="javascript:x" />
  </b></script>`), whose function returns the template writing the prop as all it does
  (`CheckCx::returned_alone`), static as above;
- before the template on the server, literals both compilers write escaped: an attribute's
  string, number or substitution-free template (`<i title={"</title>"}>`), and a container of
  one (`{"x"}`; not directly in a `<script>` or `<style>`, even one below `P`: written raw
  there). A concatenation
  or a template with substitutions is written with its literal parts as they are: it ends the
  seal;
- a native element written after an HTML `<plaintext>` in the same template
  (`<div><plaintext /><a …/></div>`): the rest of the template's markup is text in every
  build. Inserted into an element before it, the client appends a real element: reported.

Reported since #374, each held to the runtime in `solid_equiv` (`SELECT_FAMILY_AND_FOREIGN`:
fresh DOM, server markup, hydrated DOM; ours in production and development, the official
compiler) and to Chromium's and parse5's parsers:

- an element in an `<option>` or `<optgroup>` where no `select` may be open around it
  (`<div><option><a …/></option></div>`, a component returning `<option><a …/></option>`, even
  one a `<select>` renders: the client parses its template alone). Where one may be (an
  ancestor `select` in the template; the server's markup, which a caller may write in one),
  the customizable select's parser keeps it and the older "in select" mode drops it: not
  judged. An `option` or `optgroup` start tag directly in an `option` closes it: not judged;
- an element in foreign content after a tag that is neither a breakout tag nor a void element:
  SVG's own `plaintext`, `iframe`, `option`, `select`, `textarea`, `template` or an unknown
  name (`<svg><plaintext /><a …/></svg>`), which the tree builder makes an SVG element of and
  the compilers close (a void tag, written with no end tag, stays open and takes what follows:
  not judged on the client).

Silent since the #374 follow-up, each held to the runtime in `solid_equiv`
(`SELECT_FAMILY_AND_FOREIGN`) and to Chromium's and parse5's parsers:

- the server's markup after a breakout tag in foreign content (`<svg><b /><textarea><a …/>
  </textarea></svg>`, a `font` with `color` in any case): the breakout pops the foreign
  content there as in the client's template, so what follows is HTML's (an HTML `textarea` or
  `title`, whose `<a>` is text). The family is not built as written in any web mode
  (`MARKUP_FOREIGN`); missed: an `<a>` written after the breakout, which is then HTML's
  (`<svg><b /><a …/></svg>`). A void tag reparents what follows in the same namespace: the
  server's markup is still judged;
- a tag name in any case, which the HTML tokenizer lowercases (only a lowercase-initial JSX
  tag is an element, and the compilers write it as written): `<sVG>` opens SVG (an SVG
  `iframe` has no URL sink), `<pLAINTEXT>`, `<tEXTAREA>`, `<tITLE>` hold text, a `<fORM>` in a
  `<form>` (or a `<form>` in a `<fORM>`) makes no element, an `<oPTION>` in a `<select>` is
  the select's family.

The known start (`Values::prefix`) is new too: the constants' answer for a string whose start
is known when the rest is not (a template's quasis and known substitutions up to the first
unknown one, a `+` after a string, through `const`s), kept by node and computed in one pass
over the question's parts.

## Code that never runs (ruling M, #261)

Reported unless the facts prove the element is never built in the build judged
(`CheckCx::dead`, research D0–D4, asked per build): a path the build folds away (`if (false)`,
`isServer`), code after `return`, `break` or a certain throw (`null.x`, an IIFE or a local
function that always throws, a member read of a binding in its temporal dead zone such as
`u.x; let u = {}`; not a bare `u;` or `typeof u;`, which Vite's default build deletes), a
function never called, the parts of `<Show>`, `<Match>` and
`<For>` with a literal condition that are never read (`<Show when={false}>`, `<For each={[]}>`;
not a `fallback`), a slot a local component never reads, a module that throws at load where
nothing can read its exports (only where the host attests Vite compiles it, in no import cycle,
#312; the conditions in `no-innerhtml`'s docs). Since #230, also silent wherever the element
is not proven to land (`CheckCx::lands`, the table above), and an element returned in the
block or the handler of a `try` whose `finally` may end otherwise (`return`, `throw`, a jump
or a certain throw it does not catch, or a loop that may not end: `try { return <a … /> }
finally { return null }` returns `null`; a `break` of the finalizer's own loop, a dead
`return` or a caught `throw` ends it normally and the element is reported). Not "proven to run" in F1's sense
(`CheckCx::executes` cannot vouch for the built-ins in a module that spells a `javascript:`
URL): an exported component is an entry, whoever renders it. A forwarded site (below) is
asked at the site. Each dead form
beside its twin a token apart, run under Solid 2.0.4 in production and development (`DEAD` in
`crates/solid_equiv/tests/jsx_no_script_url.rs`): the dead one holds no `javascript:` URL in
any run, the twin does, reported.

Silent since #230, where they were reported (the bank audit's rows, #261, #254): an
array's callback, empty or not, a function value replaced before its call (S8), an own
`forEach` or `call` (S9), a guard over a constant string (`U.startsWith("javascript:") ? null
: <a href={U} />`), a component's children (an imported one that ignores them among them), a
local component rendered only there, a condition on runtime data or the environment
(`location`, an unattested `import.meta.env`). `UNRENDERED` in
`crates/solid_equiv/tests/jsx_no_script_url.rs` runs each beside a twin that lands.

Missed since #230 (a false negative, documented as `Missed` there): the children of
`<Show when={true}>`, a `<Show>` fallback, `<For each={[1]}>`'s callback, a local wrapper's
children it reads (F1's K-Show and W-a facts prove them, but only where F4 vouches for the
built-ins), a branch on `import.meta.env.DEV`.

## An opaque module (#316's idea)

`eval` makes a module opaque: the constants and the call graph answer nothing (a string may
write a binding, call a function, rebind a component), and with them the proof that an element
lands, so every report there was withdrawn. A literal written in place is not among the claims a
string breaks: no string changes its text. In a module where every `eval` is given an inert
string (every use of `eval` a direct call given a string or a template with no substitution,
of at most 256 bytes, whose code declares no binding, assigns no name, names no `eval`,
`Function` or `with`, and cannot certainly throw where the same code written in place would be
proven to: only expressions of literals, globals (names the module binds nowhere; not
`undefined`, `this` or `arguments`), their properties, calls of them, a plain `=` to a global's
property, arrows over their own parameters, `!`, `void`, `typeof`, `===`, `!==`, `&&`, `||`,
`??`, `?:`, commas, arrays and objects, valid as strict code too: no `throw`, `new`, `null.x`,
local call, `010` or `break`; `CheckCx::evals_inert`, which no-innerhtml's #316 exception uses too), a value
written in place (a string attribute, or in braces a string or a template made only of
literals) is judged by its own text, and reported where the element lands on claims such a
string leaves standing (`CheckCx::lands_in_export`):

- in the result of a function the module exports itself and no code of it rebinds: a `const`
  bound to a function or an arrow (`export const A = () => …`, or by name), or an anonymous
  default export; neither `async` nor a generator;
- reached from its start in the build through no condition the facts leave undecided (literal
  ones fold, opaque or not), in a module whose body completes;
- not after a local function that always throws, or with one in an insert of its template, read
  as though `eval` left every binding as written (the string may rebind it: undecided, silent).

The rest (emitted, placed outside raw text, the sink, the final writer, TypeScript) is asked as
anywhere. An inert string touches no binding of the module whether it runs as strict code or a
bundle wraps it as sloppy code (`iife`, `cjs`, `umd`, where a string's `var` lands in the
module's scope) or lowers its `const`s to `var` (esbuild's bundler, where an assignment in the
string rebinds the export): what is left to it is what any code may do. Silent there: an `eval`
given anything else (`eval(code)`, a string that declares or assigns a name, or that may
certainly throw: `eval("throw 1")`, `eval("f()")` with `f` a local function that throws), a function
declaration (`eval("App = …")` rebinds it, and the importers read the binding), a `let`, a
`const` or a global, an element held by a binding, a component's forwarded prop. Runtime twin:
`an_opaque_module_still_holds_its_own_literal_url` in
`crates/solid_equiv/tests/jsx_no_script_url.rs`, real ES modules under jsdom (the URL lands
whatever an inert string does; a string that declares or assigns is withstood by strict code
and a `const`, missed, and the same assignment rebinds the export under esbuild's bundler).

## Forwarded by a component (#80 item 1)

`function Link(props) { return <a href={props.to} />; }` then `<Link to="javascript:x" />` is
reported at the render site's attribute: that is where the URL is written, where the value is
judged, and where TypeScript judges it against the component's props. Each step is a fact:

| Step | Fact | What it decides |
| --- | --- | --- |
| Value | the transform's entity decoder; `Values::of` | written in the element itself: a string attribute (entities decoded as the transform does), or a container whose expression is a string literal or a template made only of literals (through parentheses and TypeScript's `as`, `satisfies`, `!` wrappers), that is a `javascript:` URL as the sink prints it in that mode. No name, member or call: a `const` may carry TypeScript's error at its declaration (`const U: SafeUrl = "javascript:x"`, TS2322 at `U`), outside the element; a conditional or logical may pass another value. Not `children` (a kept child may write it), not `ref` |
| Every site seen | `CheckCx::renders_alone` (C1's `Unproven::Sites`) | the component is rendered only by tags of this module: not exported, passed on, stored, `<Dynamic>`- or `createComponent`-rendered |
| The site's writer | `CheckCx::prop_written_by` (C1's `PropConstancy::writers`) | the props object reads this attribute at the key: its site's last writer, at a site with no spread of a binding, no namespaced or `__proto__` attribute |
| Only forwards | `CheckCx::props_forwarded` | the parameter (`Tracked::Props`) is used only by member reads: no write at any depth, no method called on it, no alias, argument, spread, rest or other hand-off (`Calls::uses`: each use a member read), no `arguments` read |
| Decides nothing | `CheckCx::props_forwarded` | each of those reads is a JSX expression container's whole value (`{props.key}`, counted against `Calls::uses`): no condition, check, throw, call or loop of the component computes with a prop, so none can skip the sink for the value it sees (`if (/^javascript:/i.test(props.to)) return …`, `ok(props.to) ? <a …/> : …`, `assertSafe(props.to)`) |
| Unchanged | `CheckCx::props_forwarded` | a native element's attribute whose whole value is `props.key` (parentheses aside; not `props?.key`, `props["key"]`, `props.key + ""`, a template, a call) |
| The element | as above | the site **runs** whenever its function's body does, and the element whenever the component's does (`Run::Runs` both, M: no condition the build leaves undecided on either way, a component element's among them: neither under `<Show>`, `<Match>`, `<For>`, `<Loading>`, a function child, any component's children or a data condition); the element emitted, a URL sink in its namespace, its final writer, the site's value printed by that sink in that mode |

The message names the site and the sink (``A `javascript:` URL in `<Link to>`, which writes it
into `<a href>`: …``); the element's other attributes are not read there, so a form's `action`,
an `<iframe src>` or a `formaction` say only that the attribute holds a URL. TypeScript is asked
at the site's attribute for every value, a string written in place too: the component's props
type judges it, not a native attribute's `string`, and may say so away from the attribute. It
is reported only where TypeScript is known to report nothing starting anywhere in the site's
element (tag, attributes, children), whatever the code (`report_where_unreported` over the
element: TS2322 at `to` for `to: \`https://${string}\``, TS2820 for a near-miss literal union,
TS1360 for a `satisfies`; TS2322 at the tag for a branded `Safe<T>` or a `Component<P>` of a
union; TS2769 at another attribute for an overload), or does not check the file. A component
whose props type TypeScript resolves per call (type parameters, overload signatures) is not
judged, whatever the type layer says. TS17001 for the name written twice; the sink's spelling
is gated as a native attribute's.

Each site is judged alone: a safe value, or an unknown one, at another site of the same
component neither blocks nor adds a report. A second level (`Outer` passing `props.to` to
`Link`) is silent: the outer site's value is a member read the constants do not know.

## TypeScript (D12)

Reported only where TypeScript accepts the attribute, or does not check the file:

- In a file TypeScript may check, only the spellings Solid's JSX types declare as a string
  (`typed_url_attribute`: 56 element and spelling pairs, every one accepted by `tsc` 6.0.3 and
  7.1-beta; `HREF`, `formAction`, `xlink:href`, `prop:formaction`, SVG `href` on `script`,
  `animate`, `mpath`, `<image src>` rejected by both), and a name written once (TS17001).
- Then through the gate on TS2322 at the attribute: a value TypeScript types `string` by
  construction (a string, a template, a `+` from a string, a conditional of those) is reported
  unless TypeScript is known to reject it; any other value (a name, an assertion) only where it
  is known to accept it, so with no type layer nothing there (`"javascript:x" as unknown as
  number` is TypeScript's error, not the rule's).
- In a file TypeScript may check, the value is judged only as far as its own text says (#244):
  TypeScript may reject a value where it is declared, outside the element (`const U: SafeUrl =
  "javascript:x"`, TS2322 at `U`; `const U = "javascript:x" satisfies SafeUrl`, TS1360 at the
  type), and a report at the attribute would repeat its error. Every result leaf must be
  written in the element (a string, a template, a `+` from a string, as far as its literal
  text goes) or be a name read from a `const` of the module whose value is written in its
  declaration (`CheckCx::literal_const`: one name, an initializer, never written, not
  `declare`, not in a namespace, no comment of any kind before its statement or its `export`
  or inside it; its own leaves likewise, no name followed further), and its text must decide
  the scheme (`` `javascript:${code}` `` does; `"java" + rest` does not). A comment may type
  the value where TypeScript reports outside the declarator (`/** @satisfies {SafeUrl} */`
  before the `const` in checked JavaScript, TS1360 at the tag) or turn its error into another
  (`// @ts-expect-error` above it). A value read from such a `const`, or with a TypeScript
  wrapper (`as`, `satisfies`, `!`, `<T>`) or a comment anywhere in the attribute
  (`` `${"javascript:x" satisfies SafeUrl}` ``, `"" + (u as T)`, a JSDoc
  `/** @satisfies {SafeUrl} */ ("javascript:x")`: their errors are TS1360 or TS2352, never the
  TS2322 the in-place gate asks about), is reported only where the type layer answers that
  TypeScript reports nothing, whatever the code, in one span from the attribute through every
  declarator read (`report_where_unreported`: with no type layer nothing; an unrelated error
  between them hides the report). An import, an enum member, a destructured or namespaced
  `const`, a `const` read through another, a `let`: not judged there.
- An error TypeScript reports at another use of the same `const` (`safe(U)` against a
  parameter typed `SafeUrl`, TS2345 at the argument) is a different diagnostic about a
  different use: it does not hold the report at the attribute back.
- In a file TypeScript does not check (`// @ts-nocheck`, JavaScript the coverage fact says no
  program checks), every spelling that lands in the sink (a case variant on an HTML element,
  `xlink:href` on an SVG element: the parser's foreign attribute and the runtime's
  `setAttributeNS` both write the XLink attribute, which a browser follows on an SVG `<a>`
  when no `href` is there).
- `tools/types/solid_types_tsrs/tests/jsx_no_script_url.rs` holds the rule to TypeScript's own
  verdicts (the typed probe): each row's `tsc` column, and the rule's report beside it, under
  the real type layer.

## The message

What the message says is always true of the code (F2): that the browser runs the URL where
following it does (`<a href>`, `<area href>`, `<form action>`, SVG's `<a>`, an `<iframe src>`);
for `formaction`, that it runs when the element submits a form to it (outside a form, or in
one whose method is `dialog`, it never does);
and that the attribute holds a URL, which is script, everywhere else: `cite`, `longdesc`,
media sources, an `<iframe src>` beside `srcdoc` (which wins) or `sandbox` (no script runs
without `allow-scripts`), a `<button type="button">` or `"reset"`, an `<input>` whose `type`
is not `submit` or `image`, a form that may submit with the `dialog` method (a `method` or
`formmethod` not written as `get` or `post`), which navigates nowhere. Any doubt says less,
never more.

## Runtime agreement

`crates/solid_equiv/tests/jsx_no_script_url.rs` compiles 203 probes (18 as a file TypeScript
checks, with a type layer that reports nothing: the local `const`s, the dead paths, the misses
of #244; 20 of code that never runs and its twins, also in the development build) with this
compiler and
renders them with Solid 2.0.4 in jsdom: the fresh DOM, the server's markup as the parser builds
it (the hydrating client's container before hydration) and the hydrated DOM. Every attribute is
read with its element's `namespaceURI` (an `xlink:href` with its own: the XLink attribute, or
another one) and parsed by Node's `URL`: a reported probe holds a
`javascript:` URL in a URL sink in at least one run; a silent safe probe in none; a silent missed
probe (a documented false negative) in one. The reviews' reproducers and the implementer
checklist's probes are among them.

## Not reported (false negatives by design)

- A component's prop where any step above is not proven: a component other modules may
  render, a site with a spread of a binding or a `__proto__` attribute, a parameter used
  otherwise than by member reads (`merge`, `omit`, a rest pattern, a method call) or read
  outside a container's whole value (`const t = props.title`, `onClick={() => use(props.to)}`,
  even where it decides nothing), a sink under any condition or component element of the
  component, a site under one in its own function (`<Loading>`, `cond() && <Link …/>`), a
  site value not written in the element (`to={U}` with `const U = "javascript:x"`,
  `` `javascript:${code}` ``, `ok(u) ? u : "/"`),
  a value transformed on the way, a second level of forwarding, `children`, a
  direct call (`Link({ to })`), a member tag (`<icons.Link>`), a component file with no type
  layer where TypeScript checks it.
- An imported value the module summaries do not prove constant: a `let`, a `declare const`, a
  declaration file's, an import through a bare specifier or an alias, a cycle or an `export *`
  collision, and any import outside a project host (a compile has no summaries). A project
  host (the CLI, the language server) reads an exported `const` folded to a string from the
  declaring module's summary (D8's `const` lines, `values::Outside`) and reports
  `import { U } from "./urls"; <a href={U} />` where `U` is `"javascript:…"`, in a file
  TypeScript does not check: where it may, the declaration in the other module may hold its
  error (#244).
- In a file TypeScript may check (#244): a value read through a declaration other than a local
  `const` whose value is written in it (see TypeScript above), a `const` with any comment
  before or inside its declaration (`// the link` too), a leaf whose text leaves the scheme
  open, and a value read from a `const`, or with a wrapper or a comment in the attribute, with
  no type layer or where TypeScript reports anything between the attribute and the
  declaration.
- A spread on the element; two writers of the sink in a mode that keeps both or the other
  (`href` beside `prop:href` in the DOM: the property wins; the server's markup omits it and
  keeps `href`, which is reported where the markup's namespace is known and the host says a
  server renders: in a client-only project the URL is never held); a value written at
  run time beside a property (the hydrating client keeps the property's).
- The server's markup of a root whose tag does not decide its namespace (an `isServer`-only
  `<a href>` returned as a root).
- A value whose scheme only a dynamic part decides; a fold that rests on a replaceable
  built-in; a getter or a `toString` that returns one; a `let` something writes.
- In a module opaque through `eval` (above): any value but a literal written in place, an
  element outside the result of an export no code rebinds, a forwarded prop, and everything
  where an `eval` is given anything but an inert string (a `let` the compiler folds into the
  template is missed: the URL lands).
- An element written as an attribute's value with no braces (`<Show when={false}
  fallback=<a href="javascript:x" />>`): not reported, though the runtime renders it (found
  in #261's probes, on `main` too).

## Limits (false positives shared with native elements)

Reported, though no URL lands, on a forwarded site and a native element alike:

- A sibling component that validates by throwing: `<div><AssertSafe url={props.to} /><a
  href={props.to} /></div>`, or natively `<div><AssertSafe url="javascript:x" /><a
  href="javascript:x" /></div>`. The render throws, so nothing is mounted; the modes fact
  claims nothing about a call or a component that does not return. A throwing check in the
  component's own code is a use of the prop, which is silent. With an `<Errored>` around the
  validator, the URL lands and the report is true.
- `<template>` content: `<template><a href="javascript:x" /></template>` (or `href={props.to}`
  forwarded there) is inert, never rendered as a live element.
- A call that throws before the site or the element (`invariant(false); return <Link
  to="javascript:x" />`, natively `… return <a href="javascript:x" />`) where the callee is
  not a local function proven never to complete (an import, a parameter, a reassigned
  binding): the dead-code fact claims nothing about it.

## Cost

One pass over each element's attributes against a word list (no allocation, nothing asked
for an element with no candidate), then the value gates: a string written in place is judged
with no fact, any other value through the constants alone (result leaves and starts, kept by
node). Only a value that may be a script URL asks for the call graph's identity, the render
facts (planned once per module, on first use), a hash lookup per mode for the sink's writers
and the mode facts' binary search. The corpus gate's total moves by +0.043% against main on
the same machine (macOS: main +0.211%, this branch +0.254% over the Linux baseline). Linear:
`tests/jsx_no_script_url.rs::linear` (many URL attributes, many attributes on one element, a
long concatenation, a template of many substitutions, a chain of `const`s, many sites of a
forwarding component, many forwarded keys at one site) and the catalog's `script-url-*` shapes
(elements, a template, repeated attributes, a `const` chain, components forwarding a prop
through n levels, n sites of a forwarding component, n forwarded keys, imports). A forwarded
prop costs nothing until a component tag passes a value the constants judge a script URL; then
the module is walked once for its forwarding reads, and each component's only-forwards test
and each key's site writers are computed once.
