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

## The last writer (review-a B3, review lane-a B4, F2)

Only the last writer of a name is what the element keeps, in the order Solid 2.0.4's compiler
writes them (`solid_check::writers`, one table per element, shared with
`solid/event-handlers`; each case checked against the official compiler's DOM output):

- the compile keeps only the last attribute of an exact name (`title={go} title="x"` keeps
  `"x"`, the function never evaluated);
- with no spread, the template's static attributes (a string, no value) are written when it is
  parsed, before every dynamic write: `<div TITLE={go} title="configured">` keeps the function
  (`setAttribute` after the clone), reported;
- with a spread, every attribute and key is one merged prop, in source order;
- an HTML element's names fold ASCII case, an SVG element's do not;
- `prop:X` (an attribute or a spread key: `{...{ "prop:title": "c" }}`) writes the attribute
  `X` where its property may reflect it (not an `on…` name), after the template;
- a spread's keys are known for an object literal (duplicate keys, nested literal spreads) and
  a module `const` object literal nothing but spreads and member reads touch; any other spread
  may write any name, and the rule is silent under it.
- a `ref`, a spread the rule cannot read, and code outside the element (a page script, a query,
  another module) are writers only where proven: a signal accessor (base's report) is withdrawn
  only by a later writer the rule names; a function written as the attribute (a report base
  never made) needs the program scan's fail-closed proof that no code writes the name
  (`CheckCx::outside_writers`: no DOM query or traversal, unread file, `ref` outside the
  allow-list, ... anywhere under the root, and no code writing `title` for `title`), so
  `<div title={go} ref={(el) => el.setAttribute("title", "x")} />` is silent;
- a spread key that is no attribute name (`"title "`, `"1x"`: `setAttribute` throws on it)
  stops the element's writes there, so every name after it is unknown (review 3 nit).
