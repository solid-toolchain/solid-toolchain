<!-- solid/prefer-structured-class: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/prefer-structured-class` | a native element's `class` built as a string (eslint-plugin-solid's trigger: a template or `+` holding a conditional, logical or call part, or `.join`), written by that attribute alone (the writers: `Sole::Yes` on the class in the DOM, no class token apart, not under a static marker) in an effect (`WritePath::Unknown { effect: Some(true) }`: the host attests its effect wrapper is on, never the compiler's default standing in; not a compile for the server), re-run by a proven signal, memo or store read of a source that can change (`Reruns::Yes`, `Calls::changes`), every piece's printed text known (`Values::leaves`; a join's nullish and a filtered join's falsy leaves print nothing in both forms) with the token sequence a class array's item prints the same in the DOM and on the server (`print::class_item`: no inherited name such as `toString`, no array index, no repeat) and an order the array's writes keep (`print::class_array`: one piece changes, the last that prints, its outcomes sharing no class; two outcomes at most unless the host says `hydratable: false`), whole class names, and a list (a class always there before the piece that changes) | none: the array form keeps classes code outside the element adds, the string form wipes them |

## check-readme-facts

- `prefer-structured-class`: the render facts' writers and writes (planned on first use, after its other checks), the template's other parts proven to complete (fact M6, `CheckCx::template`: the completion list, the plain signals' getters, the value kinds the renderer takes; only under an attested DOM output), survival after creation (fact M6 P2, `CheckCx::survives`: every step after the template up to the entry proven to complete, the values returned on the way, every site of each function on the way, the module's effect halves), the evaluation fact (`reruns`: the call graph, closed data, the constants, origins, imports), the constants' result leaves and the printed text table (`solid_plan::effective::print`).

## compiler-readme

| `solid/prefer-structured-class` | a native element's `class` built as a string (a template, a `+` chain or a `.join`) that re-runs on a proven read of a signal, memo or store something writes, written in an effect by that attribute alone (no spread, `ref` or other class writer; not with `effectWrapper: false`, not in a server compile), every other part of its template proven to complete with a value the renderer takes as it is (a primitive literal, a plain signal's read, comparisons and string building over primitives, a function-literal handler, a nested native element; only where the host attests the DOM output), nothing after the template, in its function and in every caller up to the exported component, that may throw (a later sibling, a statement, a `finally`, a parent's later part, an effect half, a returned array or object), every piece's text known and whole class names, fixed classes before the one part that changes, with a class array of the same parts that Solid 2.0.4 leaves with the same class tokens in the same order after every write (the white space around them aside); Solid 2's `class` takes arrays and objects; no fix |

## architecture

- `solid/prefer-structured-class`: a native element's `class` built as a string (eslint-plugin-
  solid's trigger: a template or `+` holding a conditional, logical or call part, or
  `.join(…)`), decided from the facts only: the writers (FACTS2 W, `Render::writers`, DOM mode:
  the attribute is the class's sole writer, `Sole::Yes`: no spread, no `ref` in any form, no
  other spelling or refused form, not a custom element; no class token written apart; its one
  write is this value, not under a static marker, `WriteValue::Dynamic { marked }`, and bound
  in an effect, `WritePath::Unknown { effect }` under the host's `RenderConfig::effect_wrapper`;
  not a compile for the server), the template's other parts (fact M6, piece P1, #277:
  `CheckCx::template`, `Oracle::template`: each eager part, insert and attribute of the
  element's template proven to complete with a value the renderer takes without running code,
  under an attested DOM output), survival after creation (fact M6, piece P2: `CheckCx::survives`,
  `Oracle::after`: each step from the JSX holding the template, and from the JSX holding each
  site on every way up to the module or an exported component, proven to complete, each
  function on the way returning what the renderer takes as is, and every effect half of the
  module proven to return), the evaluation fact (FACTS2 E, `CheckCx::reruns`:
  `Reruns::Yes`, a proven signal, memo or store read of a source `Calls::changes` shows can
  change; `untrack`, closed data, props, unproven calls, a memo over constants and a signal
  nothing writes are not, nor a class every leaf of which is invariant or a read of a plain
  signal no write of which can change it, fact M1's `CheckCx::unchanging`; or a derived accessor's call, `const on = () => open()`, fact C7's
  `Slots::derived`, whose plain signal fact F2 proves flips after the component's run read it,
  `CheckCx::flips`: a lone pointer listener of its calm returned template or a timer it
  registers, nothing in the module able to stop the write; a component creating at most 16
  signals, `writes::SIGNALS`) and the printed text (FACTS2 P: each piece's result leaves,
  `Values::leaves`, every one known; `print::class_item`: each outcome's token sequence, the
  same as a class array's item prints in the DOM and on the server, no inherited name, index
  or repeat; `print::class_array`: the array's writes keep that order, one piece changing, the
  last that prints, with at most two outcomes where the element may hydrate), then whole class
  names (no outcome glued to a name before it) and a list (a class always there before the
  piece that changes). What is promised is the sequence of class tokens after every write, not
  the white space around them. Report only: the string form rewrites the whole attribute and wipes classes code
  outside the element adds, the array form keeps them; no fact proves which one the page sees.

## lint-design-status

✅ shipped (facts: the class's sole writer, a proven re-run, printed text and tokens; whole class names; report only)

## lint-design-plan

done

## lint-comparison

- [`prefer-structured-class`](../rules/prefer-structured-class.md)
