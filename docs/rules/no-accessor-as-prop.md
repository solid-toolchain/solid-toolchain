# `no-accessor-as-prop`: the rename and the TypeScript scope

`solid/uncalled-signal` is now `solid/no-accessor-as-prop`, eslint-plugin-solid's id for the
same check (the old id is no longer a rule; the other five already had the plugin's names). It
no longer duplicates TypeScript's check (ARCHITECTURE.md D12): in a file TypeScript checks, an
attribute Solid's types declare (`class`, `title`, `aria-*`, any plain name) is left to
TypeScript, unasked; `data-*`, `attr:` and `bool:` are reported as before; another hyphenated
name asks whether TypeScript accepts a function there (`Ask::AcceptsFunction`, a gate). A
JavaScript file TypeScript does not check keeps the facts-only behavior. Before (`1585ef1`)
against after, the same three inputs, JSON compared rule by rule with fixes:

| | codeimage | smail | corpus |
| --- | ---: | ---: | ---: |
| diagnostics (fixes) | 15 (9) → 15 (9) | 2 (2) → 2 (2) | 453 (389) → 453 (389) |
| `no-accessor-as-prop` | 0 → 0 | 0 → 0 | 0 → 0 |
| questions asked (files) | 745 (137) → 24 (21) | 17 (6) → 6 (5) | 320 (196) → 209 (157) |
| of them `accessor` / `array-map` / `accepts-function` | 745/0/0 → 24/0/0 | 16/1/0 → 5/1/0 | 172/148/0 → 61/148/0 |
| tsrs session, cold | started → started | started → started | started → started |

No diagnostic moved, so none to review. The questions dropped are the ones this rule asked
about bindings set as typed attributes (codeimage's class names and ids, all answered no):
TypeScript already checks those. The session still starts cold on all three, for
`reactivity`'s and `prefer-for`'s questions; warm, smail and codeimage answer everything from
the cache and start nothing, as before. No hyphenated attribute other than `data-*`/`aria-*`
holds a bare binding in any of them, so `accepts-function` is never asked.

`solid-check` time (release, best and median of 6 interleaved rounds, the machine shared, load
average 12–17) and peak memory:

| | cold before | cold after | warm before | warm after |
| --- | ---: | ---: | ---: | ---: |
| smail | 46 / 48 ms, 85 MB | 44 / 48 ms, 85 MB | 16 / 17 ms, 12 MB | 15 / 15.5 ms, 12 MB |
| codeimage | 215 / 224 ms, 232 MB | 164 / 171 ms, 219 MB | 31 / 32.5 ms, 25 MB | 29 / 31.5 ms, 23 MB |
| corpus | 587 / 614 ms, 311 MB | 518 / 542 ms, 297 MB | 211 / 222 ms, 133 MB | 181 / 186 ms, 128 MB |

(The corpus's warm runs ask a few questions again before and after: 55 → 13.) Codeimage's cold
run is faster by the 721 questions no longer asked.

## Universal renderers (#147)

A universal renderer's element receives its props as written (a function prop is the
renderer's to read, never an attribute), so the rule is silent there, as `event-handlers` is:
under the project's `render.generate` (`"universal"`, or a tag a `{ dynamic }` list leaves
out), the output mode the root's Vite config passes Solid's plugin (read where
`render.generate` is unset), and, the mode unknown, on a lower-case name without a dash that
no HTML, SVG or MathML element has (`<mesh title={count}>`).

## Functions written as attributes (lane A, 2026-12-09)

eslint-plugin-solid 0.20.1's invalid #2 and #3, proven on Solid 2.0.4 (runtime twins on the
official compiler and ours: `title` holds `() => "hello"`, the function's source text):

```jsx
const getTitle = () => "hello";
<div title={getTitle} />             // reported: a function, written as the value, never called
<div title={() => "hello"} />        // reported
function label() { return "a"; }
<div title={label} />                // reported

<div title={getTitle()} />           // fine
<div onClick={getTitle} />           // `solid/event-handlers`' (any `on…` name)
<div ref={getTitle} />               // fine: a ref callback
<Comp title={getTitle} />            // fine: a component's prop
<my-el title={getTitle} />           // fine: a custom element's property may hold a function
<div class={() => "a"} />            // not checked (its helper is not read for a function: a follow-up)
```

The fact: the value origins (`Origins::holds`: a `function` or class declared, a `const` bound
to one, never written) or a function or arrow written in place. No fix: whether the author meant
its result or a handler under another name is not known. TypeScript checks `title` and every
plain name (TS2322): in a checked file the rule leaves them to it, as for a signal.

## A later writer (review-a B3)

An attribute that a later attribute of the same name (ASCII case-insensitive, `prop:` the same
name) or an opaque spread replaces is not what the element keeps: Solid applies the attributes
in the order written, the last writer winning. The rule skips it (`solid_project`'s `Writers`,
built per element on first need), as `solid/event-handlers` does.
