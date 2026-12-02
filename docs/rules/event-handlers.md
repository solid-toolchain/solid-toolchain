# `event-handlers`: what TypeScript leaves, decided by the compiler's event rule

`solid/event-handlers` (eslint-plugin-solid's id, `error` in `v2-strict`; a warning here like
every rule until presets land) reports a handler-like attribute on a native element that
Solid 2 does not bind as one, from the compiler's own rule (`on` and an upper-case letter is a
listener for the rest, lowercased; anything else an attribute): `onclick={fn}` (its source text
written as an attribute, never run), React's `onDoubleClick`/`onClickCapture` (events no browser
fires), a constant bound as a listener because the element has a spread (it throws).

**TypeScript first.** With `@solidjs/web` 2.0.4's JSX types, in a file TypeScript checks (tsc
6.0.3): `onclick={fn}`, `onclick="code"`, `onDoubleClick`, `onClickCapture`, `on:click` are
TS2322 (undeclared), `onClick="code"`/`{5}`/bare/`{null}` TS2322 (not a handler type); a JSX
`checkJs` file the same. TypeScript accepts: an object literal spread's undeclared props
(`{...{ onclick: fn }}`), every attribute of an element with an `any` spread (`{...props}`,
`props: any`), a custom element declared `any`, and any JavaScript it does not check. The rule
reports only there (the `any` spread asked through the type layer, `Ask::Any`, a gate).

**Behaviour first.** Decided against a runtime oracle (the rule's fuzzer: each form compiled by
this compiler, run on Solid 2.0.4 in jsdom, DOM and SSR → hydration, events dispatched): the
plugin's `onClick="code"` without a spread behaves exactly as `onclick="code"` (the compiler
writes it into the template; the browser lower-cases it: an inline handler), so it is not
reported; with a spread it is bound as a listener and throws on every click, so it is.

**Real apps** (codeimage `bba0b86`, smail `bcd543d`, the corpus: 6,698 files): 0 reports. The
corpus has 49 lowercase `on…={...}` (39 `onclick`) and one `onDoubleClick` (mostly
solid-primitives' dev playgrounds, written for Solid 1), all in `.ts`/`.tsx` files: TypeScript's errors with Solid 2's types,
so not reported. Injected (every handler of the 886 files with one lowercased, under
`// @ts-nocheck`): 2,828 sites, 911 reported (612 inline functions, 298 function bindings, 1
bound form), all at an injected site; the rest are components' props, or values the facts do
not know to be functions (props, call results), which may be an inline handler's code.

**Cost.** The rule reads only elements with an `on…` attribute or an object literal spread (a
name check first), and the value origins only for such an attribute. `solid-check --no-cache`,
the same release binary with the rule on and off (`--rule solid/event-handlers=off`), CPU over
21 interleaved pairs: codeimage 190.0 / 190.0 ms (paired median +0.0 ms), the corpus 790.0 /
810.0 ms (−10.0 ms): inside the noise (`time`'s 10 ms resolution, load average 27–47).
