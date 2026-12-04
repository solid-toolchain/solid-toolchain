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
