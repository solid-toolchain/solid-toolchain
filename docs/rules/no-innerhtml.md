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
<div innerHTML="<b>x</b>" children={null} />      // conflict: SSR writes only the `children`
<div innerHTML=""><b>kid</b></div>                // conflict: the browser clears the children
<div innerHTML="<b>x</b>">{null}</div>            // conflict: the browser keeps innerHTML
<div innerHTML="<p>Hello</p>"><p>kid</p></div>    // client-only build: overwritten, the kid never shows
<p innerHTML="Hello" />                           // not HTML; fix: textContent="Hello"
<div innerHTML={DATA.body} />  // keep(DATA), or DATA.body = props.body, exported or not: dangerous
<div dangerouslySetInnerHTML={{ __html: H }} />   // React's form (where TypeScript accepts it)

// Not reported:
const H = "<b>x</b>"; <div innerHTML={H} />       // a constant
<div innerHTML={c() ? "<b>a</b>" : "<i>b</i>"} /> // every value a constant
<div innerHTML={c() && "<b>a</b>"} />             // `&&` gives its left side only when falsy
<div innerHTML={ICONS.home} />                    // closed data no code writes (Calls::data)
<div innerHTML={NESTED.home} />                   // per key, beside `inner: {}` or `f() {}` (#65)
<div innerHTML={SHARED.home} />  // export const SHARED = {...}, no local write or escape
<div innerHTML={(["<b>x</b>", "<i>x</i>"] as const)[0]} />  // an array of literals, read once
<div innerHTML="<b>x</b>">{/* c */}</div>         // no conflict: a comment is no child to SSR
<div innerHTML="<b>x</b>">
</div>                                            // no conflict: nor is white space across lines
<div innerHTML="<b>x</b>"><b>x</b></div>          // no conflict: both print the same markup
<div innerHTML="">{null}</div>                    // no conflict: both print nothing (#73)
<div innerHTML={props.html}><b>kid</b></div>      // dangerous only: the value may print the kid
<div innerHTML="<b><i>x</i></b>"><b><i>x</i></b></div>  // not proven to differ: nested
<div children={null} innerHTML="<b>kept</b>" />   // no conflict: both modes keep innerHTML
<div innerHTML={html} />  // html: () => string   // TypeScript's TS2322
<Box innerHTML={props.html} />                    // a component's prop
if (false) v = <div innerHTML={props.html} />;    // never built (#263): every kind
<Show when={false}><p innerHTML="Hi" /></Show>    // never built: Solid's literal control flow
if (isServer) v = <div innerHTML="<b>x</b>"><i>k</i></div>;  // no conflict: no client builds it
```

## Code that never runs (ruling M, #263)

Reported unless the facts prove the element is never built (`CheckCx::dead`, research D0–D4):
a path the build folds away (`if (false)`, `isServer`), code after `return`, `break` or a
certain throw (`null.x`, a call of a function that always throws), a function never called,
the parts of `<Show>`, `<Match>` and `<For>` with a literal condition that are never read, a
slot a local component never reads, an empty array's callback, a function value replaced before
any read (S8), a function literal passed to an object literal's own method that an arrow
ignoring its parameters replaces (S9), a generator whose result is discarded. Not "proven to
run": an `innerHTML` in a component that may be rendered is the sink, whoever renders it. The
conflict and `prop:innerHTML` (a client property) are what the browser writes, so they are silent where
the client build never builds the element; `innerHTML`'s dangerous value, text written as HTML
and React's form reach the server's markup too, so they are silent only where neither build
builds it. Each dead form beside its twin a token
apart, run under Solid 2.0.4 (`dead_forms_never_build_the_sink`): the dead one's element is in
no run of the dead build, the twin's in every run, reported.

A module whose body never completes (a certain throw at module scope) has its exports counted
as never called only where nothing can read its bindings once its body fails
(`CheckCx::sealed`):

- the host attests that Vite compiles it with Solid's own renderer (`generate` DOM, SSR or
  both, no `moduleName`, no plugin but known ones; never a test runner's module). Vite's loaders
  rethrow a failed module to every later import. Webpack under its defaults
  (`output.strictModuleErrorHandling: false`) hands a later import, a second lazy route, the
  exports of a module that threw, with no cycle. Under a custom renderer the compiler adds an
  import of the project's renderer module to every module with JSX;
- the module is in no import cycle: it imports only Solid's own packages (their identity proven
  by the host), and its text holds no `import.meta.glob`, `require` or `webpackContext`. A
  stylesheet or an asset counts as a project module: Vite resolves `./theme.css` to
  `./theme.css.ts` where no `theme.css` exists, and an alias may send `./logo.svg` to a script. In a cycle another module evaluates first: it may call an exported function
  declaration (hoisted, `export default function` included) before the throw, or defer a call
  that runs an `export const` arrow once the body has evaluated its declaration.

Elsewhere no export is dead but one the throw keeps from being created (an arrow declared
after it). Probed in Node with real import cycles (`dead_cycle_runs_an_export`).

Still reported though it never runs, where no fact proves it (the bank audit's rows): an empty
array's callback holding an `innerHTML` attribute, and a function handed to a `forEach` or a
`call` the module replaced (S9): F4 takes no built-in prototype as intact in a module that
writes markup, which may run code (one could freeze `Array.prototype`, and the replacement
would throw instead).

## The premise of "dangerous"

Security parity with the plugin: markup that may come from outside the program is the sink, and
no rule can tell a safe dynamic value (a sanitizer's result, a prop the app always fills itself)
from an unsafe one. A value is **static**, and not reported, only when every value it can
give is a literal this module writes, through bindings nothing outside the module can reach
(`CheckCx::written` is `Constant`):

- every result leaf (`&&`, `||`, `??`, `?:`) is known to the constants (literals, templates and
  operators of them, never-written `const`s), or is the result only as no string but `""` (the
  left of `&&`: `false`, `0`, `""`...), or reads closed data no code writes (`Calls::data`: a
  `const` data literal never written, passed on or converted; FACTS2 D), or reads once an array
  of literals written in place;
- a literal the constants do not hold is still text the program writes: a string past 8 KiB (in
  place, or a `const` bound to one), and a `+` or template of such. Its operands are read too,
  so a long text hides no dynamic operand beside it (`LONG + read()` is reported).
- or a leaf is a module-closed literal (ruling P, `solid_semantic::module_closed`), proven by
  construction, each a primitive literal (a string, a number, a boolean, `null`, a template with
  no substitution):
  - a **signal**'s read `get()`: a proven Solid `createSignal(seed)` (not the function form,
    no argument spread), its seed a literal or a primitive the constants know (`const A =
    "<b>a</b>"`), destructured in place as `const [get, set]` or `const [get]` (no tuple
    binding, no rest), every use of `set` a direct call given nothing or one such value
    (through parentheses and TypeScript's `as`, `satisfies`, `!`; `set(c ? A : B)` over
    `const` literals; never a function, an array or a replaceable built-in's result), never
    an updater, never passed on (`onChange={set}`, `ref={set}`), exported, aliased or `.call`ed;
  - a **store**'s member `store.key`: a proven `createStore({ key: literal, … })` given only that
    object literal (plain static keys, no getter, method, computed key, `__proto__` or spread;
    each value a literal or a primitive the constants know, `{ html: A }`, `{ html }` of a
    `const`; a nested object is not followed),
    destructured as `const [store]` (no setter bound), every use of `store` a read written
    `store.key` of one of its keys: never written, passed (`unwrap`, `snapshot`, `createStore`,
    `createProjection`, `reconcile`), aliased, exported, returned or spread;
  - a **local function**'s call `f(…)`: bound by `const` or a function declaration never
    written or redeclared, not exported, `async` or a generator, every `return` a literal,
    nothing, or a value static by these rules whose leaves are constants, closed data, a
    closed signal's read or a closed store's member (`return on ? html() : A`; a call of
    another local function is not followed);
  - a **forwarded prop** `props.key`, where Solid compiles the module's JSX: the component only
    forwards (`CheckCx::props_forwarded`), is not exported nor used as a value (`<Dynamic>`,
    `lazy`, a call), and every site is a tag of this module that gives `key` a string, a bare
    attribute, or a value static by the shapes above, with no spread and no namespaced or
    `__proto__` attribute; a site may pass another component's prop that is closed in turn
    (`<Html content={props.body} />` in a `Card` that only forwards and whose every tag gives
    `body` a closed value), up to 32 components deep, never a prop that rests on itself; a
    `mergeProps` default is not followed).

  Solid 2.0.4 gives a plain signal and a setterless store no other writer, and nothing
  serializes a plain signal across hydration (`solid_equiv/tests/no_innerhtml.rs`,
  `module_closed_literals`). Not in an opaque module (`eval`, `with`), and not `.join` of a
  literal array (it needs `Array.prototype` intact).

What comes from elsewhere is reported (`Written::Dynamic`): a prop, a call, an import, a `let`
(each unless module-closed, above),
a member of data some code of the module writes with a value from anywhere, JSX. What the
facts do not answer is not (`Written::Unknown`, #73 and #65): an opaque module (a classic
script, `eval`, nesting past the depth gate) and a leaf the constants do not fold. The value
may be the program's own text there, and a report would claim an input the facts do not show.
The #316 exception covers a global read (`location.hash`, `window.name`) in the own code of
a function the module exports. The read can be the value or an operand of a `+` or template,
through parentheses, TypeScript wrappers or a comma's last operand. The reachability facts
must show the read runs when the function is called in a build where the module can load.

The module must be opaque solely because of eval calls with literal first arguments, each
inert (`CheckCx::evals_inert`). The checker parses each string or no-substitution
template, up to 256 bytes of decoded source, as a script and as strict code. Only
expressions of literals, globals (names the module binds nowhere; not `undefined`, `this` or
`arguments`), their properties, calls of them, a plain `=` to a global's property, arrows over
their own parameters, `!`, `void`, `typeof`, `===`, `!==`, `&&`, `||`, `??`, `?:`, commas,
arrays and objects qualify, valid as strict code too, so any declaration, any assignment but a plain
`=` to a global's property (`eval("document.title = 'x'")` still qualifies), a name of one
of the module's bindings, code that can certainly throw (`eval("throw 1")`,
`eval("null.x")`, `eval("010")`, a call of a local function that always throws), an argument
the checker cannot parse, or another dynamic-code trigger withholds the report. So
`eval("1")` qualifies and `eval("let x = 1")` does not. A top-level
`eval("var location = 1")` can shadow the global in sloppy bundle output, which is why the
rule checks the script even when the input is an ES module. A string that throws stops the
module before the export can run.

The function must be an exported `const` or an anonymous default export, not a generator:
even strict eval can assign to an exported function declaration, including
`export default function C`. Global mutations such as installing a getter follow the same
treatment as ordinary global mutations.

A member of the module's own data literal stays reported when the literal is
exported (another module may write it), passed on (an alias, a call, `Object.assign(data,
...)`), or written with a value from anywhere, a template or `+` of a prop included: the
module's own code may write through it (`data.body = props.body`, ``data.body =
`${props.body}` ``, `const m = data.inner; m.html = props.html`). Policy:
zero false positives, an unknown stays silent; the price is a miss where the facts are blind
(below).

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
| Is every string the value can produce written by the program, or may one come from elsewhere? | `CheckCx::written` (`solid_semantic::written`: `Values::each_leaf`, `Calls::data` per key, `Values::long_text`), `Unknown` with its reason (silent) |
| Does TypeScript reject the attribute? | `Ask::Rejected` (TS2322 anywhere in the attribute: at the name, or at the value for `() => string`), as a gate (`report_where_accepted`) or, for a string written in place, not (`report_unless_rejected`) |
| Which content writers does each mode keep, and drop? | `Writers::of(Sink::Content)`: `planned`, `kept`, `children`, `reasons` |
| What do the JSX children print? | `Writers::children_markup` (`print::children_markup`: text, bare plain phrasing elements, folded expressions, `null` and booleans; or the reason nothing is known) |
| Does the value leave other content than the children? | `print::content_differs` (both in the children's grammar, in ordinary content: different text) |
| Does a constant written as HTML leave what `textContent` leaves? | `print::markup_text`; `print::ordinary_content` for the element |
| In a client-only build, does `innerHTML` replace the JSX children? | `Effective::content` (`ContentWriter::Attribute` over static children: the compiler's template, then the property write), `Writers::static_children`, `solid_html::content::same_tree` |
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

Reported only where the two are proven to differ (#73). What the server's children print is
known (`Writers::children_markup`): text with no `<` or `&`, bare `span`, `b`, `i`, `em`,
`strong`, `code` and the like holding only text, expressions the compiler folds into the
markup (`{0}`, `{TEXT}`, `children="plain"`: the template's text, which `innerHTML` replaces),
and `null` or a boolean (`{null}`, `children={false}`: they render nothing, and `insert`
leaves the content as it is). Every value the attribute can hold is a constant (or each of a
choice of constants) whose text (`null` none, `undefined` and numbers as JavaScript prints
them) is in the same grammar, in an element of ordinary content, and not the children's text
(`print::content_differs`): the fragment parser builds that grammar as written, and it has one
spelling per tree. Everything else is silent, as the contents may agree: a value from
elsewhere (it may print the kid), an expression child or a component (the browser inserts it
beside `innerHTML`; the two then differ only by escaping, and agree for text), nested or
attributed markup, another spelling (`<b >x</b>`), `<table>`. One question per element: with n
`innerHTML` attributes on it, the last the browser keeps is the one reported.

This compiler's server writes `innerHTML` beside a comment or white space across lines (they are
no JSX children to it), so sol-pr20's whitespace case is no conflict here.

## Children overwritten

In a client-only build (the host's render configuration: `generate: "dom"`, `hydratable: false`,
no server render, as a `solid-check.json` states it) the fresh client is the only build. The
compiler writes static JSX children into the element's template, clones it, then writes the
`innerHTML` property, which replaces them:

```js
var _tmpl$ = _$template(`<div prop1 prop2=2><p>Child element content`);
var _el$ = _tmpl$();
_el$.innerHTML = "<p>Hello</p><p>world!</p>";
```

A compiler fact (`solid_plan::effective`: the DOM's content writer is the `innerHTML` over
static children; `solid_compile/tests/inner_html_over_children.rs` pins the output) says so,
and the rule reports the children overwritten, where the conflict above did not report, when:
the write is final (`Fate::Final`: a value known at compile time, no `ref`, directive, spread or
custom element anywhere in the module) and not in the markup; the element is of ordinary
content, or a `<textarea>` holding only text, and built as an HTML element; every JSX child is
static (`Writers::static_children`: text, strings the compiler folds, attribute-free `span`,
`b`, `em`, `code`, `br`, `img` and the like, and `div` or `p` where no `p` is open, which the parser keeps where written); and every
value builds another tree than the children (`solid_html::content::same_tree`). The children
are compared as the template's parser reads them, after the element's start tag: a `<pre>`, a
`<listing>` or a `<textarea>` drops one leading newline there, which `innerHTML`'s fragment parse
keeps (review B4); a line feed in the value is the property's text as it is (any other control
character is not judged). A `<textarea>` is raw text (RCDATA) to both parsers: each side leaves
one text node or none, so where neither holds `&`, `<`, a carriage return or a NUL the trees
differ exactly where the texts do (second re-review of B: twins `jsx-leading-newlines` and
`textarea-overwrite`, both compilers, dev and prod; its `value` follows the text).
Eslint-plugin-solid's invalid #5, #6 and #7 are these reports.

```jsx
// solid-check.json: a client-only build
<div innerHTML="<p>Hello</p><p>world!</p>"><p>Child element content</p></div>  // overwritten
<div innerHTML="<p>Hello</p>">{"Child text content"}</div>                     // overwritten
<div innerHTML="<p>kid</p>"><p>kid</p></div>       // silent: the same tree
<pre innerHTML="<b>x</b>">{"\n"}<b>x</b></pre>    // silent: the template drops the newline
<pre innerHTML={"\n<b>x</b>"}><b>x</b></pre>      // overwritten: innerHTML keeps it
<textarea innerHTML="x">y</textarea>               // overwritten: its text is now x
<textarea innerHTML={"\nx"}>{"\nx"}</textarea>     // overwritten: "\nx" against "x"
<textarea innerHTML="x">{"\nx"}</textarea>         // silent: both leave "x"
<div innerHTML="<b>x</b>">{props.kid}</div>        // silent: an expression, inserted after
<div innerHTML="<b>x</b>">kid{null}</div>          // silent here: `{null}` is still inserted
<p innerHTML="<b>x</b>"><div>kid</div></p>         // silent: the parser moves the div out
<div innerHTML={c() ? "<b>x</b>" : null}><p>k</p></div>  // silent: not final
<div textContent="x"><p>kid</p></div>              // silent: the compiler drops textContent
```

`crates/solid_equiv/tests/no_innerhtml.rs` (`children_overwritten_in_the_fresh_dom`) holds the
reports to Solid 2.0.4: the fresh DOM holds the value's markup and none of the children; the
same-tree probe holds the same markup.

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

`crates/solid_equiv/tests/no_innerhtml.rs`: 156 probes under Solid 2.0.4 (DOM, SSR, hydratable
SSR, hydration), 136 observations and 20 pairs, all held. A payload routed through every source
the module does not write (the props, a `let` and data another function writes, both set at
load) reaches the fresh DOM, the server's markup and the hydrated DOM exactly where "dangerous"
is reported, under every literal type above (`.tsx` probes) and beside a text too long for the
constants; every reported conflict's DOM and server markup differ (`""` and `null` beside
children that print among them, `{null}`, `{false}`, `{TEXT}`, `children="plain"` beside markup,
`0` and `undefined` beside `{null}`, a choice of constants), the silent shapes that agree do
(the same markup, `""` beside `{null}`, `{undefined}`, `{false}`, `{[]}`, nested or attributed
or respelled markup, `{H}`, a component), and the silent shapes that differ are recorded as
misses (a dynamic value or child, `{undefined}`, a choice with one agreeing outcome); each `textContent` fix runs as a pair with no difference, and each
refused one, applied by hand, differs (`&amp;`, `""`, `0`, `\r\n`, `<table>`, another content
writer, and the five `ref` and spread observers); React's form is the `[object Object]`
attribute in every run. `dead_forms_never_build_the_sink`: 60 probes, six dead forms (`if
(false)`, `<Show when={false}>`, after `null.x`, a function never called, a slot never read,
`isServer`) and their twins, each with the five sinks (`prop:innerHTML` too): the rule's verdict, and whether the
element is in the fresh DOM and the server's markup (plain and hydratable), all held.

## Results

| Input | solid-check |
| --- | ---: |
| in-repo inputs (`checks.golden`, compile checks, no type layer) | 8 (7 dangerous in unchecked `.js`/`.jsx` fixtures, 1 not HTML beside a spread) |
| corpus (8 repositories, 5,384 files), typed and untyped | 0: no `node_modules`, so TypeScript has no Solid JSX types and every gate is unknown |
| the corpus's 11 files with `innerHTML`, typed, Solid 2.0.4's types linked | 11 dangerous |

The 11 corpus reports by hand: 10 are props, remote data or a `children` prop (`props.item.content`,
`props.comment.content`, `user()!.about`, `marked(body())`, `props.note.body || ...`,
`note.body`, `scriptSrc()` built from options, tanstack's `children` twice and `children + ";..."`);
1 is a call's result typed `string` (`serializedPatch` in solid-start's
`PatchVirtualDevStyles.tsx`, the function's own source text: static in fact, but no fact proves
a call's result). The twelfth site, a markup string literal, is silent.

#73/#65 removed 15 in-repo reports: the Babel plugin's `conditionalExpressions` fixture in its
seven copies, a classic script (opaque to the constants), whose
`innerHTML={state.dynamic ? <Comp /> : <Comp />}` (always JSX) and
`innerHTML={state.dynamic ?? <Comp />}` (a global's member: a miss) the facts say nothing of;
and the conflict of `innerHTML={props.html}` beside `text` (the value may be `text`). The
corpus count did not move (398).

## Not reported (false negatives by design)

Follow-ups: #73 (and #66 item 1, #53).

- `innerHTML` set through a spread (`{...{ innerHTML: x }}`), a `ref`, or a component's prop.
- `allowStatic: false` (report every `innerHTML`).
- What the facts do not answer (#73, #65): any value in an opaque module (a classic script,
  `eval`, past the depth gate), even a prop. A global read in an exported function qualifies
  for the #316 exception above when every literal eval is inert.
  A `const` the constants do not fold also stays silent.
- A conflict the facts do not prove: a value from elsewhere, an expression child or a
  component, `{undefined}`, nested or attributed markup, a choice one of whose outcomes agrees,
  a number (its text is not computed here: `1000000000000000.25` prints `1000000000000000.2`),
  an element outside a short list of ordinary ones (`div`, `p`, `section`, the headings, `li`,
  the plain phrasing tags...: not `pre`, `textarea` or `listing`, whose leading newline the
  parser drops, nor `option`, `select` or anything inside an element whose content the parser
  filters), an element with a `ref` (it may write the content itself), and genuine conflicts
  the grammar does not cover (`<div innerHTML=""><b><i>child</i></b></div>`,
  `<div innerHTML="<p>html</p>"><b>child</b></div>`) (#66 item 1: the content row of `print`).
- In a file TypeScript may check, anything with no type layer but a string written in place
  (the compile's own checks, the Vite plugin), or where TypeScript reports TS2322 in the
  attribute, even inside its value.
- A `prop:innerHTML` beside children or another `innerHTML`: a client property is the client's
  alone by design (the server never writes it).
- Markup the parser moves or drops by the element's context (`<table innerHTML="<p>x</p>" />`,
  a void element): no children are involved, and no fact models the parser's tree.
- "Not HTML" for a string with `<` or `&` that parses as text anyway (`a < b`), a falsy value,
  booleans and `null`, a `<table>`, `<select>`, `<template>`, raw text, void or custom element.

## Reported though it may be harmless

- An imported `const` the module summaries do not prove, a literal-typed prop, a call that
  always returns the same text: their text comes from another module, a caller or a call
  (above), which the rule cannot tell from outside text.

## Cost

One pass over the element's attributes. The text fact per `innerHTML` value (the constants'
leaves, kept by node; a member chain walked once; each operand of an unfolded `+` or template
once). The render facts are asked only for a `textContent` fix candidate (O(1) per attribute)
and, once per element, a conflict candidate (JSX children or a `children` attribute beside
`innerHTML`): a hash lookup per mode and one pass over the content writers; what the children
print is built with the writers, two levels of an element with a content property. For an
element with one of the three, the dead-code fact (built once per module on the first ask,
then binary searches). The rule's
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
