# `no-unassigned-vars`

Added 2026-12-02 (`crates/solid_check/src/rules/no_unassigned_vars.rs`). A `let`/`var` read but
never assigned is always `undefined`. As in the plugin, `ref={el}` counts as an assignment. Here
it counts only where the compiler writes the element: `solid_plan::assigned_ref`, the plans' own
rule, checked against the DOM and universal output. On an element that means through `!`/`as`; on
a component, `satisfies` too. A read whose value only becomes a ref (`ref={c ? el : f}`,
`ref={[el]}`, `ref={el ?? f}`) does not count: `undefined` is no ref there, or the fallback.

Since review round 5, solid-check reports only where TypeScript checks nothing: under
`// @ts-nocheck`, and in JavaScript with no `// @ts-check` (checked only under `checkJs`, which a
single-file rule does not see; there it still leaves what `checkJs` would report: a JSDoc
`@type`, an exported `let`/`var`, a script global read in a function). In a file TypeScript
checks, its control-flow typing reports a never-assigned variable wherever a read can go wrong:
TS2454 (a type that excludes `undefined`), TS2722 (a call), TS18048 (a member read), TS7005 and
TS7034 (no type: exported, or a script global). Each earlier round chased one more of these
overlaps in checked files; the rule is now silent there instead. The cost is a documented false
negative: a variable TypeScript accepts (`let x; console.log(x);`, a `T | undefined` read as
such, `let x!: T`) is not reported in a `.ts`/`.tsx`/`.tsrx` file or under `// @ts-check`.

| Input | eslint-plugin-solid | solid-check |
| --- | ---: | ---: |
| codeimage `bba0b86` | 0 | 0 |
| smail `bcd543d` | 0 | 0 |
| corpus (5,384 files) | 1 | 0 |

The plugin's one report was solid-check's too before round 5. `solid-router/src/routing.ts:141`,
`let TempRoute: RouteContext | undefined;`, is assigned nowhere in the package, so `useRoute()`'s
`TempRoute ||` never takes it: a leftover. It is in a `.ts` file whose type admits `undefined`,
which TypeScript accepts: since round 5, one of the documented false negatives (derived, not
re-run: the rule returns before any work in a TypeScript file). Injected: the 1,066 files of the three inputs that
declare a `let`/`var`, types stripped to `.jsx` (each `ref!: HTMLDivElement` becomes `let ref;`,
371 `ref={…}` attributes), report nothing more. With every single-line `let x = …;`
initializer then dropped (2,032), both tools report the same 193. The plugin's one more is in a
function only `"use server"` code calls, where no solid-check rule reports.

A local fuzzer (3,780 cases: `let`/`var` × 9 annotations × 23 ways of writing it or not (plain,
compound and destructuring writes, `for`-`of`, `??=`, a setter called later, `eval`, a
redeclaration, refs on elements, custom elements and components through `!`/`as`/`satisfies`,
arrays, conditionals, callbacks, spreads, `<For>`) × 5 reads × component or module scope). A is
the declaration as written; R initializes it to a sentinel. Both are rendered with this compiler
and Solid 2.0.4 in jsdom (DOM development and production, SSR → hydration; after mount and three
updates; two worlds). It gave:

| Kind | | TP | FP | FN | TN |
| --- | --- | ---: | ---: | ---: | ---: |
| `.jsx` (`checkJs` off, on, `// @ts-check`: each) | solid-check | 84 | **0** | 103 | 178 |
| `.tsx` (before round 5) | solid-check | 450 | **0** | 1,277 | 2,053 |
| `.tsx` (round 5: TypeScript's) | solid-check | 0 | **0** | 1,727 | 2,053 |
| `.tsx` + `// @ts-nocheck` | solid-check | 850 | **0** | 877 | 2,053 |
| `.jsx` | eslint-plugin-solid | 91 | 21 | 96 | 157 |
| `.tsx` | eslint-plugin-solid | 1,023 | 439 | 704 | 1,614 |

`tsc` reports TS2454 (or TS7034/TS7005) at no reported variable. The first round found 82: `let x:
string | void` is reported by TypeScript, so `void` no longer counts as admitting `undefined`.
The review rounds found two more shapes, both now left to TypeScript: a JSDoc `@type` before
`export` (TS2454), and, in a `.jsx`/`.tsx` file with no import or export (a script global to
TypeScript), a top-level variable with no type that a function reads (TS7034). Round 4 added
the rest of TypeScript's flow containers for TS7034 (a class property, a method's computed key,
a namespace) and an exported `let`/`var` with no type (TS7005, under `noImplicitAny`), and
skips two sloppy-script shapes the runtime assigns (an Annex B block function, `var arguments`).
The table was not re-run: each of these only silences a report, so it can only move a TP to
an FN. Round 5's `.tsx` row is derived the same way (no report in a file TypeScript checks), and
its `.jsx` changes (a ref's `??`/`||`/`&&` operands and a conditional testing the ref it applies
count as refs; CommonJS's module function parameters and sloppy shapes; a padded line comment no
longer hides a JSDoc `@type`) are shapes the fuzzer does not generate.
solid-check's FNs:
- variables that are assigned, where R's sentinel is seen before the write (936 in `.tsx`);
- variables read only as a ref (37);
- in `.tsx`, the annotations TypeScript reports (400), and since round 5 every `.tsx` case.

The plugin's 460 FPs:
- `ref={el as any}` (102) and a component's `ref={el satisfies T}` (102), which the compiler
  assigns but the plugin does not look through;
- a direct `eval` that writes the variable (152);
- a native `satisfies` (34), a conditional (32) or a spread (38) whose ref is the only read.

Cost: CPU over 61 interleaved runs (`--no-cache --no-types`), the same binary with the rule on and
off: codeimage −2.7 ms and +1.6 ms (two series), smail +0.0 ms, the corpus −0.8 ms (paired
medians, inside the noise). The candidates come from the scopes, plus a look at the binding's
text that keeps parameters and `let x = …` out. Only a module with one is walked, and that walk
enters only the statements and expressions holding a candidate's declaration or JSX (the JSX
facts' `Extents`). The first version walked every module with a candidate: +7.4 ms on the corpus.
Whether a script global's read is in a function is found once per scope (round 5): N globals
read at the bottom of N nested blocks walked N² scopes, 157 ms of rule time at N = 3,072 in a
debug build, 6 ms now.
