# `event-handlers`: what TypeScript leaves, decided by the compiler's event rule

`solid/event-handlers` (eslint-plugin-solid's id, `error` in `v2-strict`) reports a
handler-like attribute on a native element that Solid 2 does not bind as one, from the
compiler's own rule (`on` and an upper-case letter is a listener for the rest, lowercased;
anything else an attribute): `onclick={fn}` (its source text written as an attribute, never
run), React's `onDoubleClick`/`onClickCapture` (events no browser fires), a constant bound as a
listener because the element has a spread (it throws, unless a later spread supplies the
handler). Solid 2.0.4's dev build warns about the first at run time
(`lowercaseEventAttribute` in `web.dev.js`: a function given to an `on…` attribute, in the
browser, once the code runs); the rule is its static counterpart, in server code's HTML and
in code that never ran too, narrowed to the names that are events.

**Which names.** Any lower-case `on…` name holding a function: an event Solid's JSX types
declare (`onclick`, `oninput`, 143 names) or a React spelling (`ondoubleclick`,
`onclickcapture`), fixed to its handler; any other (`once`, `only`, `onfoobar`: eslint-plugin-solid
0.20.1's invalid #1 and #18, proven on Solid 2.0.4 by the 2026-12-09 evaluation: the attribute
holds the arrow's source, a dispatched `foobar` runs nothing) reported with no fix, whatever the
author meant the name as, but on a custom element (its code may read a property). **Fixes** only where the rename keeps the author's handler: no spread other than an
object literal on the element (`{...props}` may carry the handler, which `onClick` after it
would replace, or `onclick` beside it run as well), and not SVG animation events
(`onbegin`/`onend`/`onrepeat`: Solid binds `onEnd` to `end`, the browser fires `endEvent`, so
the message points to a `ref`). Elsewhere the case is reported without a fix. Server-only code
is left out by every rule (`CheckCx::report`).

**Universal renderers (#147).** A universal renderer's element (`<mesh onDoubleClick={h}>`
for a Three-style renderer) receives its props as written: no attribute, no browser event, and
a renderer may use React's spellings. The rule is silent there: under the compile's
`universal` option, the project's `render.generate` (`"universal"`, or a tag a `{ dynamic }`
list leaves out), the output mode the root's Vite config passes Solid's plugin
(`solid({ solid: { generate: "universal" } })`, read where `render.generate` is unset), and,
the mode unknown, on a lower-case name without a dash that no HTML, SVG or MathML element has
(`mesh`, `box`: an `HTMLUnknownElement` in a DOM build).

**TypeScript first.** With `@solidjs/web` 2.0.4's JSX types, in a file TypeScript checks (tsc
6.0.3): `onclick={fn}`, `onclick="code"`, `onDoubleClick`, `onClickCapture`, `on:click` are
TS2322 (undeclared), `onClick="code"`/`{5}`/bare/`{null}` TS2322 (not a handler type); a JSX
`checkJs` file the same. TypeScript accepts: an object literal spread's undeclared props
(`{...{ onclick: fn }}`), every attribute of an element with an `any` spread (`{...props}`,
`props: any`), a custom element declared `any`, and any JavaScript it does not check. The rule
reports only there (the `any` spread asked through the type layer, `Ask::Any`, a gate). Which
files TypeScript checks is read as TypeScript reads its pragmas (`solid_semantic::pragmas`: `//`
comments before the first token, directives included, the last one wins): `/* @ts-nocheck */`,
a pragma after `"use client"` or an earlier `@ts-nocheck` overridden by `@ts-check` leave a
`.tsx` file checked, and the rule silent. The declared-name table ignores the element, so
`<div {...{ onEnd: "x" }} {...rest} />` counts as checked by TypeScript: a miss, never a false
report.

**The coverage fact in every channel.** The host says whether TypeScript checks a pragma-less
`.js`/`.jsx` (`TypeScope`, three-valued): `solid-check` and the language server from every
config of the workspace and the import graph, napi `check`/`transform` from the `checkJs`
option, which the Vite plugin fills per module from the workspace's configs (`checksJs`:
`null` where only a checking program's import could bring the file in). Unknown, the rule reads
the file as checked (merge gate B3: before the option, the Vite plugin's `checks` repeated
TypeScript's TS2322 in a `checkJs` project; gate2-pr32 §1: an ancestor search cannot prove a
file unchecked).

**Fixes that meet.** A rename is withheld (the report kept) when another finding on the element
renames to the same name, or the target is on the element in any ASCII spelling (`onCLICK` binds
`click` as `onClick` does): `ondblclick={h} onDoubleClick={alt}` would otherwise become two
`onDblClick` under a fix-all, dropping `h` (merge gate B2). The names, and which names a later
object literal spread sets, are one hash map per element, built on first need: 32k attributes
on one element stay linear (merge gate B1).

**Known misses** (the merge gate's, run against the oracle; not blocking):
- `.tsrx` with `// @ts-nocheck`: `onclick={h}`/`onDoubleClick={h}` are silent (the same `.tsx`
  reports); a `.tsrx` with an `any` spread is silent (no content mapper for the type layer).
- An object literal spread's template-literal computed key (``{...{ [`onclick`]: h }}``) and a
  getter (`{...{ get onclick() { … } }}`): silent (only static `Init` keys are read).
- The bound form with a value not known to be a function (`onmousedown={[bound, 7]}`, `bound`
  a global): silent, as any value the facts do not know to be a function.
- A component forwarding its props, React spellings on custom elements, aliases and props:
  silent, as above.
- Not counted as false positives: `h.toString = () => "go()"; <div onclick={h}>` is reported
  although the attribute's text runs (only by overriding `Function.prototype.toString`; the fix
  behaves the same); `onClick="go()" {...p}` where `p` always supplies `onClick` is reported
  with "unless the spread after it supplies" (the constant is dead, and throws whenever `p`
  lacks it); the fix of `onMouseDown={true}` beside a spread gives an empty inline-handler
  attribute, which is what the compile without a spread writes anyway.

**Behaviour first.** Decided against a runtime oracle (the rule's fuzzer: each form compiled by
this compiler, run on Solid 2.0.4 in jsdom, DOM and SSR → hydration, events dispatched): the
plugin's `onClick="code"` without a spread behaves exactly as `onclick="code"` (the compiler
writes it into the template; the browser lower-cases it: an inline handler), so it is not
reported; with a spread it is bound as a listener and throws on every click, so it is.

**Real apps** (codeimage `bba0b86`, smail `bcd543d`, the corpus: 6,698 files): 0 reports. The
corpus has 49 lowercase `on…={...}` (39 `onclick`) and one `onDoubleClick` (mostly
solid-primitives' dev playgrounds, written for Solid 1), all in `.ts`/`.tsx` files: TypeScript's errors with Solid 2's types,
so not reported. Injected (every handler of the 886 files with one lowercased, under
`// @ts-nocheck`; measured before the review's narrowing, which only drops fixes and names no
event): 2,828 sites, 911 reported (612 inline functions, 298 function bindings, 1
bound form), all at an injected site; the rest are components' props, or values the facts do
not know to be functions (props, call results), which may be an inline handler's code.

**Cost.** The rule reads only elements with an `on…` attribute or an object literal spread (a
name check first), and the value origins only for such an attribute. `solid-check --no-cache`,
the same release binary with the rule on and off (`--rule solid/event-handlers=off`), CPU over
21 interleaved pairs: codeimage 190.0 / 190.0 ms (paired median +0.0 ms), the corpus 790.0 /
810.0 ms (−10.0 ms): inside the noise (`time`'s 10 ms resolution, load average 27–47).

**The last writer** (review-a B3, review lane-a B5, F2). Only the last writer of an attribute
or a listener is what the element keeps, in the compiler's order (`solid_check::writers`, one
table per element, shared with `solid/no-accessor-as-prop`): the compile keeps the last
attribute of an exact name; with no spread the template's statics come first
(`<div onfoo={h} ONFOO="x">` keeps the function, reported), with one every attribute and key is
a merged prop in source order (`{...{ onClick: 1, onClick: h }}` binds `h`; a nested literal
spread's keys and a `const` object's are read); an HTML element folds case, an SVG element
does not; `prop:onfoo` writes an expando, no attribute. A constant or React spelling is
reported only where it is the listener's last writer and not `null`/`undefined` (no listener is
bound then: `{...{ onDoubleClick: h }} {...{ onDoubleClick: null }}` binds nothing). A listener
spelling (`onClick`) binds a listener and writes no attribute, so it never replaces one. A `ref`, a
spread the rule cannot read or code outside the element withdraws a report base makes only where
it is a proven writer of the name (the base floor, review 6); the report of an undeclared `on…`
name (one base never made) needs the program scan's fail-closed proof that no code writes it
(`CheckCx::outside_writers`), and a spread key that is no attribute name
(`"title "`: `setAttribute` throws) leaves every later name unknown (review 3 nit).
